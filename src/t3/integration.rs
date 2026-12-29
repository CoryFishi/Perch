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
        mode: PermissionMode::ApprovalRequired,
        selection: Some(json!({"instanceId":instance,"model":instance})),
        ..Default::default()
    };
    let Outcome::Started(id, _) = actions::perform(&mut link, &s, &cfg, &Action::Start(start))?
    else {
        unreachable!()
    };
    let s = until(&mut link, &id, |t| {
        !t.active_run.is_empty() && t.status == "running"
    })?;
    ensure!(
        run.events().contains("turn/start"),
        "The local server did not reach the isolated test provider"
    );
    ensure!(run.events().contains("fixture permissions ask first"));
    let post = |link: &mut Link, s: &Sidebar, a| actions::perform(link, s, &cfg, &a);
    println!("Created Scratch and received a running turn.");
    let steer = post(
        &mut link,
        &s,
        Action::Message(
            id.clone(),
            Delivery::Steer(s.threads[&id].active_run.clone()),
            "Synthetic correction".into(),
            None,
        ),
    )?;
    assert!(
        matches!(steer, Outcome::Sent(_, None)),
        "Steering cannot change model preferences"
    );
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
        Action::Message(id.clone(), Delivery::Send, "Another test".into(), None),
    )?;
    let s = until(&mut link, &id, |t| !t.active_run.is_empty())?;
    post(
        &mut link,
        &s,
        Action::Message(
            id.clone(),
            Delivery::Queue(s.threads[&id].active_run.clone()),
            "Next test".into(),
            None,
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
        ..Default::default()
    };
    let turn_count = run.events().lines().filter(|s| *s == "turn/start").count();
    let Outcome::Started(id, _) = actions::perform(link, &s, cfg, &Action::Start(start))? else {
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
        mode: PermissionMode::ApprovalRequired,
        selection: Some(json!({"instanceId":"perch-fixture","model":"perch-fixture"})),
        ..Default::default()
    }))?;
    next(&|e| matches!(e, Event::Progress(_)))?;
    next(&|e| matches!(e,Event::Online(c) if c.default["instanceId"] == "perch-fixture"))?;
    let Event::Complete(Outcome::Started(id, _)) =
        next(&|e| matches!(e, Event::Complete(Outcome::Started(..))))?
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
        None,
    ))?;
    let review_card = |e: &Event| matches!(e,Event::Content(d) if d.requests.first().is_some_and(|r| r.active && r.kind=="command"));
    let Event::Content(detail) = next(&review_card)? else {
        unreachable!()
    };
    let before = detail.requests[0].clone();
    // Refreshing projects must not replace the connection to a pending approval.
    actions.send(Action::RefreshProjects)?;
    next(&|e| matches!(e, Event::Online(c) if !c.environment.id.is_empty()))?;
    next(&|e| matches!(e, Event::List(s, ids) if s.threads.contains_key(&id) && ids.is_empty()))?;
    // Wait for both the list notification and open-thread content to catch up.
    actions.send(Action::Open(id.clone()))?;
    let Event::Content(refreshed) = next(&review_card)? else {
        unreachable!()
    };
    ensure!(refreshed.requests[0].connection == before.connection);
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
        None,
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
        mode: PermissionMode::ApprovalRequired,
        selection: Some(cfg.default.clone()),
        ..Default::default()
    };
    let Outcome::Started(id, _) = actions::perform(&mut link, &s, &cfg, &Action::Start(start))?
    else {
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

#[test]
#[ignore = "two offline accounts with the same model in a disposable T3 project"]
fn t3_same_model_two_profiles() -> Result<()> {
    let server = Isolated::start_with_profiles(Isolated::fresh_home(), true)?;
    server.add_project()?;
    let mut link = Link::connect(&server.base, false)?;
    let list = current_list(&link)?;
    ensure!(list.threads.is_empty() && link.port == server.port);
    let project = list
        .projects
        .iter()
        .find(|p| !p.scratch)
        .context("Project not created")?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let cfg = loop {
        let cfg = Catalog::parse(&link.call("server.getConfig", json!({}))?);
        if ["perch-fixture", "perch-secondary"]
            .iter()
            .all(|p| cfg.model(p, "perch-fixture").is_some())
        {
            break cfg;
        }
        ensure!(
            Instant::now() < deadline,
            "Fixture profiles did not publish the shared model. Profiles {} models {}",
            cfg.profiles.len(),
            cfg.models.len()
        );
        sleep(Duration::from_millis(200));
    };
    let account = cfg
        .profile("perch-secondary")
        .context("Missing secondary profile")?;
    ensure!(
        account.name == "Secondary" && account.initials == "SE" && account.accent == Some(0xffde00)
    );
    assert_eq!(cfg.mode, "approval-required");
    let selected = cfg.model(&account.id, "perch-fixture").unwrap();
    let effort = selected
        .effort
        .as_ref()
        .context("Missing fixture reasoning levels")?;
    assert_eq!(
        effort
            .levels
            .iter()
            .map(|l| text(&l.value))
            .collect::<Vec<_>>(),
        ["low", "medium", "high", "xhigh"]
    );
    let pick = |value: &str| -> Result<EffortChoice> {
        let level = effort
            .levels
            .iter()
            .find(|l| l.value == value)
            .context("Missing fixture level")?;
        Ok(effort.choice(selected, level))
    };
    let req = Launch {
        effort: Some(pick("xhigh")?),
        text: "test".into(),
        project: Some(project.id.clone()),
        selection: Some(selected.selection.clone()),
        environment: cfg.environment.id.clone(),
        ..Default::default()
    };
    let assert_preference = |used: Option<ModelPreference>, level: &str| {
        let mut next = Launch::default();
        next.restore_model(&cfg, used.as_ref());
        assert_eq!(next.selection.as_ref().unwrap()["instanceId"], account.id);
        assert_eq!(next.effort.unwrap().value, level);
    };
    let Outcome::Started(id, used) = actions::perform(&mut link, &list, &cfg, &Action::Start(req))?
    else {
        unreachable!()
    };
    assert_preference(used, "xhigh");
    let list = until(&mut link, &id, |_| {
        server.secondary_events().contains("turn/start")
    })?;
    let thread = &list.threads[&id];
    ensure!(
        thread.project == project.id
            && thread.provider == account.id
            && thread.model == selected.slug,
        "Wrong project, model or profile"
    );
    ensure!(
        server
            .secondary_events()
            .contains("fixture received expected project folder")
    );
    ensure!(!server.events().contains("turn/start"));
    ensure!(
        server
            .secondary_events()
            .contains("fixture permissions auto"),
        "New project threads must default to Auto even when Nightly defaults to Ask first"
    );
    ensure!(
        server.secondary_events().contains("fixture effort xhigh"),
        "New thread did not use the selected effort"
    );
    let stop = |link: &mut Link, current: &Sidebar| -> Result<Sidebar> {
        let run = current.threads[&id].active_run.clone();
        actions::perform(
            link,
            current,
            &cfg,
            &Action::Manage(id.clone(), Organize::Stop(run)),
        )?;
        until(link, &id, |t| !t.busy())
    };
    let list = stop(&mut link, &list)?;
    let Outcome::Sent(_, used) = actions::perform(
        &mut link,
        &list,
        &cfg,
        &Action::Message(
            id.clone(),
            Delivery::Send,
            "test".into(),
            Some(pick("low")?),
        ),
    )?
    else {
        unreachable!()
    };
    assert_preference(used, "low");
    let list = until(&mut link, &id, |t| {
        !t.active_run.is_empty() && server.secondary_events().contains("fixture effort low")
    })?;
    let active = list.threads[&id].active_run.clone();
    let Outcome::Sent(_, used) = actions::perform(
        &mut link,
        &list,
        &cfg,
        &Action::Message(
            id.clone(),
            Delivery::Queue(active.clone()),
            "test".into(),
            Some(pick("high")?),
        ),
    )?
    else {
        unreachable!()
    };
    assert_preference(used, "high");
    ensure!(link.detail(&id)?.queued == 1);
    actions::perform(
        &mut link,
        &list,
        &cfg,
        &Action::Manage(id.clone(), Organize::Stop(active.clone())),
    )?;
    let list = until(&mut link, &id, |t| {
        !t.active_run.is_empty()
            && t.active_run != active
            && server.secondary_events().contains("fixture effort high")
    })?;
    let _ = stop(&mut link, &list)?;
    let events = server.secondary_events();
    assert_eq!(
        events
            .lines()
            .filter(|line| *line == "fixture permissions auto")
            .count(),
        3,
        "Changing effort on follow-up and queued turns should preserve Auto"
    );
    assert_eq!(
        events
            .lines()
            .filter(|line| line.starts_with("fixture effort"))
            .collect::<Vec<_>>(),
        [
            "fixture effort xhigh",
            "fixture effort low",
            "fixture effort high"
        ]
    );
    ensure!(!server.events().contains("turn/start"));
    println!(
        "The selected account received Extra High, Low and High on new, follow-up and queued turns in the chosen project."
    );
    Ok(())
}

#[test]
#[ignore = "two linked, isolated Nightly servers with synthetic providers"]
fn t3_remote_launch_flow() -> Result<()> {
    let host = Isolated::start()?;
    let peer = Isolated::start_with_profiles(Isolated::fresh_home(), true)?;
    peer.add_project()?;
    host.link_to(&peer, "auto")?;
    let mut local = Link::connect(&host.base, false)?;
    let mut dest = Link::connect(&peer.base, false)?;
    let mut cfg = Catalog::parse(&local.call("server.getConfig", json!({}))?);
    let remote = Catalog::parse(&dest.call("server.getConfig", json!({}))?);
    cfg.add_links(&local.call("peerLinks.names", json!({}))?);
    ensure!(
        cfg.linked.len() == 1 && cfg.linked[0].id == remote.environment.id,
        "Missing the paired fixture in peerLinks.names"
    );
    ensure!(current_list(&local)?.threads.is_empty() && current_list(&dest)?.threads.is_empty());
    let mut client = super::remote::Client::connect(&host.base)?;
    let target = &cfg.linked[0];
    ensure!(client.load(&cfg.environment.id, &cfg.environment).is_err());
    let live = client.load(&cfg.environment.id, target)?;
    let project = live
        .projects
        .iter()
        .find(|p| p.title == "Sample project")
        .context("Missing the live remote project")?;
    let model = live
        .catalog
        .model("perch-secondary", "perch-fixture")
        .context("Missing the remote profile")?;
    let effort = model.effort.as_ref().context("Missing remote effort")?;
    let high = effort
        .levels
        .iter()
        .find(|l| l.value == "xhigh")
        .context("Missing xhigh")?;
    let mut req = Launch {
        environment: target.id.clone(),
        remote: Some(RemoteOrigin::new(&cfg.environment.id)),
        project: Some(project.id.clone()),
        mode: PermissionMode::ApprovalRequired,
        selection: Some(model.selection.clone()),
        effort: Some(effort.choice(model, high)),
        text: "Perch remote fixture".into(),
        ..Default::default()
    };
    let mut invalid = req.clone();
    invalid.project = Some("removed".into());
    ensure!(client.start(target, &invalid).is_err());
    invalid = req.clone();
    invalid.environment.clone_from(&cfg.environment.id);
    ensure!(client.start(target, &invalid).is_err());
    invalid = req.clone();
    invalid.selection = Some(json!({"instanceId":"removed","model":"perch-fixture"}));
    invalid.effort = None;
    ensure!(client.start(target, &invalid).is_err());
    ensure!(current_list(&local)?.threads.is_empty() && current_list(&dest)?.threads.is_empty());
    let created = client.start(target, &req)?;
    let s = until(&mut dest, &created.thread, |t| t.status == "running")?;
    ensure!(s.threads[&created.thread].project == project.id);
    ensure!(
        peer.secondary_events()
            .contains("fixture received expected project folder")
    );
    ensure!(
        peer.secondary_events()
            .contains("fixture permissions ask first")
    );
    ensure!(peer.secondary_events().contains("fixture effort xhigh"));
    ensure!(!peer.events().contains("turn/start"));
    let retry = client.start(target, &req)?;
    ensure!(retry.thread == created.thread && current_list(&dest)?.threads.len() == 1);
    // A transport failure may force a new session before the user retries.
    client = super::remote::Client::connect(&host.base)?;
    ensure!(client.start(target, &req).is_err());
    ensure!(current_list(&dest)?.threads.len() == 1);
    req.remote = Some(RemoteOrigin::new(&cfg.environment.id));
    req.project = None;
    req.effort = None;
    req.selection = None;
    req.text = "TEST".into();
    let scratch = client.start(target, &req)?;
    let s = until(&mut dest, &scratch.thread, |t| t.status == "running")?;
    ensure!(s.threads[&scratch.thread].project != project.id);
    ensure!(s.threads.len() == 2 && peer.events().contains("turn/start"));
    let detail = dest.detail(&scratch.thread)?;
    ensure!(
        detail
            .messages
            .iter()
            .any(|m| m.who == "user" && m.text.trim() == "TEST"),
        "Unexpected remote message"
    );
    ensure!(
        peer.events()
            .contains("fixture received exact remote keyboard text"),
        "Remote provider got a different payload"
    );
    ensure!(current_list(&local)?.threads.is_empty() && !host.events().contains("turn/start"));
    Ok(())
}
#[test]
#[ignore = "the production event loop and isolated linked Nightly servers"]
fn t3_remote_worker_routes_receipts_and_refuses_an_offline_peer() -> Result<()> {
    use std::sync::mpsc;
    let host = Isolated::start()?;
    let peer = Isolated::start()?;
    host.link_to(&peer, "approval-required")?;
    let base = host.base.clone();
    let (actions, rx) = mpsc::channel();
    let (tx, events) = mpsc::channel();
    let (launches, launched) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        worker::run(base, rx, tx, |link| {
            launches.send(link.context("Unexpected request to start T3")?.to_owned())?;
            Ok(())
        })
    });
    let next = || -> Result<Event> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let event = events.recv_timeout(deadline.saturating_duration_since(Instant::now()))?;
            match event {
                Event::List(list, ids) => ensure!(
                    list.threads.is_empty() && ids.is_empty(),
                    "Unexpected local launch"
                ),
                Event::Artwork(..) => {}
                Event::Offline(reason) => anyhow::bail!("{reason}"),
                _ => return Ok(event),
            }
        }
    };
    let Event::Online(cfg) = next()? else {
        anyhow::bail!("No online catalog")
    };
    let id = fs::read_to_string(peer.base.join("userdata/environment-id"))?
        .trim()
        .to_owned();
    ensure!(
        cfg.peers.contains(&id) && cfg.linked.iter().any(|e| e.id == id),
        "Live peer not in catalog"
    );
    actions.send(Action::LoadRemote(cfg.environment.id.clone(), id.clone()))?;
    let Event::RemoteProjects(_, target, response) = next()? else {
        anyhow::bail!("No remote projects event")
    };
    ensure!(target == id);
    let workspace = response.map_err(|message| anyhow::anyhow!(message))?;
    ensure!(workspace.catalog.environment.id == id);
    let req = Launch {
        environment: id.clone(),
        remote: Some(RemoteOrigin::new(&cfg.environment.id)),
        text: "Remote test via worker".into(),
        mode: PermissionMode::ApprovalRequired,
        ..Default::default()
    };
    actions.send(Action::Start(req.clone()))?;
    let Event::Complete(Outcome::RemoteStarted(receipt)) = next()? else {
        anyhow::bail!("No remote receipt")
    };
    ensure!(launched.try_recv().is_err());
    ensure!(receipt.environment == id);
    actions.send(Action::DesktopStarted(receipt.clone()))?;
    ensure!(matches!(next()?, Event::Complete(Outcome::Desktop)));
    ensure!(
        launched.recv_timeout(Duration::from_secs(1))?
            == format!("t3code://threads/{id}/{}", receipt.thread)
    );
    drop(peer);
    let mut gone = req;
    gone.remote = Some(RemoteOrigin::new(&cfg.environment.id));
    actions.send(Action::Start(gone))?;
    ensure!(
        matches!(next()?, Event::Failed(_)),
        "Offline machine accepted a launch"
    );
    ensure!(!host.events().contains("turn/start"));
    drop(actions);
    worker.join().unwrap();
    Ok(())
}

#[test]
#[ignore = "isolated read-only Nightly link with no real account"]
fn t3_remote_read_only_link_does_not_allow_start() -> Result<()> {
    let host = Isolated::start()?;
    let peer = Isolated::start()?;
    host.link_to(&peer, "read-only")?;
    let local = Link::connect(&host.base, true)?;
    let remote = Link::connect(&peer.base, true)?;
    let host_id = fs::read_to_string(host.base.join("userdata/environment-id"))?;
    let id = fs::read_to_string(peer.base.join("userdata/environment-id"))?;
    let target = Environment {
        id: id.trim().into(),
        ..Default::default()
    };
    let mut client = super::remote::Client::connect(&host.base)?;
    let req = Launch {
        environment: target.id.clone(),
        remote: Some(RemoteOrigin::new(host_id.trim())),
        text: "Never accepted".into(),
        mode: PermissionMode::ApprovalRequired,
        ..Default::default()
    };
    let err = client.start(&target, &req).unwrap_err();
    ensure!(err.to_string().contains("permission"));
    ensure!(current_list(&local)?.threads.is_empty() && current_list(&remote)?.threads.is_empty());
    Ok(())
}

#[test]
#[ignore = "uploads synthetic files to an isolated Nightly backend"]
fn t3_attachments_reach_the_provider() -> Result<()> {
    let run = Isolated::start()?;
    let mut link = Link::connect(&run.base, false)?;
    let cfg = Catalog::parse(&link.call("server.getConfig", json!({}))?);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(8, 8).write_to(&mut png, image::ImageFormat::Png)?;
    let file = |name: &str, bytes: Vec<u8>| {
        Attachment::from_bytes(name, bytes)
            .map(std::sync::Arc::new)
            .map_err(anyhow::Error::msg)
    };
    let shot = file("shot.png", png.into_inner())?;
    let notes = file("notes.md", b"synthetic notes".to_vec())?;
    let names = |link: &mut Link, id: &str| -> Result<Vec<Vec<(String, bool)>>> {
        let sent = link.detail(id)?.messages;
        Ok(sent
            .into_iter()
            .filter(|m| m.who == "user")
            .map(|m| m.files)
            .collect())
    };
    let both = vec![
        ("shot.png".to_owned(), true),
        ("notes.md".to_owned(), false),
    ];

    // The provider has both, for each of this many turns.
    let received = |turns| {
        let events = run.events();
        [
            "fixture received a picture",
            "fixture received the notes file",
        ]
        .iter()
        .all(|line| events.lines().filter(|l| l == line).count() == turns)
    };

    // Pictures and files without any words.
    let start = Launch {
        files: vec![shot.clone(), notes.clone()],
        ..Default::default()
    };
    let list = current_list(&link)?;
    let Outcome::Started(id, _) = actions::perform(&mut link, &list, &cfg, &Action::Start(start))?
    else {
        unreachable!()
    };
    let list = until(&mut link, &id, |t| !t.active_run.is_empty() && received(1))?;
    ensure!(names(&mut link, &id)? == [both.clone()], "Lost on launch");
    let title = &list.threads[&id].title;
    ensure!(!title.trim().is_empty(), "The thread has no title");
    let stop = Organize::Stop(list.threads[&id].active_run.clone());
    actions::perform(&mut link, &list, &cfg, &Action::Manage(id.clone(), stop))?;
    let list = until(&mut link, &id, |t| !t.busy())?;
    let body = Prompt {
        text: String::new(),
        files: vec![shot, notes],
    };
    let follow = Action::Message(id.clone(), Delivery::Send, body, None);
    actions::perform(&mut link, &list, &cfg, &follow)?;
    until(&mut link, &id, |t| !t.active_run.is_empty() && received(2))?;
    ensure!(
        names(&mut link, &id)? == [both.clone(), both],
        "Lost on follow-up"
    );
    Ok(())
}
