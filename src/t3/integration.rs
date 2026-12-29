//! Integration with a real Nightly backend isolated from the user's store.
//! The explicitly selected provider can only answer the synthetic RPCs in
//! examples/fixture_provider.rs. It does not execute commands or call a model.
use super::{transport::Link, *};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};
#[path = "../../tests/support/nightly.rs"]
mod nightly;
pub(super) use nightly::Isolated;
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[test]
#[ignore = "launches an isolated Nightly backend with an offline test provider"]
fn t3_offline_provider_flow() -> Result<()> {
    let run = Isolated::start()?;
    let result = exercise(&run);
    if result.is_err() {
        println!(
            "Offline provider calls: {}",
            run.events()
                .lines()
                .take(100)
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
    result
}
fn current_list(link: &Link) -> Result<Sidebar> {
    Ok(Sidebar::from_value(&link.shell()?, true, false, now()))
}
fn until(link: &mut Link, id: &str, predicate: impl Fn(&Thread) -> bool) -> Result<Sidebar> {
    let start = Instant::now();
    loop {
        let s = current_list(link)?;
        if let Some(t) = s.threads.get(id) {
            if predicate(t) {
                return Ok(s);
            }
            ensure!(
                t.status != "failed",
                "Fixture rejected by test server. {}",
                t.error
            );
            if start.elapsed() > Duration::from_secs(8) {
                let d = link.detail(id)?;
                println!(
                    "synthetic state {} (queued {}) with {} messages, activity {:?}",
                    t.status,
                    d.queued,
                    d.messages.len(),
                    d.activity
                );
                anyhow::bail!(
                    "Timed out at status {} pending {}",
                    t.status,
                    !t.request.is_empty()
                );
            }
        }
        ensure!(
            start.elapsed() < Duration::from_secs(14),
            "Thread did not appear in isolated server"
        );
        link.poll()?;
        sleep(Duration::from_millis(110))
    }
}
fn exercise(run: &Isolated) -> Result<()> {
    let mut link = Link::connect(&run.base, false)?;
    let config = link.call("server.getConfig", json!({}))?;
    let cfg = Catalog::parse(&config);
    let instance = "perch-fixture";
    ensure!(
        cfg.default["instanceId"] == instance,
        "Fixture is not the default"
    );
    let provider = array(&config["providers"])
        .iter()
        .find(|p| p["instanceId"] == instance)
        .context("Test provider was not recognized")?;
    println!(
        "Offline provider enabled {:?}, installed {:?}",
        provider["enabled"], provider["installed"]
    );
    ensure!(provider["enabled"] == true, "Offline provider was disabled");
    let s = current_list(&link)?;
    ensure!(
        s.threads.is_empty() && link.port == run.port,
        "Refusing a nonempty profile or changed port"
    );
    let start = Launch {
        text: "Perch local fixture. Test message.".into(),
        selection: Some(json!({"instanceId":instance,"model":instance})),
        ..Default::default()
    };
    let Outcome::Started(id) = actions::perform(&mut link, &s, &cfg, &Action::Start(start))? else {
        unreachable!()
    };
    let s = until(&mut link, &id, |t| {
        !t.active_run.is_empty() && t.status == "running"
    })?;
    ensure!(
        run.events().contains("turn/start"),
        "The local server did not reach the isolated test provider"
    );
    let post = |link: &mut Link, s: &Sidebar, a| actions::perform(link, s, &cfg, &a);
    println!("Created Scratch and received a running turn.");
    post(
        &mut link,
        &s,
        Action::Message(
            id.clone(),
            Delivery::Steer(s.threads[&id].active_run.clone()),
            "Synthetic correction".into(),
        ),
    )?;
    let s = until(&mut link, &id, |t| !t.request.is_empty())?;
    let detail = link.detail(&id)?;
    let request = detail.requests.first().context("No approval item")?;
    println!(
        "Permission type {} with {} choices",
        request.kind,
        request.options.len()
    );
    ensure!(
        request.active && request.prompt.contains("PERCH_FIXTURE"),
        "Unexpected fixture permission"
    );
    ensure!(request.options.iter().any(|o| o.id == "decline"));
    // Only decline the scripted action. It is never executed by either side.
    let declined = Action::Reply(
        Box::new(request.clone()),
        Response::Decide("decline".into()),
    );
    post(&mut link, &s, declined.clone())?;
    let s = until(&mut link, &id, |t| t.request_kind == "user_input")?;
    ensure!(
        post(&mut link, &s, declined).is_err(),
        "A stale permission was accepted"
    );
    let detail = link.detail(&id)?;
    let question = detail.requests.first().context("No user input card")?;
    ensure!(
        question.active && question.kind == "user_input",
        "Test question is not active"
    );
    let q = &question.questions[0];
    let reply = Response::Answers(Answers::from([(
        q.id.clone(),
        vec![q.options[0].value.clone()],
    )]));
    post(
        &mut link,
        &s,
        Action::Reply(Box::new(question.clone()), reply),
    )?;
    let s = until(&mut link, &id, |t| {
        t.request.is_empty() && t.status == "completed"
    })?;
    let answered = link.detail(&id)?;
    ensure!(
        answered
            .messages
            .iter()
            .filter(|m| m.text == "Synthetic correction")
            .count()
            == 1
    );
    ensure!(
        answered
            .messages
            .iter()
            .any(|m| m.who == "assistant" && m.text.contains("fixture finished"))
    );
    ensure!(run.events().lines().filter(|m| *m == "turn/start").count() == 1);
    println!("Steered once, declined, rejected a stale decision, answered, and completed.");
    post(
        &mut link,
        &s,
        Action::Message(id.clone(), Delivery::Send, "Another test".into()),
    )?;
    let s = until(&mut link, &id, |t| !t.active_run.is_empty())?;
    post(
        &mut link,
        &s,
        Action::Message(
            id.clone(),
            Delivery::Queue(s.threads[&id].active_run.clone()),
            "Next test".into(),
        ),
    )?;
    let s = until(&mut link, &id, |t| !t.active_run.is_empty())?;
    let queued = link.detail(&id)?;
    ensure!(queued.queued > 0, "T3 did not report a queued turn");
    post(
        &mut link,
        &s,
        Action::Manage(
            id.clone(),
            Organize::Stop(s.threads[&id].active_run.clone()),
        ),
    )?;
    let previous = s.threads[&id].active_run.clone();
    let s = until(&mut link, &id, |t| {
        !t.active_run.is_empty() && t.active_run != previous && t.status == "running"
    })?;
    ensure!(
        post(
            &mut link,
            &s,
            Action::Manage(id.clone(), Organize::Stop(previous))
        )
        .is_err()
    );
    post(
        &mut link,
        &s,
        Action::Manage(
            id.clone(),
            Organize::Stop(s.threads[&id].active_run.clone()),
        ),
    )?;
    until(&mut link, &id, |t| !t.busy())?;
    println!("Verified follow-up, queue and stop.");
    test_project(run, &mut link, &cfg)
}
fn test_project(run: &Isolated, link: &mut Link, cfg: &Catalog) -> Result<()> {
    let repo = run.base.join("sample");
    fs::create_dir(&repo)?;
    let git = |args: &[&str]| -> Result<()> {
        let status = Command::new("git")
            .current_dir(&repo)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .args([
                "-c",
                "user.name=Perch test",
                "-c",
                "user.email=perch@example.invalid",
                "-c",
                "core.hooksPath=NUL",
            ])
            .args(args)
            .output()?
            .status;
        ensure!(status.success(), "Could not prepare the test repository");
        Ok(())
    };
    git(&["init", "-b", "main"])?;
    fs::write(repo.join("example.txt"), "before\n")?;
    git(&["add", "example.txt"])?;
    git(&["commit", "-m", "Test baseline"])?;
    let project = actions::uid();
    link.call(
        "projects.mutate",
        json!({"type":"project.create","commandId":actions::uid(),"projectId":project,
        "title":"Test project","workspaceRoot":repo,"defaultModelSelection":cfg.default}),
    )?;
    let s = current_list(link)?;
    let start = Launch {
        text: "Test project worktree".into(),
        project: Some(project.clone()),
        selection: Some(cfg.default.clone()),
        worktree: true,
        plan: true,
        ..Default::default()
    };
    let turn_count = run.events().lines().filter(|s| *s == "turn/start").count();
    let Outcome::Started(id) = actions::perform(link, &s, cfg, &Action::Start(start))? else {
        unreachable!()
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while run.events().lines().filter(|s| *s == "turn/start").count() == turn_count {
        ensure!(Instant::now() < deadline, "The worktree turn never started");
        sleep(Duration::from_millis(80))
    }
    let s = until(link, &id, |t| {
        t.status == "running" && !t.active_run.is_empty()
    })?;
    ensure!(s.threads[&id].project == project);
    let root = PathBuf::from(&s.threads[&id].worktree).canonicalize()?;
    ensure!(root.starts_with(run.base.canonicalize()?) && root != repo.canonicalize()?);
    ensure!(fs::read_to_string(root.join("example.txt"))?.trim() == "before");
    fs::write(root.join("example.txt"), "after\n")?;
    actions::perform(
        link,
        &s,
        cfg,
        &Action::Manage(
            id.clone(),
            Organize::Stop(s.threads[&id].active_run.clone()),
        ),
    )?;
    let s = until(link, &id, |t| !t.busy())?;
    let deadline = Instant::now() + Duration::from_secs(8);
    while link.detail(&id)?.files.is_empty() {
        ensure!(
            Instant::now() < deadline,
            "Missing checkpoint in the temporary worktree"
        );
        sleep(Duration::from_millis(130))
    }
    let detail = link.detail(&id)?;
    println!(
        "Requesting diff for turn {} with {} files",
        detail.last_turn,
        detail.files.len()
    );
    let Outcome::Patch(_, _, diff) =
        actions::perform(link, &s, cfg, &Action::Diff(id, detail.last_turn))?
    else {
        unreachable!()
    };
    ensure!(
        diff.contains("+after") && diff.contains("-before"),
        "The test patch was missing, {} bytes on turn {}",
        diff.len(),
        detail.last_turn
    );
    ensure!(fs::read_to_string(repo.join("example.txt"))?.trim() == "before");
    println!("Verified project selection, separate Git worktree and real diff.");
    Ok(())
}

// Exercise the real worker, including the cold path, without closing or
// activating the user's desktop. Only the final OS launcher is substituted.
#[test]
#[ignore = "starts a disposable Nightly backend with an offline provider"]
fn t3_cold_start_stream_alerts_and_reconnect() -> Result<()> {
    use std::sync::mpsc;
    let base = Isolated::fresh_home();
    ensure!(!base.exists());
    let (actions, inbox) = mpsc::channel();
    let (publish, events) = mpsc::channel();
    let home = base.clone();
    let (opened, links) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut server = None;
        worker::run(home.clone(), inbox, publish, |link| {
            if let Some(url) = link {
                opened.send(url.to_string())?;
                return Ok(());
            }
            ensure!(server.is_none(), "Unexpected second cold start");
            server = Some(Isolated::start_at(home.clone())?);
            Ok(())
        });
    });

    let mut alerts = Vec::<String>::new();
    let mut next = |until: &dyn Fn(&Event) -> bool| -> Result<Event> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let e = events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .context("Expected worker event did not arrive")?;
            if let Event::List(list, ids) = &e {
                for id in ids {
                    alerts.push(list.threads[id].state().into());
                }
            }
            if until(&e) {
                return Ok(e);
            }
            match e {
                Event::Failed(msg) | Event::ContentError(_, msg) | Event::Offline(msg) => {
                    anyhow::bail!("{msg}")
                }
                _ => {}
            }
        }
    };
    next(&|e| matches!(e, Event::Offline(_)))?;
    actions.send(Action::Hide)?;
    actions.send(Action::Reconnect)?;
    next(&|e| matches!(e,Event::Offline(s) if s.contains("Reconnecting")))?;
    next(&|e| matches!(e, Event::Offline(_)))?;
    ensure!(!base.exists(), "Browsing offline started a server");
    actions.send(Action::Start(Launch {
        text: "Perch local fixture. Test the stream.".into(),
        selection: Some(json!({"instanceId":"perch-fixture","model":"perch-fixture"})),
        ..Default::default()
    }))?;
    next(&|e| matches!(e, Event::Progress(_)))?;
    next(&|e| matches!(e,Event::Online(c) if c.default["instanceId"] == "perch-fixture"))?;
    let Event::Complete(Outcome::Started(id)) =
        next(&|e| matches!(e, Event::Complete(Outcome::Started(_))))?
    else {
        unreachable!()
    };
    let Event::List(running, _) = next(
        &|e| matches!(e,Event::List(s,_) if s.threads.get(&id).is_some_and(|t| !t.active_run.is_empty() && t.status=="running")),
    )?
    else {
        unreachable!()
    };
    actions.send(Action::Message(
        id.clone(),
        Delivery::Steer(running.threads[&id].active_run.clone()),
        "Synthetic correction".into(),
    ))?;
    let review_card = |e: &Event| matches!(e,Event::Content(d) if d.requests.first().is_some_and(|r| r.active && r.kind=="command"));
    let Event::Content(detail) = next(&review_card)? else {
        unreachable!()
    };
    let before = detail.requests[0].clone();
    // Wait for both the list notification and open-thread content to catch up.
    actions.send(Action::Open(id.clone()))?;
    next(&review_card)?;
    actions.send(Action::Desktop(id.clone()))?;
    next(&|e| matches!(e, Event::Complete(Outcome::Desktop)))?;
    let url = links.recv_timeout(Duration::from_secs(1))?;
    let environment = std::fs::read_to_string(base.join("userdata/environment-id"))?;
    ensure!(url == format!("t3code://threads/{}/{}", environment.trim(), id));
    actions.send(Action::Reconnect)?;
    next(&|e| matches!(e, Event::Offline(_)))?;
    next(&|e| matches!(e, Event::Online(_)))?;
    let Event::Content(detail) = next(&review_card)? else {
        unreachable!()
    };
    ensure!(before.connection != detail.requests[0].connection);
    actions.send(Action::Reply(
        Box::new(before),
        Response::Decide("decline".into()),
    ))?;
    next(&|e| matches!(e,Event::Failed(s) if s.contains("request changed")))?;
    actions.send(Action::Reply(
        Box::new(detail.requests[0].clone()),
        Response::Decide("decline".into()),
    ))?;
    let Event::Content(d) = next(
        &|e| matches!(e,Event::Content(d) if d.requests.first().is_some_and(|r|r.active && r.kind=="user_input")),
    )?
    else {
        unreachable!()
    };
    let r = &d.requests[0];
    let q = &r.questions[0];
    actions.send(Action::Reply(
        Box::new(r.clone()),
        Response::Answers(Answers::from([(q.id.clone(), vec!["Blue".into()])])),
    ))?;
    next(
        &|e| matches!(e,Event::List(s,ids) if ids.contains(&id) && s.threads[&id].state()=="completed"),
    )?;
    actions.send(Action::Message(
        id.clone(),
        Delivery::Send,
        "Simulate an offline failure".into(),
    ))?;
    next(
        &|e| matches!(e,Event::List(s,ids) if ids.contains(&id) && s.threads[&id].state()=="failed"),
    )?;
    ensure!(
        alerts == ["approval", "question", "completed", "failed"],
        "Alert sequence {alerts:?}"
    );
    drop(actions);
    worker.join().expect("worker exit");
    ensure!(!base.exists(), "The isolated profile was not cleaned up");
    Ok(())
}

#[test]
#[ignore = "isolated file-change request, no filesystem write by the provider"]
fn t3_pending_file_change() -> Result<()> {
    let run = Isolated::start()?;
    let mut link = Link::connect(&run.base, false)?;
    let cfg = Catalog::parse(&link.call("server.getConfig", json!({}))?);
    ensure!(cfg.default["instanceId"] == "perch-fixture" && link.port == run.port);
    let s = current_list(&link)?;
    ensure!(s.threads.is_empty());
    let start = Launch {
        text: "Test a pending edit".into(),
        selection: Some(cfg.default.clone()),
        ..Default::default()
    };
    let Outcome::Started(id) = actions::perform(&mut link, &s, &cfg, &Action::Start(start))? else {
        unreachable!()
    };
    let s = until(&mut link, &id, |t| !t.request.is_empty())?;
    let detail = link.detail(&id)?;
    let r = detail.requests.first().context("No pending file card")?;
    let edit = r
        .edit
        .as_ref()
        .context("No matching file change for the approval")?;
    ensure!(
        edit.diff.contains("-before") && edit.diff.contains("+after"),
        "The pending patch was missing"
    );
    ensure!(r.options.iter().any(|o| o.id == "decline"));
    ensure!(r.kind == "file-change" && r.active);
    ensure!(detail.files.iter().any(|s| s.contains("example.txt")));
    actions::perform(
        &mut link,
        &s,
        &cfg,
        &Action::Reply(Box::new(r.clone()), Response::Decide("decline".into())),
    )?;
    until(&mut link, &id, |t| t.request.is_empty() && !t.busy())?;
    ensure!(
        run.events()
            .contains("fixture received expected file result")
    );
    Ok(())
}
