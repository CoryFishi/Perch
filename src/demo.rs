//! The explicit --demo process never connects to T3 or Windows audio.
use crate::app::{App, Directory, Msg, Panel, Picker, Tab};
use crate::settings::Tuck;
use iced::futures::channel::mpsc::UnboundedSender;
use perch::platform::mic::Update;
use perch::{
    platform::sound as audio,
    t3::{self, Action, Event, Organize, Outcome},
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
};

const DIFF: &str = "diff --git a/src/sync.rs b/src/sync.rs
--- a/src/sync.rs
+++ b/src/sync.rs
@@ -26,5 +26,6 @@ impl SyncClient {
     async fn reconnect(&mut self) {
-        let delay = Duration::from_millis(200);
+        let backoff = self.attempts.min(5);
+        let delay = Duration::from_secs(1 << backoff);
         sleep(delay).await;
         self.connect().await;
     }";

const REPLY: &str = r#"[PR #48](https://github.com/example/orbit/pull/48) is ready for review, with every check green. [AB#1204](https://dev.azure.com/example/orbit/_workitems/edit/1204) is closed.

- **Filters:** the `*ngIf` guard now covers empty queries. See [filters.ts](src/filters.ts:42).
- **Leftover folder:** [orbit-tmp](C:/Projects/orbit-tmp) is no longer needed. Remove it in PowerShell.

```powershell
Remove-Item -Recurse "C:\Projects\orbit-tmp"  # safe to delete
```"#;

fn reply(now: i64) -> Vec<t3::Chat> {
    vec![
        t3::Chat {
            time: now - 46_000,
            ..t3::Chat::new("user", "Add filter tests and open a PR".into())
        },
        t3::Chat {
            time: now,
            worked: 45,
            ..t3::Chat::new("assistant", REPLY.into())
        },
    ]
}

fn sample_files() -> t3::Attachments {
    let mockup = image::RgbaImage::from_fn(120, 80, |x, y| {
        image::Rgba(match (x / 8, y / 8) {
            (2..=6, 2..=7) => [198, 181, 255, 255],
            (8..=12, 2 | 4) => [241, 242, 246, 255],
            _ => [58, 52, 84, 255],
        })
    });
    let mut png = std::io::Cursor::new(Vec::new());
    mockup
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("sample picture");
    [
        ("Mockup.png", png.into_inner()),
        ("layout-notes.md", vec![b' '; 2300]),
    ]
    .into_iter()
    .filter_map(|(name, bytes)| t3::Attachment::from_bytes(name, bytes).ok())
    .map(Arc::new)
    .collect()
}

pub fn setup(app: &mut App, scene: &str, tx: UnboundedSender<Msg>) {
    let now = chrono::Utc::now().timestamp_millis();
    let mut list = t3::Sidebar::default();
    for (name, icon) in [
        ("Atlas", json!(null)),
        (
            "Orbit",
            json!({"kind":"lucide","name":"orbit","color":"orange"}),
        ),
        ("Scratch", json!(null)),
        ("Relay", json!({"kind":"emoji","emoji":"🧰"})),
        (
            "Garden notes",
            json!({"kind":"monogram","text":"GN","color":"green"}),
        ),
        ("Northwind", json!(null)),
    ] {
        list.projects.push(t3::Project::parse(&json!({
            "id":name,"title":name,"isScratch":name=="Scratch",
            "workspaceRoot":format!(r"C:\Projects\{name}"),
            "projectIcon":icon
        })));
    }
    if scene == "projects" {
        for name in [
            "Sidecar",
            "Telescope",
            "Sketchbook",
            "Beacon",
            "Pocket radio",
            "Notebook",
        ] {
            list.projects.push(t3::Project::parse(&json!({
                "id":name,"title":name,"workspaceRoot":format!(r"C:\Projects\{name}")
            })));
        }
    }
    let mut details = HashMap::new();
    for (i,(title,project,status,body)) in [
        ("Fix sync retries","Atlas","waiting","The client retries too soon after a lost connection. I added a longer backoff and a test for reconnects."),
        ("Map keyboard shortcuts","Scratch","waiting","The shortcut is ready. I have one question about full-screen apps."),
        ("Refine search results","Orbit","running","Checking keyboard navigation and the empty state against the new search results."),
        ("Add filter tests","Orbit","completed","Added coverage for empty queries and combining filters. All 12 tests passed."),
        ("Review release notes","Scratch","idle","This thread will wake tomorrow morning."),
        ("Polish the settings panel","Atlas","completed","The layout changes are ready for review."),
        ("Trace background sync","Atlas","failed","The test fixture timed out. The working tree is clean."),
        ("Refresh workspace icons","Orbit","running","Updating the workspace icons."),
    ].iter().copied().enumerate(){
        let id=i.to_string();
        let grouped=matches!(i,2|3);
        let row=t3::Thread{
            id:id.clone(),title:title.into(),project:project.into(),provider:"codex".into(),model:"gpt-6.3-astra".into(),branch:"main".into(),pinned:i<2,
            pin_key:id.clone(),created:now-i as i64*60000,updated:now-i as i64*60000,
            group:if grouped{"a".into()}else{String::new()},group_name:if grouped{"Search refresh".into()}else{String::new()},
            active_run:if matches!(status,"running"|"waiting"){format!("run-{id}")}else{String::new()},
            status:status.into(),snooze:if i==4{now+86400000}else{0},settled:i==5,
            request:if i<2{"req".into()}else{String::new()},request_kind:match i{0=>"command",1=>"user_input",_=>""}.into(),..Default::default()
        };
        let item=if i==0{
            json!({"type":"approval_request","requestId":"req","reason":"Run the sync tests to check the new retry delay.","prompt":"cargo test --lib sync::tests","options":[
                {"label":"Allow once","decision":"accept"},{"label":"Allow for this session","decision":"acceptForSession","scope":"session"},
                {"label":"Always allow in this project","decision":"acceptAlways","scope":"project"},{"label":"Decline","decision":"decline"}]})
        }else{
            json!({"type":"user_input_request","requestId":"req","questions":[{"id":"shortcuts","header":"Full screen","question":"Should the shortcut open Scratch over a full-screen game?",
                "options":[{"label":"Only when I use the shortcut","description":"Keep passive alerts hidden."},{"label":"Keep the bar hidden"}]}]})
        };
        let mut d=t3::Detail::parse(&json!({"latestLocalTurnOrdinal":1,"projection":{
            "thread":{"id":id,"projectId":project,"worktreePath":format!(r"C:\Projects\{project}")},
            "runtimeRequests":[{"status":"pending","kind":row.request_kind,"id":"req","responseCapability":{"type":"live","providerSessionId":"sample"}}],
            "turnItems":[item],"messages":[{"role":"user","text":title},{"role":"assistant","text":body}]
        }}));
        if i>=2 {d.requests.clear()}
        if i==0 {d.last_turn=1;d.files=vec!["src/sync.rs".into()]}
        if i==2 {d.activity="Running 12 keyboard navigation tests".into()}
        if scene=="reply" && i==3 {d.messages=reply(now)}
        details.insert(id.clone(),d);
        list.threads.insert(id,Arc::new(row));
    }
    if scene == "activity" {
        list.working = true;
        for (id, row) in list.threads.iter_mut() {
            let t = Arc::make_mut(row);
            t.pinned = false;
            t.snooze = 0;
            t.group.clear();
            t.group_name.clear();
            t.request.clear();
            t.status = if id == "2" { "running" } else { "completed" }.into();
            if id != "2" {
                t.active_run.clear();
            }
            t.settled = !matches!(id.as_str(), "0" | "1" | "2");
            if id == "2" {
                t.project = "Relay".into();
            }
        }
    }
    if matches!(scene, "idle" | "working") {
        for thread in list.threads.values_mut() {
            let t = Arc::make_mut(thread);
            if !t.request.is_empty() || scene == "idle" {
                t.request.clear();
                t.request_kind.clear();
                t.active_run.clear();
                t.status = "completed".into();
            }
        }
    }
    list.sort(now);
    app.online = true;
    app.connection.clear();
    let levels = json!([
        {"id":"low","label":"Low"},{"id":"medium","label":"Medium","isDefault":true},
        {"id":"high","label":"High"},{"id":"xhigh","label":"Extra High"},
        {"id":"max","label":"Max"},{"id":"ultra","label":"Ultra"},
        {"id":"persistent","label":"Persistent"}
    ]);
    let codex = json!({"optionDescriptors":[{"id":"reasoningEffort","type":"select","label":"Reasoning","options":levels}]});
    let claude = json!({"optionDescriptors":[{"id":"effort","type":"select","label":"Reasoning","options":&levels.as_array().unwrap()[..5]}]});
    let mut shared_models = json!([
        {"slug":"opus-5-6","name":"Claude Opus 5.6"},
        {"slug":"sonnet-5-6","name":"Claude Sonnet 5.6"},
        {"slug":"opus-5-5","name":"Claude Opus 5.5"},
        {"slug":"sonnet-5-5","name":"Claude Sonnet 5.5"},
        {"slug":"fable-5-2","name":"Claude Fable 5.2"},
        {"slug":"haiku-5-5","name":"Claude Haiku 5.5"}
    ]);
    for model in shared_models.as_array_mut().unwrap() {
        model["capabilities"] = claude.clone();
    }
    app.catalog = Arc::new(t3::Catalog::parse(&json!({
        "environment":{"environmentId":"local","label":"Studio","platform":{"machine":"desktop"}},
        "settings":{"favorites":[{"provider":"personal","model":"opus-5-6"},{"provider":"claudeAgent","model":"sonnet-5-5"}]},
        "providers":[
            {"driver":"codex","instanceId":"codex","displayName":"Codex","accentColor":"#7c3aed",
                "models":[{"slug":"gpt-6.3-astra","name":"GPT-6.3-Astra","isDefault":true,"capabilities":codex},{"slug":"gpt-5.4-mini","name":"GPT-5.4 mini"}]},
            {"driver":"claudeAgent","instanceId":"personal","displayName":"Claude (Personal)","accentColor":"#ff00ed","models":shared_models},
            {"driver":"claudeAgent","instanceId":"claudeAgent","displayName":"Claude (Work)","accentColor":"#ffde00","models":shared_models},
            {"driver":"antigravity","instanceId":"antigravity","displayName":"Antigravity","accentColor":"#00ff06",
                "models":[{"slug":"gemini","name":"Gemini"}]}
        ]
    })));
    for (id, label, machine, n) in [
        ("lab", "Workshop", "server", 5),
        ("air", "Travel laptop", "laptop", 3),
    ] {
        let projects = list
            .projects
            .iter()
            .take(n)
            .map(|p| {
                let threads = list
                    .order
                    .iter()
                    .filter_map(|(_, key)| {
                        let t = &list.threads[key];
                        (t.project == p.id).then(|| t3::DesktopThread {
                            id: t.id.clone(),
                            title: t.title.clone(),
                        })
                    })
                    .collect();
                t3::DesktopProject {
                    id: p.id.clone(),
                    title: p.title.clone(),
                    icon: p.icon.clone(),
                    threads,
                }
            })
            .collect();
        Arc::make_mut(&mut app.catalog)
            .linked
            .push(t3::Environment {
                id: id.into(),
                label: label.into(),
                machine: machine.into(),
                projects,
            });
    }
    let mut peer = (*app.catalog).clone();
    peer.environment = peer.linked[0].clone();
    peer.linked.clear();
    peer.default = serde_json::Value::Null;
    let live = Arc::new(t3::RemoteWorkspace {
        host: "local".into(),
        catalog: peer,
        projects: list
            .projects
            .iter()
            .filter(|p| !p.scratch)
            .take(5)
            .cloned()
            .map(|mut project| {
                project.root = format!("/home/studio/{}", project.title);
                project
            })
            .collect(),
    });
    Arc::make_mut(&mut app.catalog).peers.insert("lab".into());
    app.machines.live.insert("lab".into(), live.clone());
    app.list = Arc::new(list.clone());
    if scene == "edit" {
        let native = json!({"driver":"codex","nativeId":"edit","strength":"strong"});
        let d = details.get_mut("0").unwrap();
        d.requests=t3::Detail::parse(&json!({"projection":{
            "thread":{"id":"0","worktreePath":r"C:\Projects\Atlas"},
            "runtimeRequests":[{"id":"req","status":"pending","kind":"file-change","responseCapability":{"type":"live","providerSessionId":"example"}}],
            "turnItems":[{"id":"edit1","threadId":"0","runId":"r","nativeItemRef":native,"type":"file_change","fileName":"src/sync.rs","diffStr":"@@ -26,1 +26,1 @@\n-    let delay = Duration::from_millis(200);\n+    let delay = Duration::from_secs(1);"},
            {"type":"approval_request","threadId":"0","runId":"r","requestKind":"file-change","requestId":"req","nativeItemRef":native,"prompt":"update src/sync.rs","reason":"Give the connection time to recover before retrying."}]
        }})).requests;
    }
    let mut snapshot = audio::Snapshot {
        track: Some(audio::Track {
            title: "Afterglow".into(),
            artist: "Juniper Lane".into(),
            album: "Slow Weather".into(),
            playing: true,
            previous: true,
            next: true,
            timeline: Some(audio::Timeline {
                position: 83_000,
                duration: 214_000,
                updated: chrono::Utc::now().timestamp_millis(),
                seekable: true,
            }),
            shuffle: Some(true),
            repeat: Some(audio::Repeat::Off),
            art: Some(Arc::new(audio::Art::new(&sample_cover()))),
        }),
        call: None,
        hushed: false,
        mic_id: Some("m".into()),
        mic_muted: Some(false),
        master: Some(65),
        output_id: Some("0".into()),
        outputs: [
            "Headphones  ·  USB DAC",
            "Speakers  ·  Realtek Audio",
            "Display  ·  HDMI",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| audio::Output {
            id: i.to_string(),
            name: name.into(),
            selected: i == 0,
        })
        .collect(),
        apps: [
            ("Spotify", 42),
            ("Discord", 88),
            ("Firefox", 17),
            ("T3 Code", 60),
        ]
        .into_iter()
        .map(|(name, level)| audio::AppVolume {
            id: name.into(),
            name: name.into(),
            level,
        })
        .collect(),
        error: None,
    };
    app.set_audio(Arc::new(snapshot.clone()));
    match scene {
        "list" | "activity" => app.panel = Panel::Threads,
        "environments" | "desktop-projects" | "projects" | "filtered" => {
            app.panel = Panel::Threads;
            match scene {
                "environments" => app.directory = Some(Directory::Environments),
                "desktop-projects" => {
                    app.directory = Some(Directory::Environments);
                    app.remote = Some("lab".into());
                }
                "projects" => app.directory = Some(Directory::Projects),
                _ => app.project_filter = Some("Atlas".into()),
            }
        }
        "review" | "question" | "chat" | "reply" | "attached" | "dictating" | "followup"
        | "effort" | "manage" | "diff" | "confirm" | "edit" => {
            let id = match scene {
                "question" => "1",
                "chat" | "effort" | "manage" => "2",
                "followup" | "reply" | "attached" | "dictating" => "3",
                _ => "0",
            };
            let _ = app.update(Msg::Open(id.into()));
            let _ = app.update(Msg::T3(Event::Content(Arc::new(details[id].clone()))));
            if scene == "attached" {
                app.files = sample_files();
                app.editor = iced::widget::text_editor::Content::with_text(
                    "The button overlaps the title on small screens. Match this mockup.",
                );
            }
            if scene == "dictating" {
                let _ = app.update(Msg::Dictate);
                for i in 0..crate::app::voice::BARS {
                    let level = 0.5 + 0.45 * (i as f32 * 0.9).sin() * (i as f32 * 0.23).cos();
                    let _ = app.update(Msg::Heard(1, Update::Level(level)));
                }
            }
            if scene == "effort" {
                let _ = app.update(Msg::Picker(Some(Picker::Model)));
            }
            if scene == "diff" {
                app.tab = Tab::Changes;
                app.patch = Some(DIFF.into())
            }
            if scene == "manage" {
                app.tab = Tab::Manage
            }
            if scene == "confirm" {
                app.review.confirm = Some("acceptAlways".into())
            }
        }
        "reasoning" | "persistent" => {
            app.panel = Panel::Scratch;
            let _ = app.update(Msg::Picker(Some(Picker::Model)));
            let state = app.effort_state().unwrap();
            let pick = state
                .control
                .choice(state.model, state.control.levels.last().unwrap());
            let _ = app.update(Msg::Effort(pick));
            if scene == "persistent" {
                let _ = app.update(Msg::Picker(None));
            }
        }
        "remote-project" | "remote-model" | "remote-started" | "remote-offline" => {
            app.panel = Panel::Threads;
            app.directory = Some(Directory::Environments);
            app.remote = Some("lab".into());
            match scene {
                "remote-started" => {
                    app.machines.started.insert(
                        "lab".into(),
                        Arc::new(t3::RemoteStarted {
                            host: "local".into(),
                            environment: "lab".into(),
                            thread: "sample".into(),
                            title: "Review the changes to Atlas".into(),
                            project: Some("Atlas".into()),
                            preference: None,
                        }),
                    );
                }
                "remote-offline" => {
                    app.machines.errors.insert(
                        "lab".into(),
                        "Cannot reach this machine. Check its T3 link and try again.".into(),
                    );
                }
                _ => {
                    let _ = app.update(Msg::NewOn("lab".into(), Some("Atlas".into())));
                    if scene == "remote-model" {
                        let _ = app.update(Msg::Picker(Some(Picker::Model)));
                    }
                }
            }
        }
        "choose-environment" => {
            app.panel = Panel::Scratch;
            app.picker = Some(Picker::Environment);
        }
        "scratch" | "project" | "selected" | "model" | "favorites" | "permissions"
        | "unrestricted" => {
            app.panel = Panel::Scratch;
            if scene == "project" {
                app.picker = Some(Picker::Project);
            } else if scene != "scratch" {
                let _ = app.update(Msg::Project(Some("Atlas".into())));
                let _ = app.update(Msg::Picker(Some(Picker::Model)));
                let _ = app.update(Msg::Model(Some(("personal".into(), "sonnet-5-6".into()))));
                if scene == "favorites" {
                    let _ = app.update(Msg::Profile(crate::app::ModelScope::Favorites));
                }
                if scene == "permissions" {
                    let _ = app.update(Msg::Mode(t3::PermissionMode::ApprovalRequired));
                }
                if scene == "unrestricted" {
                    let _ = app.update(Msg::Mode(t3::PermissionMode::FullAccess));
                    app.launch.worktree = true;
                }
                if matches!(scene, "selected" | "unrestricted") {
                    let _ = app.update(Msg::Picker(None));
                }
            }
        }
        "mixer" | "output" => {
            app.panel = Panel::Mixer;
            if scene == "output" {
                app.picker = Some(Picker::Output)
            }
        }
        "music" => app.panel = Panel::Music,
        "sliver" => app.settings.tuck = Tuck::Sliver,
        "tab" => app.settings.tuck = Tuck::Tab,
        "settings" | "agents" | "voices" | "voice-assist" => {
            app.panel = Panel::Settings;
            if scene == "voice-assist" {
                app.settings.talk = true;
            }
            if scene == "agents" {
                app.picker = Some(Picker::Agent);
            }
            if scene == "voices" {
                app.picker = Some(Picker::Speaker);
                app.talk.natural = true;
                app.settings.speaker = "af_heart".into();
                app.talk.voices = ["David", "Mark", "Zira"]
                    .map(|name| perch::platform::speech::Voice {
                        id: name.into(),
                        name: name.into(),
                        detail: "English (United States)".into(),
                    })
                    .into();
            }
        }
        "alert" => app.alert = Some(("0".into(), "Approval  ·  Fix sync retries".into())),
        "offline" => {
            app.online = false;
            app.connection = "T3 Code is offline.".into();
            app.list = Arc::default();
            app.panel = Panel::Threads
        }
        _ => {}
    }
    let (send, rx) = mpsc::channel();
    app.sound = Some(send);
    let events = tx.clone();
    std::thread::spawn(move || {
        for cmd in rx {
            match cmd {
                audio::Command::SetMic { muted, .. } => snapshot.mic_muted = Some(muted),
                audio::Command::SetMaster { level, .. } => snapshot.master = Some(level),
                audio::Command::SetApp(id, level) => {
                    if let Some(a) = snapshot.apps.iter_mut().find(|a| a.id == id) {
                        a.level = level
                    }
                }
                audio::Command::SelectOutput(id) => {
                    for out in &mut snapshot.outputs {
                        out.selected = out.id == id
                    }
                    snapshot.output_id = Some(id)
                }
                audio::Command::PlayPause => {
                    if let Some(t) = &mut snapshot.track {
                        let now = chrono::Utc::now().timestamp_millis();
                        let at = t.position(now);
                        t.playing = !t.playing;
                        t.moved_to(at, now);
                    }
                }
                audio::Command::Next => {
                    if let Some(t) = &mut snapshot.track {
                        t.title = "Evening Light".into();
                        t.moved_to(0, chrono::Utc::now().timestamp_millis());
                    }
                }
                audio::Command::Previous => {
                    if let Some(t) = &mut snapshot.track {
                        t.title = "Afterglow".into();
                        t.moved_to(0, chrono::Utc::now().timestamp_millis());
                    }
                }
                audio::Command::Seek { position, .. } => {
                    if let Some(t) = &mut snapshot.track {
                        t.moved_to(position, chrono::Utc::now().timestamp_millis());
                    }
                }
                audio::Command::Shuffle(on) => {
                    if let Some(t) = &mut snapshot.track {
                        t.shuffle = Some(on)
                    }
                }
                audio::Command::Repeat(mode) => {
                    if let Some(t) = &mut snapshot.track {
                        t.repeat = Some(mode)
                    }
                }
                _ => {}
            }
            let _ = events.unbounded_send(Msg::Audio(Arc::new(snapshot.clone())));
        }
    });
    let (send, rx) = mpsc::channel();
    app.t3 = Some(send);
    let catalog = app.catalog.clone();
    std::thread::spawn(move || {
        let emit = |e| {
            let _ = tx.unbounded_send(Msg::T3(e));
        };
        for cmd in rx {
            let id = match cmd {
                Action::Open(id) => id,
                Action::LoadRemote(host, id) => {
                    emit(Event::RemoteProjects(host, id, Ok(live.clone())));
                    continue;
                }
                Action::Start(req) if req.remote.is_some() => {
                    let selected = req.model_selection(&live.catalog).unwrap_or_default();
                    emit(Event::Complete(Outcome::RemoteStarted(Arc::new(
                        t3::RemoteStarted {
                            host: "local".into(),
                            environment: req.environment,
                            thread: "sample".into(),
                            title: req.text.chars().take(50).collect(),
                            project: req.project,
                            preference: t3::ModelPreference::capture(&live.catalog, &selected),
                        },
                    ))));
                    continue;
                }
                Action::Start(req) => {
                    let id = details.len().to_string();
                    let selected = req.model_selection(&catalog).unwrap_or_default();
                    list.threads.insert(
                        id.clone(),
                        Arc::new(t3::Thread {
                            id: id.clone(),
                            title: req.text.chars().take(50).collect(),
                            project: req.project.unwrap_or_else(|| "Scratch".into()),
                            provider: t3::text(&selected["instanceId"]).into(),
                            model: t3::text(&selected["model"]).into(),
                            model_options: selected["options"].clone(),
                            status: "running".into(),
                            active_run: format!("run-{id}"),
                            created: now + 1,
                            ..Default::default()
                        }),
                    );
                    details.insert(
                        id.clone(),
                        t3::Detail {
                            id: id.clone(),
                            messages: vec![t3::Chat::new("user", req.text)],
                            ..Default::default()
                        },
                    );
                    emit(Event::Complete(Outcome::Started(
                        id.clone(),
                        t3::ModelPreference::capture(&catalog, &selected),
                    )));
                    id
                }
                Action::Message(id, _, text, effort) => {
                    if let Some(pick) = effort
                        && let Some(row) = list.threads.get_mut(&id)
                    {
                        let selection = json!({"instanceId":row.provider,"model":row.model,"options":row.model_options});
                        if let Ok(next) = pick.apply(&catalog, &selection) {
                            Arc::make_mut(row).model_options = next["options"].clone();
                        }
                    }
                    if let Some(d) = details.get_mut(&id) {
                        d.messages.push(t3::Chat::new("user", text.text))
                    }
                    emit(Event::Complete(Outcome::Sent(id.clone(), None)));
                    id
                }
                Action::Manage(id, op) => {
                    if let Some(r) = list.threads.get_mut(&id) {
                        let t = Arc::make_mut(r);
                        match op {
                            Organize::Pin => t.pinned = true,
                            Organize::Unpin => t.pinned = false,
                            Organize::Snooze(at) => t.snooze = at,
                            Organize::Wake => t.snooze = 0,
                            Organize::Stop(_) => {
                                t.status = "idle".into();
                                t.active_run.clear()
                            }
                            Organize::Settle => t.settled = true,
                            Organize::Reopen => t.settled = false,
                        }
                    }
                    emit(Event::Complete(Outcome::Changed(id.clone())));
                    id
                }
                Action::Reply(r, _) => {
                    let id = r.thread;
                    if let Some(d) = details.get_mut(&id) {
                        d.requests.clear()
                    }
                    if let Some(t) = list.threads.get_mut(&id) {
                        let t = Arc::make_mut(t);
                        t.request.clear();
                        t.status = "running".into()
                    }
                    emit(Event::Complete(Outcome::Answered(id.clone())));
                    id
                }
                Action::Diff(id, to) => {
                    emit(Event::Complete(Outcome::Patch(id, to, DIFF.into())));
                    continue;
                }
                Action::RefreshModels => continue,
                Action::PrepareVoice => continue,
                Action::Interpret(id, _) => {
                    emit(Event::Interpretation(id, Ok("UNKNOWN".into())));
                    continue;
                }
                Action::Transcribe(id, _) => {
                    emit(Event::Transcript(
                        id,
                        Ok("Keep the retry limit at three and add a test for it.".into()),
                    ));
                    continue;
                }
                Action::Reconnect | Action::RefreshProjects => {
                    emit(Event::Online(catalog.clone()));
                    emit(Event::List(Arc::new(list.clone()), vec![]));
                    continue;
                }
                _ => continue,
            };
            list.sort(now);
            emit(Event::List(Arc::new(list.clone()), vec![]));
            if let Some(detail) = details.get(&id) {
                emit(Event::Content(Arc::new(detail.clone())))
            }
        }
    });
}

/// A made-up cover, a low sun over dark hills.
fn sample_cover() -> image::DynamicImage {
    image::RgbaImage::from_fn(256, 256, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let hill = 178. + 14. * (x / 34.).sin() + 9. * (x / 13. + 1.).cos();
        let sun = 58. - (x - 150.).hypot(y - 132.);
        let sky = y / 256.;
        let [r, g, b] = if y > hill {
            [35., 28., 58.]
        } else if sun > 0. {
            [255., 205., 140.]
        } else {
            [92. + 160. * sky, 70. + 60. * sky, 140. - 30. * sky]
        };
        image::Rgba([r as u8, g as u8, b as u8, 255])
    })
    .into()
}
