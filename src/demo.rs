//! The explicit --demo process never connects to T3 or Windows audio.
use crate::app::{App, Msg, Panel, Picker, Tab};
use iced::futures::channel::mpsc::UnboundedSender;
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

pub fn setup(app: &mut App, scene: &str, tx: UnboundedSender<Msg>) {
    let now = chrono::Utc::now().timestamp_millis();
    let mut list = t3::Sidebar::default();
    for name in ["Atlas", "Orbit", "Scratch"] {
        list.projects.push(t3::Project {
            id: name.into(),
            title: name.into(),
            root: format!(r"C:\Projects\{name}"),
            scratch: name == "Scratch",
            ..Default::default()
        });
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
            id:id.clone(),title:title.into(),project:project.into(),model:"Codex".into(),branch:"main".into(),pinned:i<2,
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
        details.insert(id.clone(),d);
        list.threads.insert(id,Arc::new(row));
    }
    list.sort(now);
    app.online = true;
    app.connection.clear();
    app.catalog = Arc::new(t3::Catalog::parse(
        &json!({"providers":[{"instanceId":"codex","displayName":"Codex","models":[{"slug":"gpt-5.5","name":"GPT-5.5","isDefault":true},{"slug":"gpt-5.4-mini","name":"GPT-5.4 mini"}]}]}),
    ));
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
            playing: true,
        }),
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
    app.audio = Arc::new(snapshot.clone());
    match scene {
        "list" => app.panel = Panel::Threads,
        "review" | "question" | "chat" | "manage" | "diff" | "confirm" | "edit" => {
            let id = match scene {
                "question" => "1",
                "chat" | "manage" => "2",
                _ => "0",
            };
            let _ = app.update(Msg::Open(id.into()));
            let _ = app.update(Msg::T3(Event::Content(Arc::new(details[id].clone()))));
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
        "scratch" | "project" | "model" => {
            app.panel = Panel::Scratch;
            app.picker = match scene {
                "project" => Some(Picker::Project),
                "model" => Some(Picker::Model),
                _ => None,
            };
        }
        "mixer" | "output" => {
            app.panel = Panel::Mixer;
            if scene == "output" {
                app.picker = Some(Picker::Output)
            }
        }
        "settings" => app.panel = Panel::Settings,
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
                        t.playing = !t.playing
                    }
                }
                audio::Command::Next => {
                    if let Some(t) = &mut snapshot.track {
                        t.title = "Evening Light".into()
                    }
                }
                _ => {}
            }
            let _ = events.unbounded_send(Msg::Audio(Arc::new(snapshot.clone())));
        }
    });
    let (send, rx) = mpsc::channel();
    app.t3 = Some(send);
    std::thread::spawn(move || {
        let emit = |e| {
            let _ = tx.unbounded_send(Msg::T3(e));
        };
        for cmd in rx {
            let id = match cmd {
                Action::Open(id) => id,
                Action::Start(req) => {
                    let id = details.len().to_string();
                    list.threads.insert(
                        id.clone(),
                        Arc::new(t3::Thread {
                            id: id.clone(),
                            title: req.text.chars().take(50).collect(),
                            project: req.project.unwrap_or_default(),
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
                            messages: vec![t3::Chat {
                                who: "user".into(),
                                text: req.text,
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    );
                    emit(Event::Complete(Outcome::Started(id.clone())));
                    id
                }
                Action::Message(id, _, text) => {
                    if let Some(d) = details.get_mut(&id) {
                        d.messages.push(t3::Chat {
                            who: "user".into(),
                            text,
                            ..Default::default()
                        })
                    }
                    emit(Event::Complete(Outcome::Sent(id.clone())));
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
                Action::Reconnect => {
                    emit(Event::Online(Arc::default()));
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
