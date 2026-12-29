use super::*;

fn test_app() -> App {
    let mut app = App::empty(Settings::default(), true);
    app.online = true;
    app
}
fn act(a: &mut App, msg: Msg) {
    let _ = a.update(msg);
}
fn write(a: &mut App, s: &str) {
    a.editor = text_editor::Content::with_text(s);
}
fn sample(id: &str, body: &str) -> Arc<t3::Detail> {
    Arc::new(t3::Detail {
        id: id.into(),
        requests: vec![t3::Request {
            id: "q".into(),
            thread: id.into(),
            prompt: body.into(),
            active: true,
            options: vec![t3::Decision {
                id: "accept".into(),
                label: "Allow".into(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    })
}
#[test]
fn opening_scratch_never_starts_t3_and_preserves_drafts() {
    let mut a = test_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    a.online = false;
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.panel, Panel::Scratch);
    assert_eq!(a.launch.project, None);
    write(&mut a, "save this");
    act(&mut a, Msg::Close);
    act(&mut a, Msg::Panel(Panel::Threads));
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.editor.text(), "save this");
    assert!(rx.try_iter().all(|m| matches!(m, t3::Action::Hide)));
}
#[test]
fn thread_drafts_survive_layout_switches_disconnects_and_navigation() {
    let mut a = test_app();
    act(&mut a, Msg::Open("a".into()));
    write(&mut a, "preserved");
    act(&mut a, Msg::Floating(true));
    act(&mut a, Msg::T3(t3::Event::Offline("offline".into())));
    assert_eq!(a.editor.text(), "preserved");
    act(&mut a, Msg::Native(Native::Scratch));
    write(&mut a, "new work");
    act(&mut a, Msg::Open("b".into()));
    assert!(a.editor.text().is_empty());
    act(&mut a, Msg::Open("a".into()));
    assert_eq!(a.editor.text(), "preserved");
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.editor.text(), "new work");
    assert!(a.settings.floating)
}
#[test]
fn draft_ack_only_clears_what_was_sent_and_resets_the_project() {
    let mut a = test_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Native(Native::Scratch));
    a.launch.project = Some("p".into());
    write(&mut a, "send this");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    act(&mut a, Msg::Send(t3::Delivery::Send));
    assert_eq!(
        rx.try_iter()
            .filter(|c| matches!(c, t3::Action::Start(_)))
            .count(),
        1
    );
    write(&mut a, "more");
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Started("z".into()))),
    );
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.editor.text(), "more");
    assert!(a.launch.project.is_none())
}
#[test]
fn submitted_scratch_opens_the_thread_only_while_the_composer_is_open() {
    for blurred in [false, true] {
        let mut a = test_app();
        let (tx, rx) = std::sync::mpsc::channel();
        a.t3 = Some(tx);
        act(&mut a, Msg::Native(Native::Scratch));
        write(&mut a, "start work");
        act(&mut a, Msg::Send(t3::Delivery::Send));
        assert!(matches!(rx.try_recv(), Ok(t3::Action::Start(_))));
        if blurred {
            act(&mut a, Msg::Blur);
        }
        act(
            &mut a,
            Msg::T3(t3::Event::Complete(t3::Outcome::Started("new".into()))),
        );
        if blurred {
            assert_eq!(a.panel, Panel::Compact);
            assert!(rx.try_iter().all(|msg| matches!(msg, t3::Action::Hide)));
        } else {
            assert_eq!(a.panel, Panel::Thread);
            assert_eq!(a.current, "new");
            assert!(matches!(rx.try_recv(), Ok(t3::Action::Open(id)) if id == "new"));
        }
        assert!(a.editor.text().is_empty());
    }
}
#[test]
fn stale_requests_and_disconnected_confirmations_are_removed() {
    let mut a = test_app();
    act(&mut a, Msg::Open("a".into()));
    act(&mut a, Msg::T3(t3::Event::Content(sample("a", "first"))));
    let ticket = a.review.epoch;
    act(&mut a, Msg::Choose(ticket, "accept".into()));
    assert!(a.review.confirm.is_some());
    act(&mut a, Msg::T3(t3::Event::Content(sample("a", "changed"))));
    assert!(a.review.confirm.is_none());
    act(&mut a, Msg::Choose(ticket, "accept".into()));
    assert!(a.review.confirm.is_none());
    act(&mut a, Msg::T3(t3::Event::Offline("offline".into())));
    assert!(a.detail.is_none());
    assert!(a.request().is_none());
}
#[test]
fn muted_alerts_keep_visual_cue_and_do_not_focus() {
    let mut a = test_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    a.settings.chime = false;
    let mut list = t3::Sidebar::default();
    list.threads.insert(
        "a".into(),
        Arc::new(t3::Thread {
            id: "a".into(),
            title: "Example".into(),
            status: "failed".into(),
            ..Default::default()
        }),
    );
    act(
        &mut a,
        Msg::T3(t3::Event::List(Arc::new(list), vec!["a".into()])),
    );
    assert_eq!(a.panel, Panel::Compact);
    assert!(a.alert.is_some());
    assert!(rx.try_iter().all(|c| c != sound::Command::Chime));
}
#[test]
fn failed_patch_waits_for_retry_and_cannot_cancel_an_inflight_write() {
    let mut app = test_app();
    let (tx, rx) = std::sync::mpsc::channel();
    app.t3 = Some(tx);
    act(&mut app, Msg::Open("a".into()));
    let detail = Arc::new(t3::Detail {
        id: "a".into(),
        last_turn: 1,
        ..Default::default()
    });
    act(&mut app, Msg::T3(t3::Event::Content(detail.clone())));
    act(&mut app, Msg::Tab(Tab::Changes));
    app.waiting = true;
    app.sending = Some(("a".into(), "work".into()));
    act(
        &mut app,
        Msg::T3(t3::Event::PatchError("a".into(), 1, "Unavailable".into())),
    );
    act(&mut app, Msg::T3(t3::Event::Content(detail.clone())));
    assert!(app.waiting && app.sending.is_some());
    assert_eq!(
        rx.try_iter()
            .filter(|v| matches!(v, t3::Action::Diff(..)))
            .count(),
        1
    );
    assert!(!app.patch_error.is_empty());
    act(&mut app, Msg::Tab(Tab::Changes));
    assert_eq!(
        rx.try_iter()
            .filter(|v| matches!(v, t3::Action::Diff(..)))
            .count(),
        1
    );
    let next = Arc::new(t3::Detail {
        id: "a".into(),
        last_turn: 2,
        ..Default::default()
    });
    act(&mut app, Msg::T3(t3::Event::Content(next)));
    act(
        &mut app,
        Msg::T3(t3::Event::Complete(t3::Outcome::Patch(
            "a".into(),
            1,
            "old".into(),
        ))),
    );
    assert!(app.patch.is_none());
    act(
        &mut app,
        Msg::T3(t3::Event::Complete(t3::Outcome::Patch(
            "a".into(),
            2,
            "new".into(),
        ))),
    );
    assert_eq!(app.patch.as_deref(), Some("new"));
}

#[test]
fn empty_composer_reopens_in_scratch_while_unfinished_prompts_keep_their_project() {
    let mut a = test_app();
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Project(Some("p".into())));
    act(&mut a, Msg::Mode("full-access"));
    act(&mut a, Msg::Close);
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.launch, t3::Launch::default());
    act(&mut a, Msg::Project(Some("p".into())));
    write(&mut a, "keep my project");
    act(&mut a, Msg::Close);
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.launch.project.as_deref(), Some("p"));
    assert_eq!(a.editor.text(), "keep my project");
}

#[test]
fn settings_back_restores_the_open_panel_and_keeps_reviews_current() {
    let mut a = test_app();
    act(&mut a, Msg::Native(Native::Scratch));
    write(&mut a, "work");
    act(&mut a, Msg::Panel(Panel::Settings));
    act(&mut a, Msg::Floating(true));
    act(&mut a, Msg::Back);
    assert_eq!(a.panel, Panel::Scratch);
    assert_eq!(a.editor.text(), "work");
    act(&mut a, Msg::Open("a".into()));
    act(
        &mut a,
        Msg::T3(t3::Event::Content(sample("a", "a command"))),
    );
    let ticket = a.review.epoch;
    act(&mut a, Msg::Choose(ticket, "accept".into()));
    act(&mut a, Msg::Panel(Panel::Settings));
    act(&mut a, Msg::Floating(false));
    act(
        &mut a,
        Msg::T3(t3::Event::Content(sample("a", "updated while in Settings"))),
    );
    act(&mut a, Msg::Back);
    assert_eq!(a.panel, Panel::Thread);
    assert_eq!(a.tab, Tab::Review);
    assert_eq!(a.request().unwrap().prompt, "updated while in Settings");
    assert!(a.review.confirm.is_none());
    assert_ne!(a.review.epoch, ticket);
}
#[test]
fn rescaling_does_not_reveal_the_hidden_bar() {
    let mut a = test_app();
    act(&mut a, Msg::Native(Native::Toggle));
    act(&mut a, Msg::Native(Native::Reposition));
    assert!(a.hidden);
    act(&mut a, Msg::Native(Native::Toggle));
    assert!(!a.hidden);
}
