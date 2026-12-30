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
fn draft_ack_keeps_a_newer_edit_with_its_project() {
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
        Msg::T3(t3::Event::Complete(t3::Outcome::Started("z".into(), None))),
    );
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.editor.text(), "more");
    assert_eq!(a.launch.project.as_deref(), Some("p"))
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
            Msg::T3(t3::Event::Complete(t3::Outcome::Started(
                "new".into(),
                None,
            ))),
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
    app.sending = Some(drafts::PendingSend {
        remote: false,
        key: DraftKey::Thread("a".into()),
        body: "work".into(),
        reply_effort: None,
    });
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
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Mode(t3::PermissionMode::FullAccess));
    assert_eq!(a.launch.mode, t3::PermissionMode::FullAccess);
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

fn project_app() -> App {
    use serde_json::json;
    let mut app = test_app();
    app.panel = Panel::Threads;
    app.catalog = Arc::new(t3::Catalog::parse(
        &json!({"environment":{"environmentId":"here","label":"Studio"}}),
    ));
    app.list = Arc::new(t3::Sidebar::from_value(
        &json!({
        "projects":[
            {"id":"p","title":"Atlas","workspaceRoot":"C:/one","defaultThreadEnvMode":"worktree","defaultModelSelection":{"instanceId":"test","model":"fixture"}},
            {"id":"q","title":"Atlas","workspaceRoot":"C:/two"},
            {"id":"s","title":"No project"}
        ],
        "threads":[
            {"id":"a","projectId":"p","title":"Clean up"},
            {"id":"b","projectId":"q","title":"Review","pendingRuntimeRequest":{"id":"r","kind":"command"}},
            {"id":"c","projectId":"s","title":"Draft an email"}
        ]}),
        false,
        false,
        0,
    ));
    app
}

#[test]
fn environment_browser_refreshes_both_entry_points_without_sending_a_prompt() {
    for composing in [false, true] {
        let mut app = project_app();
        let (tx, rx) = std::sync::mpsc::channel();
        app.t3 = Some(tx);
        if composing {
            act(&mut app, Msg::NewIn("p".into()));
            write(&mut app, "unsent draft");
            act(&mut app, Msg::Picker(Some(Picker::Environment)));
        } else {
            act(&mut app, Msg::Browse(Some(Directory::Environments)));
        }
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [t3::Action::RefreshEnvironments]
        );
        if composing {
            act(&mut app, Msg::Send(t3::Delivery::Send));
            assert!(rx.try_recv().is_err());
            assert!(!app.waiting);
            assert_eq!(app.editor.text(), "unsent draft");
        }
    }
}

#[test]
fn project_filter_is_by_id_and_search_matches_environment_and_scratch() {
    let mut a = project_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Browse(Some(Directory::Environments)));
    assert_eq!(rx.try_recv().unwrap(), t3::Action::RefreshEnvironments);
    act(&mut a, Msg::Browse(Some(Directory::Projects)));
    act(&mut a, Msg::FindProject("one".into()));
    act(&mut a, Msg::Scope(Some("p".into())));
    assert_eq!(a.directory, None);
    assert!(a.project_query.is_empty());
    assert!(a.matches_thread(&a.list.threads["a"], "studio"));
    assert!(!a.matches_thread(&a.list.threads["b"], "atlas"));
    assert_eq!(a.activity().2, 1);
    act(&mut a, Msg::Attention);
    assert!(a.project_filter.is_none());
    assert!(a.matches_thread(&a.list.threads["b"], ""));
    act(&mut a, Msg::Attention);
    assert!(a.matches_thread(&a.list.threads["c"], "scratch"));
    assert!(a.matches_thread(&a.list.threads["c"], "no project"));
    assert!(!a.matches_thread(&a.list.threads["a"], "scratch"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn browse_never_launches_t3_or_retargets_a_draft_and_preserves_the_hotkey_default() {
    let mut a = project_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Scope(Some("p".into())));
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.launch.project, None);
    act(&mut a, Msg::Panel(Panel::Threads));
    act(&mut a, Msg::NewIn("p".into()));
    assert_eq!(a.panel, Panel::Scratch);
    assert_eq!(a.launch.project.as_deref(), Some("p"));
    assert!(a.launch.worktree);
    assert_eq!(a.launch.selection.as_ref().unwrap()["model"], "fixture");
    write(&mut a, "one");
    act(&mut a, Msg::Panel(Panel::Threads));
    act(&mut a, Msg::NewIn("q".into()));
    assert_eq!(a.editor.text(), "");
    assert_eq!(a.launch.project.as_deref(), Some("q"));
    write(&mut a, "two");
    act(&mut a, Msg::NewIn("p".into()));
    assert_eq!(a.editor.text(), "one");
    assert!(a.launch.worktree);
    act(&mut a, Msg::Project(Some("q".into())));
    assert_eq!(a.editor.text(), "two");
    assert!(!a.launch.worktree && a.launch.selection.is_none());
    assert!(a.error.is_empty());
    assert!(rx.try_recv().is_err());
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let t3::Action::Start(launch) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(launch.project.as_deref(), Some("q"));
    assert_eq!(launch.text, "two");
    assert_eq!(launch.environment, "here");
}

#[test]
fn escape_leaves_the_directory_and_removed_projects_clear_the_scope() {
    let mut a = project_app();
    act(&mut a, Msg::Scope(Some("p".into())));
    act(&mut a, Msg::Browse(Some(Directory::Projects)));
    act(&mut a, Msg::FindProject("atlas".into()));
    act(&mut a, Msg::Back);
    assert_eq!(a.panel, Panel::Threads);
    assert!(a.directory.is_none() && a.project_query.is_empty());
    act(&mut a, Msg::T3(t3::Event::List(Arc::default(), vec![])));
    assert!(a.project_filter.is_none());
    act(&mut a, Msg::NewIn("p".into()));
    assert_eq!(a.panel, Panel::Threads);
    assert!(a.launch.project.is_none());
}

#[test]
fn refreshing_projects_in_the_split_view_does_not_reopen_the_current_thread() {
    let mut a = project_app();
    act(&mut a, Msg::Open("a".into()));
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Browse(Some(Directory::Projects)));
    act(&mut a, Msg::Refresh);
    assert_eq!(rx.try_recv().unwrap(), t3::Action::RefreshProjects);
    assert_eq!(a.directory, Some(Directory::Projects));
    act(&mut a, Msg::T3(t3::Event::Offline("offline".into())));
    act(&mut a, Msg::Refresh);
    assert_eq!(rx.try_recv().unwrap(), t3::Action::Reconnect);
    assert!(rx.try_recv().is_err());
}

#[test]
fn missing_and_changed_project_icons_remove_previously_cached_images() {
    let mut a = project_app();
    let key = a.list.project("p").unwrap().favicon.clone().unwrap();
    let pixels = Arc::new(image::RgbaImage::new(2, 2));
    let loaded = || Msg::T3(t3::Event::Artwork(key.clone(), Some(pixels.clone())));
    act(&mut a, loaded());
    assert!(a.artwork.contains_key(&key));
    act(&mut a, Msg::T3(t3::Event::Artwork(key.clone(), None)));
    assert!(a.artwork.is_empty());
    act(&mut a, loaded());
    let mut list = (*a.list).clone();
    list.apply(
        &serde_json::json!({"kind":"project.updated","project":{"id":"p","title":"Atlas",
        "workspaceRoot":"C:/one", "projectIcon":{"kind":"emoji","emoji":"🍃"}}}),
    );
    act(&mut a, Msg::T3(t3::Event::List(Arc::new(list), vec![])));
    act(&mut a, loaded());
    assert!(a.artwork.is_empty());
}

#[test]
fn changing_the_t3_profile_does_not_move_a_project_draft() {
    let mut a = project_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::NewIn("p".into()));
    write(&mut a, "stay here");
    let other = t3::Catalog::parse(
        &serde_json::json!({"environment":{"environmentId":"another","label":"Other"}}),
    );
    act(&mut a, Msg::T3(t3::Event::Online(Arc::new(other))));
    act(&mut a, Msg::Send(t3::Delivery::Send));
    assert!(!a.error.is_empty());
    assert_eq!(a.editor.text(), "stay here");
    assert!(rx.try_recv().is_err());
    act(&mut a, Msg::Project(None));
    act(&mut a, Msg::Send(t3::Delivery::Send));
    assert!(matches!(rx.try_recv(), Ok(t3::Action::Start(_))));
}

#[test]
fn project_shortcuts_park_scratch_and_restore_each_drafts_options() {
    let mut a = project_app();
    act(&mut a, Msg::Native(Native::Scratch));
    write(&mut a, "scratch");
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Mode(t3::PermissionMode::ApprovalRequired));
    act(&mut a, Msg::Picker(None));
    act(&mut a, Msg::NewIn("p".into()));
    assert!(a.editor.text().is_empty());
    assert_eq!(a.launch.mode, t3::PermissionMode::Auto);
    act(&mut a, Msg::BaseRef("origin/dev".into()));
    write(&mut a, "local");
    act(&mut a, Msg::NewIn("s".into()));
    assert_eq!(a.editor.text(), "scratch");
    assert!(a.launch.mode == t3::PermissionMode::ApprovalRequired && a.launch.project.is_none());
    act(&mut a, Msg::NewIn("p".into()));
    assert_eq!(a.editor.text(), "local");
    assert_eq!(a.launch.base_ref, "origin/dev");
    assert!(a.launch.worktree);
}

#[test]
fn choosing_a_destination_in_the_composer_moves_an_uncontested_prompt() {
    let mut a = project_app();
    act(&mut a, Msg::Native(Native::Scratch));
    write(&mut a, "ready");
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Mode(t3::PermissionMode::ApprovalRequired));
    act(&mut a, Msg::Picker(None));
    act(&mut a, Msg::Project(Some("p".into())));
    assert_eq!(a.editor.text(), "ready");
    assert!(a.launch.mode == t3::PermissionMode::ApprovalRequired && a.launch.worktree);
    act(&mut a, Msg::Project(Some("q".into())));
    assert_eq!(a.editor.text(), "ready");
    assert!(!a.launch.worktree && a.launch.selection.is_none());
    act(&mut a, Msg::NewIn("s".into()));
    assert!(a.editor.text().is_empty());
}

#[test]
fn late_start_never_moves_another_project_or_clears_its_identical_text() {
    let mut a = project_app();
    act(&mut a, Msg::NewIn("p".into()));
    write(&mut a, "test");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    act(&mut a, Msg::NewIn("q".into()));
    write(&mut a, "test");
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Started("z".into(), None))),
    );
    assert_eq!(a.panel, Panel::Scratch);
    assert_eq!(a.launch.project.as_deref(), Some("q"));
    assert_eq!(a.editor.text(), "test");
    act(&mut a, Msg::NewIn("p".into()));
    assert!(a.editor.text().is_empty());
}
fn profiles() -> Arc<t3::Catalog> {
    Arc::new(t3::Catalog::parse(&serde_json::json!({
        "environment":{"environmentId":"here","label":"Studio"},
        "providers":[
            {"instanceId":"team","driver":"claudeAgent","displayName":"Claude (Team)","models":[{"slug":"opus","name":"Opus"}]},
            {"instanceId":"claudeAgent","driver":"claudeAgent","displayName":"Claude (Studio)","models":[{"slug":"opus","name":"Opus"}]}
        ]
    })))
}

#[test]
fn pick_by_profile_identity_then_choose_project_and_start_in_the_selected_account() {
    let mut a = project_app();
    a.catalog = profiles();
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Profile(ModelScope::Profile("team".into())));
    assert!(a.launch.selection.is_none());
    act(&mut a, Msg::Model(Some(("team".into(), "opus".into()))));
    act(&mut a, Msg::Picker(None));
    act(&mut a, Msg::Project(Some("p".into())));
    write(&mut a, "start");
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let Ok(t3::Action::Start(req)) = rx.try_recv() else {
        panic!()
    };
    assert_eq!(req.project.as_deref(), Some("p"));
    assert_eq!(
        req.selection.unwrap(),
        serde_json::json!({"instanceId":"team","model":"opus"})
    );
}

#[test]
fn a_removed_profile_cannot_silently_switch_to_another_account() {
    let mut a = project_app();
    a.catalog = profiles();
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Model(Some(("deleted".into(), "opus".into()))));
    assert_eq!(a.picker, Some(Picker::Model));
    assert!(!a.error.is_empty());
    act(&mut a, Msg::Model(Some(("team".into(), "opus".into()))));
    assert_eq!(a.picker, Some(Picker::Model));
    assert!(a.error.is_empty());
    act(&mut a, Msg::Picker(None));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    assert_eq!(a.model_scope, ModelScope::Profile("team".into()));
    act(&mut a, Msg::Model(None));
    assert!(a.launch.selection.is_none());
}
#[test]
fn model_search_and_favorites_respect_instance_visibility() {
    let mut a = project_app();
    a.catalog = profiles();
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    let catalog = Arc::make_mut(&mut a.catalog);
    catalog.models[0].favorite = true;
    act(&mut a, Msg::Profile(ModelScope::Favorites));
    assert_eq!(a.visible_models()[0].0.id, "claudeAgent");
    assert_eq!(a.visible_models().len(), 1);
    act(&mut a, Msg::Filter("CT opus".into()));
    assert_eq!(a.visible_models()[0].0.id, "team");
    assert_eq!(a.visible_models().len(), 1);
    act(&mut a, Msg::Filter("opus".into()));
    assert_eq!(a.visible_models().len(), 2);
    Arc::make_mut(&mut a.catalog).models[1].hidden = true;
    assert_eq!(a.visible_models().len(), 1);
    act(&mut a, Msg::Profile(ModelScope::Profile("team".into())));
    assert!(a.filter.is_empty() && a.visible_models().is_empty());
}

fn effort_app() -> App {
    use serde_json::json;
    let mut a = project_app();
    a.catalog = Arc::new(t3::Catalog::parse(&json!({
        "environment":{"environmentId":"here"},
        "providers":[
            {"instanceId":"test","models":[{"slug":"fixture","isDefault":true,"capabilities":{"optionDescriptors":[
                {"type":"select","id":"reasoningEffort","label":"Reasoning","options":[
                    {"id":"medium","label":"Medium","isDefault":true},{"id":"high","label":"High"},{"id":"xhigh","label":"Extra High"}]}
            ]}},{"slug":"simple"}]},
            {"instanceId":"other","models":[{"slug":"fixture","capabilities":{"optionDescriptors":[
                {"type":"select","id":"effort","label":"Reasoning","options":[{"id":"low","label":"Low","isDefault":true}]}
            ]}}]}
        ]
    })));
    let list = Arc::make_mut(&mut a.list);
    list.projects
        .iter_mut()
        .find(|p| p.id == "p")
        .unwrap()
        .model = json!({
        "instanceId":"test","model":"fixture","options":[{"id":"reasoningEffort","value":"high"},{"id":"serviceTier","value":"fast"}]
    });
    for thread in list.threads.values_mut() {
        let row = Arc::make_mut(thread);
        row.provider = "test".into();
        row.model = "fixture".into();
        row.model_options = json!([{"id":"reasoningEffort","value":"high"}]);
    }
    a
}

fn choose_level(a: &mut App, index: usize) {
    let state = a.effort_state().unwrap();
    let choice = state
        .control
        .choice(state.model, &state.control.levels[index]);
    act(a, Msg::Effort(choice));
}

#[test]
fn project_reasoning_is_visible_and_the_override_stays_with_its_draft() {
    let mut a = effort_app();
    act(&mut a, Msg::NewIn("p".into()));
    assert_eq!(a.effort_state().unwrap().label(), "High");
    write(&mut a, "project work");
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    choose_level(&mut a, 2);
    assert_eq!(a.picker, Some(Picker::Model));
    act(&mut a, Msg::Mode(t3::PermissionMode::AutoAcceptEdits));
    act(&mut a, Msg::Picker(None));
    assert_eq!(a.effort_state().unwrap().label(), "Extra High");
    act(&mut a, Msg::NewIn("s".into()));
    assert_eq!(a.effort_state().unwrap().label(), "Medium");
    assert_eq!(a.launch.mode, t3::PermissionMode::Auto);
    assert!(a.launch.effort.is_none());
    act(&mut a, Msg::NewIn("p".into()));
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let Ok(t3::Action::Start(req)) = rx.try_recv() else {
        panic!()
    };
    assert_eq!(
        req.model_selection(&a.catalog).unwrap()["options"],
        serde_json::json!([
            {"id":"serviceTier","value":"fast"},{"id":"reasoningEffort","value":"xhigh"}
        ])
    );
    assert_eq!(req.text, "project work");
    assert_eq!(req.mode, t3::PermissionMode::AutoAcceptEdits);
}

#[test]
fn model_picker_offers_only_the_selected_models_efforts_and_guards_late_clicks() {
    let mut a = effort_app();
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Model(Some(("test".into(), "fixture".into()))));
    assert_eq!(a.picker, Some(Picker::Model));
    choose_level(&mut a, 2);
    let old = a.launch.effort.clone().unwrap();
    assert_eq!(a.picker, Some(Picker::Model));
    act(&mut a, Msg::Model(Some(("other".into(), "fixture".into()))));
    assert_eq!(a.effort_state().unwrap().label(), "Low");
    assert!(a.launch.effort.is_none());
    act(&mut a, Msg::Effort(old));
    assert!(a.launch.effort.is_none() && !a.error.is_empty());
    act(&mut a, Msg::Model(Some(("test".into(), "simple".into()))));
    assert!(a.effort_state().is_none());
    assert_eq!(a.picker, Some(Picker::Model));
    act(&mut a, Msg::Model(None));
    assert!(a.launch.effort.is_none());
}

#[test]
fn followup_reasoning_is_local_to_its_thread_and_does_not_change_a_steer() {
    let mut a = effort_app();
    act(&mut a, Msg::Open("a".into()));
    assert_eq!(a.effort_state().unwrap().label(), "High");
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    choose_level(&mut a, 2);
    act(&mut a, Msg::Open("b".into()));
    assert_eq!(a.effort_state().unwrap().label(), "High");
    act(&mut a, Msg::Open("a".into()));
    assert_eq!(a.effort_state().unwrap().label(), "Extra High");
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    Arc::make_mut(Arc::make_mut(&mut a.list).threads.get_mut("a").unwrap()).active_run =
        "run".into();
    write(&mut a, "steer");
    act(&mut a, Msg::Send(t3::Delivery::Steer("run".into())));
    assert!(matches!(
        rx.try_recv(),
        Ok(t3::Action::Message(_, t3::Delivery::Steer(_), _, None))
    ));
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Sent("a".into(), None))),
    );
    write(&mut a, "queue");
    act(&mut a, Msg::Send(t3::Delivery::Queue("run".into())));
    assert!(
        matches!(rx.try_recv(), Ok(t3::Action::Message(_,t3::Delivery::Queue(_),_,Some(p))) if p.value == "xhigh")
    );
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Sent("a".into(), None))),
    );
    assert!(a.reply_efforts.is_empty());
}

#[test]
fn browsing_another_account_cannot_apply_a_level_to_the_previous_one() {
    let mut a = effort_app();
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    assert!(a.selected_model_visible());
    act(&mut a, Msg::Profile(ModelScope::Profile("other".into())));
    assert!(!a.selected_model_visible());
    choose_level(&mut a, 2);
    assert!(a.launch.effort.is_none());
    assert_eq!(a.picker, Some(Picker::Model));
    act(&mut a, Msg::Model(Some(("other".into(), "fixture".into()))));
    assert!(a.selected_model_visible());
    choose_level(&mut a, 0);
    assert_eq!(a.launch.effort.unwrap().provider, "other");
}

#[test]
fn browsing_or_dismissing_effort_leaves_the_environment_default_implicit() {
    let mut a = effort_app();
    act(&mut a, Msg::Native(Native::Scratch));
    let before = a.launch.model_selection(&a.catalog).unwrap();
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    assert_eq!(a.effort_state().unwrap().label(), "Medium");
    act(&mut a, Msg::Back);
    assert!(a.launch.effort.is_none() && a.launch.selection.is_none());
    assert_eq!(before, a.launch.model_selection(&a.catalog).unwrap());
    assert!(before["options"].is_null());
}

#[test]
fn permission_changes_require_the_new_thread_model_picker_and_reset_after_send() {
    use t3::PermissionMode::*;
    let mut a = effort_app();
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.launch.mode, Auto);
    act(&mut a, Msg::Mode(FullAccess));
    assert_eq!(a.launch.mode, Auto);
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Mode(ApprovalRequired));
    act(&mut a, Msg::Filter("fixture".into()));
    act(&mut a, Msg::Model(Some(("test".into(), "fixture".into()))));
    choose_level(&mut a, 2);
    assert_eq!(a.filter, "fixture");
    assert_eq!(a.launch.mode, ApprovalRequired);
    act(&mut a, Msg::Model(None));
    assert_eq!(a.launch.mode, ApprovalRequired);
    assert!(a.launch.effort.is_none() && a.launch.selection.is_none());
    act(&mut a, Msg::Back);
    act(&mut a, Msg::Mode(FullAccess));
    assert_eq!(a.launch.mode, ApprovalRequired);
    write(&mut a, "test");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Started("a".into(), None))),
    );
    assert_eq!(a.panel, Panel::Thread);
    assert_eq!(a.launch.mode, Auto);
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Mode(FullAccess));
    assert_eq!(a.launch.mode, Auto);
    choose_level(&mut a, 2);
    assert!(a.picker.is_none());
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.launch.mode, Auto);
    assert!(a.launch.effort.is_none());
}

#[test]
fn offline_model_picker_can_set_permissions_without_starting_t3() {
    let mut a = test_app();
    a.online = false;
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Mode(t3::PermissionMode::ApprovalRequired));
    act(&mut a, Msg::Picker(None));
    assert!(rx.try_recv().is_err());
    write(&mut a, "test");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let Ok(t3::Action::Start(req)) = rx.try_recv() else {
        panic!()
    };
    assert_eq!(req.mode, t3::PermissionMode::ApprovalRequired);
    assert!(req.selection.is_none());
}

// Exercise the actual Iced hit regions even when the host monitor is wide.
fn click_messages(app: &App, x: u32, y: u32) -> Vec<Msg> {
    use iced::{
        Event, Font, Pixels, Point, Renderer, Size,
        advanced::{Layout, Shell, clipboard, layout, widget::Tree},
        mouse,
    };
    let (w, h) = app.dimensions();
    let mut view = app.view();
    let mut tree = Tree::new(view.as_widget());
    let renderer = Renderer::new(Font::with_name("Segoe UI"), Pixels(16.));
    let size = Size::new(w as f32, h as f32);
    let node = view
        .as_widget_mut()
        .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
    let layout = Layout::new(&node);
    let cursor = mouse::Cursor::Available(Point::new(x as f32, y as f32));
    let mut messages = Vec::new();
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        view.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(event),
            layout,
            cursor,
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &node.bounds(),
        );
    }
    messages
}

fn click_app(app: &mut App, x: u32, y: u32) {
    let mut messages = click_messages(app, x, y);
    assert_eq!(messages.len(), 1, "Expected one click at {x}, {y}");
    act(app, messages.pop().unwrap());
}

#[test]
fn picking_a_desktop_machine_preserves_the_draft_and_targets_only_that_machine() {
    for (floating, composing) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut a = project_app();
        a.settings.floating = floating;
        a.surface.display = Some(window::Display {
            width: 1200,
            height: 1080,
            dpi: 96,
            ..Default::default()
        });
        let (tx, rx) = std::sync::mpsc::channel();
        a.t3 = Some(tx);
        for name in ["Laptop", "Workshop"] {
            Arc::make_mut(&mut a.catalog).linked.push(t3::Environment {
                id: name.into(),
                label: name.into(),
                machine: "laptop".into(),
                projects: vec![t3::DesktopProject {
                    id: "p".into(),
                    title: "Atlas".into(),
                    icon: t3::ProjectIcon::automatic("Atlas"),
                    threads: vec![t3::DesktopThread {
                        id: "a".into(),
                        title: "Remote topic".into(),
                    }],
                }],
            });
        }
        if composing {
            act(&mut a, Msg::NewIn("p".into()));
            write(&mut a, "Local unsent prompt");
            act(&mut a, Msg::Picker(Some(Picker::Environment)));
        } else {
            act(&mut a, Msg::Browse(Some(Directory::Environments)));
        }
        let initial = a.launch.clone();
        assert_eq!(rx.try_recv().unwrap(), t3::Action::RefreshEnvironments);
        let offset = if floating && composing { 302 } else { 0 };
        let top = if floating { 8 } else { 0 };
        click_app(&mut a, offset + 85, top + 264);
        assert_eq!(a.remote.as_deref(), Some("Workshop"));
        assert!(rx.try_recv().is_err());
        act(
            &mut a,
            Msg::OpenInDesktop("Laptop".into(), Some("a".into())),
        );
        act(&mut a, Msg::Send(t3::Delivery::Send));
        assert!(rx.try_recv().is_err());
        let x = if floating { 302 } else { 0 };
        click_app(&mut a, x + 107, top + 209);
        assert_eq!(
            rx.try_recv().unwrap(),
            t3::Action::DesktopEnvironment("Workshop".into(), Some("a".into()))
        );
        assert!(rx.try_recv().is_err());
        act(&mut a, Msg::Back);
        assert!(a.remote.is_none());
        assert_eq!(initial, a.launch);
        if composing {
            assert_eq!(a.picker, Some(Picker::Environment));
            assert_eq!(a.editor.text(), "Local unsent prompt");
        } else {
            assert_eq!(a.directory, Some(Directory::Environments));
        }
    }
}

#[test]
fn local_scope_and_catalog_refresh_clear_a_stale_machine_view() {
    let mut a = project_app();
    a.settings.floating = true;
    a.surface.display = Some(window::Display {
        width: 1200,
        height: 1080,
        dpi: 96,
        ..Default::default()
    });
    let original = a.catalog.clone();
    Arc::make_mut(&mut a.catalog).linked.push(t3::Environment {
        id: "away".into(),
        label: "Workshop".into(),
        ..Default::default()
    });
    act(&mut a, Msg::Browse(Some(Directory::Environments)));
    act(&mut a, Msg::BrowseMachine("away".into()));
    assert!(a.remote.is_some());
    act(&mut a, Msg::Scope(Some("p".into())));
    assert!(a.remote.is_none());
    assert_eq!(a.project_filter.as_deref(), Some("p"));
    act(&mut a, Msg::Browse(Some(Directory::Environments)));
    act(&mut a, Msg::BrowseMachine("away".into()));
    assert!(a.remote.is_some());
    act(&mut a, Msg::T3(t3::Event::Online(original)));
    assert!(a.remote.is_none());
    assert_eq!(a.directory, Some(Directory::Environments));
}

#[test]
fn narrow_model_picker_has_clickable_reasoning_and_permission_choices() {
    use t3::PermissionMode::*;
    for (width, floating, popup) in [(630, false, (502, 510)), (910, true, (800, 626))] {
        let mut a = test_app();
        a.settings.floating = floating;
        a.surface.display = Some(window::Display {
            width,
            height: 1080,
            dpi: 96,
            ..Default::default()
        });
        let (events, _rx) = iced::futures::channel::mpsc::unbounded();
        crate::demo::setup(&mut a, "reasoning", events);
        assert!(!a.wide_model_picker());
        assert_eq!(a.dimensions(), popup);
        let (x, y) = if floating { (302, 8) } else { (0, 0) };
        assert_eq!(a.effort_state().unwrap().label(), "Persistent");
        click_app(&mut a, x + 385, y + 306);
        assert_eq!(a.effort_state().unwrap().label(), "Extra High");
        let (w, h) = a.dimensions();
        for (right, expected) in [
            (318, ApprovalRequired),
            (226, AutoAcceptEdits),
            (65, FullAccess),
            (145, Auto),
        ] {
            click_app(&mut a, w - right, h - 34);
            assert_eq!(a.launch.mode, expected);
            assert_eq!(a.picker, Some(Picker::Model));
        }
        click_app(&mut a, w - 40, y + 77);
        assert_eq!(a.picker, None);
    }
}

#[test]
fn accepted_model_and_reasoning_survive_restart_without_carrying_permissions() {
    let mut a = effort_app();
    act(&mut a, Msg::NewIn("p".into()));
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    choose_level(&mut a, 2);
    act(&mut a, Msg::Mode(t3::PermissionMode::FullAccess));
    act(&mut a, Msg::Picker(None));
    write(&mut a, "private prompt");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    act(&mut a, Msg::T3(t3::Event::Failed("offline".into())));
    assert!(a.settings.last_model.is_none());
    let used =
        t3::ModelPreference::capture(&a.catalog, &a.launch.model_selection(&a.catalog).unwrap())
            .unwrap();
    act(&mut a, Msg::Send(t3::Delivery::Send));
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Started(
            "a".into(),
            Some(used),
        ))),
    );
    let data = serde_json::to_string(&a.settings).unwrap();
    for unexpected in [
        "private prompt",
        "serviceTier",
        "full-access",
        "workspaceRoot",
    ] {
        assert!(!data.contains(unexpected));
    }
    let mut resumed = effort_app();
    resumed.settings = serde_json::from_str(&data).unwrap();
    act(&mut resumed, Msg::Native(Native::Scratch));
    assert_eq!(resumed.selection()["instanceId"], "test");
    assert_eq!(resumed.selection()["model"], "fixture");
    assert_eq!(resumed.effort_state().unwrap().label(), "Extra High");
    assert_eq!(resumed.launch.mode, t3::PermissionMode::Auto);
    assert_eq!(
        resumed.launch.model_selection(&resumed.catalog).unwrap()["options"],
        serde_json::json!([{"id":"reasoningEffort","value":"xhigh"}])
    );
    act(&mut resumed, Msg::NewIn("p".into()));
    assert_eq!(resumed.effort_state().unwrap().label(), "Extra High");
    assert_eq!(
        resumed.launch.model_selection(&resumed.catalog).unwrap()["options"][0]["id"],
        "serviceTier"
    );
    assert!(resumed.launch.worktree);
    act(&mut resumed, Msg::Picker(Some(Picker::Model)));
    act(&mut resumed, Msg::Model(None));
    assert!(resumed.launch.effort.is_none());
    assert_eq!(resumed.effort_state().unwrap().label(), "Medium");
}

#[test]
fn accepted_followup_is_remembered_without_retargeting_another_draft() {
    use serde_json::json;
    let mut a = effort_app();
    act(&mut a, Msg::NewIn("p".into()));
    write(&mut a, "unfinished");
    act(&mut a, Msg::Open("a".into()));
    write(&mut a, "reply");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let accepted =
        t3::ModelPreference::capture(&a.catalog, &json!({"instanceId":"other","model":"fixture"}))
            .unwrap();
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Sent(
            "a".into(),
            Some(accepted),
        ))),
    );
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.launch.project.as_deref(), Some("p"));
    assert_eq!(a.editor.text(), "unfinished");
    assert_eq!(a.effort_state().unwrap().label(), "High");
    act(&mut a, Msg::NewIn("s".into()));
    assert_eq!(a.selection()["instanceId"], "other");
    assert_eq!(a.effort_state().unwrap().label(), "Low");
    act(&mut a, Msg::Open("b".into()));
    assert_eq!(a.effort_state().unwrap().label(), "High");
}

#[test]
fn project_button_has_a_gutter_before_the_scrollbar() {
    let mut a = project_app();
    for i in 0..18 {
        Arc::make_mut(&mut a.list)
            .projects
            .push(t3::Project::parse(&serde_json::json!({
                "id": format!("p{i}"), "title":format!("More {i}")
            })));
    }
    act(&mut a, Msg::Browse(Some(Directory::Projects)));
    a.surface.display = Some(window::Display {
        width: 1280,
        height: 960,
        dpi: 96,
        ..Default::default()
    });
    for (floating, width, y) in [(false, 502, 238), (true, 301, 246)] {
        a.settings.floating = floating;
        let new_at = |x| {
            click_messages(&a, x, y)
                .iter()
                .any(|m| matches!(m, Msg::NewIn(_)))
        };
        assert!(new_at(width - 52));
        assert!(
            !new_at(width - 22),
            "The button extends into the scrollbar gutter"
        );
    }
}

#[test]
fn quieting_calls_tells_the_worker_and_quitting_releases_it() {
    let mut a = test_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    let _ = a.update(Msg::QuietCalls);
    let _ = a.update(Msg::QuietCalls);
    assert_eq!(
        rx.try_iter()
            .filter(|c| matches!(c, sound::Command::QuietCalls(_)))
            .collect::<Vec<_>>(),
        [
            sound::Command::QuietCalls(false),
            sound::Command::QuietCalls(true)
        ]
    );
    let _ = a.update(Msg::Quit);
    assert_eq!(
        rx.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
    // The tray has its own way out.
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    let _ = a.update(Msg::Native(Native::Quit));
    assert!(
        rx.try_iter()
            .all(|c| matches!(c, sound::Command::MixerVisible(_)))
    );
    assert_eq!(
        rx.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
}

#[test]
fn only_the_sound_panel_can_toggle_the_microphone() {
    let mut a = test_app();
    a.audio = Arc::new(sound::Snapshot {
        mic_id: Some("input".into()),
        mic_muted: Some(false),
        ..Default::default()
    });
    for x in [350, 365, 380, 395, 405, 415, 440] {
        assert!(
            !click_messages(&a, x, 23)
                .iter()
                .any(|m| matches!(m, Msg::Sound(sound::Command::SetMic { .. })))
        );
    }
    click_app(&mut a, 405, 23);
    assert_eq!(a.panel, Panel::Mixer);
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    click_app(&mut a, 225, 192);
    assert!(
        matches!(rx.try_recv(), Ok(sound::Command::SetMic { id, expected_muted: false, muted:true }) if id == "input")
    );
}

#[test]
fn agent_activity_prioritizes_decisions_and_recovers_after_resolution() {
    let mut a = test_app();
    assert_eq!(a.activity(), (Activity::Idle, 0, 0));
    let mut list = t3::Sidebar::default();
    for (id, status) in [
        ("work", "running"),
        ("old", "failed"),
        ("other", "completed"),
    ] {
        list.threads.insert(
            id.into(),
            Arc::new(t3::Thread {
                id: id.into(),
                status: status.into(),
                ..Default::default()
            }),
        );
    }
    a.list = Arc::new(list);
    assert_eq!(a.activity(), (Activity::Working, 1, 0));
    for kind in ["command", "user_input"] {
        let row = Arc::make_mut(Arc::make_mut(&mut a.list).threads.get_mut("other").unwrap());
        row.request = "req".into();
        row.request_kind = kind.into();
        assert_eq!(a.activity(), (Activity::Attention, 1, 1));
        Arc::make_mut(Arc::make_mut(&mut a.list).threads.get_mut("other").unwrap())
            .request
            .clear();
        assert_eq!(a.activity(), (Activity::Working, 1, 0));
    }
    a.alert = Some(("old".into(), "Error".into()));
    assert_eq!(a.activity().0, Activity::Attention);
    act(&mut a, Msg::Clear);
    assert_eq!(a.activity().0, Activity::Working);
    a.online = false;
    assert_eq!(a.activity(), (Activity::Offline, 0, 0));
}

#[test]
fn icon_choices_are_selectable_and_persist_without_touching_other_preferences() {
    let mut a = test_app();
    assert_eq!(a.settings.agent_icon, AgentIcon::Pip);
    a.settings.chime = false;
    act(&mut a, Msg::Panel(Panel::Settings));
    for (i, icon) in AgentIcon::ALL.into_iter().enumerate() {
        click_app(&mut a, 108, 223);
        assert_eq!(a.picker, Some(Picker::Agent));
        click_app(&mut a, 172, 171 + i as u32 * 65);
        assert_eq!(a.picker, None);
        let restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&a.settings).unwrap()).unwrap();
        assert_eq!(restored.agent_icon, icon);
        assert!(!restored.chime);
    }
}

#[test]
fn first_offline_send_uses_the_remembered_account_and_clears_only_its_own_draft() {
    let catalog = effort_app().catalog;
    let used = t3::ModelPreference::capture(
        &catalog,
        &serde_json::json!({"instanceId":"other","model":"fixture"}),
    );
    let mut a = test_app();
    a.online = false;
    a.settings.last_model = used.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Native(Native::Scratch));
    assert!(rx.try_recv().is_err());
    write(&mut a, "offline scratch");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let t3::Action::Start(req) = rx.try_recv().unwrap() else {
        panic!()
    };
    let mut unavailable = catalog.as_ref().clone();
    unavailable.models.retain(|m| m.provider != "other");
    assert!(
        req.model_selection(&unavailable).is_err(),
        "An offline send must not silently switch accounts"
    );
    let resolved = req.model_selection(&catalog).unwrap();
    assert_eq!(resolved["instanceId"], "other");
    assert_eq!(resolved["options"][0]["value"], "low");
    act(&mut a, Msg::T3(t3::Event::Online(catalog)));
    assert_eq!(a.selection()["instanceId"], "other");
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Started("z".into(), used))),
    );
    assert_eq!(a.panel, Panel::Thread);
    assert_eq!(a.current, "z");
    assert!(a.editor.text().is_empty());
}

#[test]
fn invalid_remembered_levels_do_not_reuse_a_different_profile_or_override_new_defaults() {
    let mut a = effort_app();
    let saved = t3::ModelPreference::capture(
        &a.catalog,
        &serde_json::json!({"instanceId":"other","model":"fixture"}),
    )
    .unwrap();
    let mut catalog = a.catalog.as_ref().clone();
    let model = catalog
        .models
        .iter_mut()
        .find(|m| m.provider == "other")
        .unwrap();
    model.effort.as_mut().unwrap().levels[0].value = serde_json::json!("new");
    let mut launch = t3::Launch::default();
    launch.restore_model(&catalog, Some(&saved));
    assert_eq!(
        launch.model_selection(&catalog).unwrap()["instanceId"],
        "other"
    );
    assert!(launch.effort.is_none());
    for unavailable in ["hidden", "removed", "different environment"] {
        let mut cfg = catalog.clone();
        match unavailable {
            "hidden" => {
                cfg.models
                    .iter_mut()
                    .find(|m| m.provider == "other")
                    .unwrap()
                    .hidden = true
            }
            "removed" => cfg.models.retain(|m| m.provider != "other"),
            _ => cfg.environment.id = "another".into(),
        }
        let mut fresh = t3::Launch::default();
        fresh.restore_model(&cfg, Some(&saved));
        assert!(fresh.selection.is_none() && fresh.effort.is_none());
        assert_eq!(fresh.model_selection(&cfg).unwrap(), cfg.default);
    }
    a.settings.last_model = Some(saved);
    act(&mut a, Msg::Native(Native::Scratch));
    let mut changed = catalog;
    changed.environment.id = "new environment".into();
    assert!(a.launch.check_environment(&changed).is_err());
}

fn paired_app() -> (App, std::sync::mpsc::Receiver<t3::Action>) {
    let mut app = project_app();
    let (tx, rx) = std::sync::mpsc::channel();
    app.t3 = Some(tx);
    let catalog = Arc::make_mut(&mut app.catalog);
    for id in ["away", "other"] {
        catalog.peers.insert(id.into());
        catalog.linked.push(t3::Environment {
            id: id.into(),
            label: id.into(),
            ..Default::default()
        });
    }
    (app, rx)
}

fn receive_remote(app: &mut App, id: &str) {
    let catalog = t3::Catalog::parse(&serde_json::json!({
        "environment":{"environmentId":id,"label":id},
        "providers":[{"instanceId":"remote","displayName":"Remote profile","models":[{
            "slug":"cloud","capabilities":{"optionDescriptors":[{"id":"reasoningEffort","type":"select","options":[
                {"id":"high","label":"High"}
            ]}]}
        }]}]
    }));
    let mut live = t3::RemoteWorkspace {
        host: "here".into(),
        catalog,
        projects: vec![t3::Project {
            id: "p".into(),
            title: "Remote Atlas".into(),
            root: "/remote".into(),
            ..Default::default()
        }],
    };
    live.catalog.default = serde_json::Value::Null;
    act(
        app,
        Msg::T3(t3::Event::RemoteProjects(
            "here".into(),
            id.into(),
            Ok(Arc::new(live)),
        )),
    );
}

#[test]
fn remote_project_from_picker_moves_prompt_without_inheriting_local_profile_or_auto() {
    let (mut app, rx) = paired_app();
    act(&mut app, Msg::NewIn("p".into()));
    write(&mut app, "Take this draft to the other PC");
    act(&mut app, Msg::Picker(Some(Picker::Environment)));
    act(&mut app, Msg::BrowseMachine("away".into()));
    assert_eq!(rx.try_recv().unwrap(), t3::Action::RefreshEnvironments);
    assert_eq!(
        rx.try_recv().unwrap(),
        t3::Action::LoadRemote("here".into(), "away".into())
    );
    act(&mut app, Msg::NewOn("away".into(), Some("p".into())));
    assert!(app.launch.remote.is_none());
    receive_remote(&mut app, "away");
    act(&mut app, Msg::NewOn("away".into(), Some("p".into())));
    assert_eq!(app.editor.text(), "Take this draft to the other PC");
    assert_eq!(app.launch.environment, "away");
    assert_eq!(app.launch.project.as_deref(), Some("p"));
    assert_eq!(app.launch.mode, t3::PermissionMode::ApprovalRequired);
    assert!(!app.launch.worktree);
    assert!(app.selection().is_null());
    act(&mut app, Msg::Picker(Some(Picker::Model)));
    act(&mut app, Msg::Mode(t3::PermissionMode::FullAccess));
    assert_eq!(app.launch.mode, t3::PermissionMode::ApprovalRequired);
    assert_eq!(app.visible_models()[0].0.name, "Remote profile");
    act(
        &mut app,
        Msg::Model(Some(("remote".into(), "cloud".into()))),
    );
    let level = app.effort_state().unwrap();
    let pick = level.control.choice(level.model, &level.control.levels[0]);
    act(&mut app, Msg::Effort(pick.clone()));
    act(&mut app, Msg::Picker(None));
    act(&mut app, Msg::Send(t3::Delivery::Send));
    let t3::Action::Start(req) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(req.environment, "away");
    assert_eq!(req.remote.as_ref().unwrap().host, "here");
    assert_eq!(req.effort.as_ref(), Some(&pick));
    assert_eq!(req.text, "Take this draft to the other PC");
    act(&mut app, Msg::T3(t3::Event::Failed("Unconfirmed".into())));
    act(&mut app, Msg::Send(t3::Delivery::Send));
    assert_eq!(rx.try_recv().unwrap(), t3::Action::Start(req));
    let created = Arc::new(t3::RemoteStarted {
        host: "here".into(),
        environment: "away".into(),
        thread: "xyz".into(),
        title: "New work".into(),
        project: Some("p".into()),
        preference: t3::ModelPreference::capture(app.model_catalog(), app.selection()),
    });
    act(
        &mut app,
        Msg::T3(t3::Event::Complete(t3::Outcome::RemoteStarted(
            created.clone(),
        ))),
    );
    assert!(
        rx.try_recv().is_err(),
        "success must not open a local thread"
    );
    assert_eq!(app.remote.as_deref(), Some("away"));
    assert_eq!(app.editor.text(), "");
    assert_eq!(app.panel, Panel::Threads);
    act(&mut app, Msg::OpenStarted("away".into()));
    assert_eq!(rx.try_recv().unwrap(), t3::Action::DesktopStarted(created));
    act(&mut app, Msg::NewOn("away".into(), None));
    assert_eq!(app.selection()["model"], "cloud");
    assert!(app.launch.project.is_none());
    act(&mut app, Msg::Picker(Some(Picker::Environment)));
    act(&mut app, Msg::Project(None));
    assert_eq!(app.launch.environment, "here");
    assert!(app.launch.remote.is_none());
    assert_eq!(app.launch.mode, t3::PermissionMode::Auto);
    assert!(app.selection().is_null());
}

#[test]
fn remote_drafts_are_independent_and_stale_or_unlinked_targets_never_send() {
    let (mut app, rx) = paired_app();
    act(&mut app, Msg::NewIn("p".into()));
    write(&mut app, "Keep local");
    act(&mut app, Msg::Panel(Panel::Threads));
    act(&mut app, Msg::Browse(Some(Directory::Environments)));
    act(&mut app, Msg::BrowseMachine("away".into()));
    act(&mut app, Msg::BrowseMachine("other".into()));
    receive_remote(&mut app, "away");
    act(&mut app, Msg::NewOn("away".into(), None));
    assert_eq!(app.remote.as_deref(), Some("other"));
    receive_remote(&mut app, "other");
    act(&mut app, Msg::NewOn("other".into(), Some("p".into())));
    assert_eq!(app.launch.environment, "other");
    assert_eq!(app.editor.text(), "");
    write(&mut app, "Keep remote");
    act(&mut app, Msg::NewIn("p".into()));
    assert_eq!(app.editor.text(), "Keep local");
    act(&mut app, Msg::Picker(Some(Picker::Environment)));
    act(&mut app, Msg::BrowseMachine("other".into()));
    receive_remote(&mut app, "other");
    act(&mut app, Msg::NewOn("other".into(), Some("p".into())));
    assert_eq!(app.editor.text(), "Keep remote");
    let _ = rx.try_iter().count();
    let mut unlinked = (*app.catalog).clone();
    unlinked.peers.clear();
    act(&mut app, Msg::T3(t3::Event::Online(Arc::new(unlinked))));
    act(&mut app, Msg::Send(t3::Delivery::Send));
    assert!(!app.waiting && !app.error.is_empty());
    assert!(rx.try_recv().is_err());
    assert_eq!(app.editor.text(), "Keep remote");
    assert_eq!(app.launch.environment, "other");
}

#[test]
fn approved_link_while_browsing_loads_projects_without_a_second_refresh() {
    let (mut app, rx) = paired_app();
    let paired = app.catalog.clone();
    Arc::make_mut(&mut app.catalog).peers.clear();
    act(&mut app, Msg::Browse(Some(Directory::Environments)));
    act(&mut app, Msg::BrowseMachine("away".into()));
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [t3::Action::RefreshEnvironments]
    );
    act(&mut app, Msg::Refresh);
    assert_eq!(rx.try_recv().unwrap(), t3::Action::RefreshEnvironments);
    act(&mut app, Msg::T3(t3::Event::Online(paired)));
    assert_eq!(
        rx.try_recv().unwrap(),
        t3::Action::LoadRemote("here".into(), "away".into())
    );
    assert!(app.remote_ready("away").is_none());
    receive_remote(&mut app, "away");
    assert!(app.remote_ready("away").is_some());
    assert_eq!(app.panel, Panel::Threads);
}
#[test]
fn compact_bar_changes_monitor_while_an_open_panel_stays() {
    let mut a = test_app();
    let at = |x, fullscreen| window::Display {
        x,
        width: 1920,
        height: 1080,
        dpi: 96,
        fullscreen,
        ..Default::default()
    };
    act(&mut a, Msg::Display(at(0, false)));
    act(&mut a, Msg::Display(at(1920, false)));
    assert_eq!(a.surface.display, Some(at(1920, false)));
    a.panel = Panel::Mixer;
    act(&mut a, Msg::Display(at(0, false)));
    assert_eq!(a.surface.display, Some(at(1920, false)));
    act(&mut a, Msg::Display(at(1920, true)));
    assert_eq!(a.surface.display, Some(at(1920, true)));
}
#[test]
fn unplugged_pin_is_kept_and_unpinning_clears_it() {
    let mut a = test_app();
    a.settings.monitor = Some(crate::settings::Pin {
        id: "unplugged".into(),
        name: "Desk".into(),
    });
    act(&mut a, Msg::Native(Native::Reposition));
    assert!(a.pinned().is_none());
    assert!(a.settings.monitor.is_some());
    act(&mut a, Msg::Monitor(None));
    assert!(a.settings.monitor.is_none());
    if !a.monitors.is_empty() {
        act(&mut a, Msg::Monitor(Some(0)));
        assert_eq!(a.pinned(), a.monitors.first());
    }
}

#[test]
fn chat_links_and_code_buttons_respond_to_clicks() {
    use perch::markdown::Link;
    let mut a = App::empty(Settings::default(), true);
    let (tx, _rx) = iced::futures::channel::mpsc::unbounded();
    crate::demo::setup(&mut a, "reply", tx);
    let web = "https://a.example/page";
    let text = format!("[link link link]({web})\n\n```sh\nls\n```");
    let mut detail = (**a.detail.as_ref().unwrap()).clone();
    detail.messages = vec![t3::Chat::new("assistant", text)];
    a.detail = Some(Arc::new(detail));
    let (width, _) = a.dimensions();
    let mut seen = [false; 3];
    for y in (156..300).step_by(8) {
        for x in [70, width - 85, width - 53] {
            for msg in click_messages(&a, x, y) {
                match msg {
                    Msg::Link(link) => {
                        assert_eq!(link, Link::Web(web.into()));
                        seen[0] = true
                    }
                    Msg::WrapCode => seen[1] = true,
                    Msg::Copy(text) if text == "ls" => seen[2] = true,
                    _ => {}
                }
            }
        }
    }
    assert_eq!(seen, [true; 3], "link, wrap, copy");
    act(&mut a, Msg::WrapCode);
    assert!(a.unwrapped);
    act(&mut a, Msg::Linked(Err("missing")));
    assert_eq!(a.error, "missing");
}

fn playing(title: &str) -> sound::Track {
    sound::Track {
        title: title.into(),
        playing: false,
        previous: true,
        next: true,
        timeline: Some(sound::Timeline {
            position: 10_000,
            duration: 200_000,
            updated: 0,
            seekable: true,
        }),
        ..Default::default()
    }
}
#[test]
fn song_opens_music_and_an_absent_song_opens_spotify() {
    let mut a = test_app();
    assert!(matches!(
        click_messages(&a, 200, 23)[..],
        [Msg::Sound(sound::Command::OpenSpotify)]
    ));
    a.set_audio(Arc::new(sound::Snapshot {
        track: Some(playing("One")),
        ..Default::default()
    }));
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    click_app(&mut a, 200, 23);
    assert_eq!(a.panel, Panel::Music);
    act(&mut a, Msg::Panel(Panel::Mixer));
    act(&mut a, Msg::Panel(Panel::Music));
    click_app(&mut a, 200, 23);
    assert_eq!(a.panel, Panel::Compact);
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [
            sound::Command::MixerVisible(true),
            sound::Command::MixerVisible(false)
        ]
    );
}
#[test]
fn seek_is_sent_once_on_release_and_never_to_the_next_song() {
    let mut a = test_app();
    let song = playing("One");
    let key = song.key();
    let snapshot = |track| {
        Arc::new(sound::Snapshot {
            track: Some(track),
            ..Default::default()
        })
    };
    a.set_audio(snapshot(song));
    a.panel = Panel::Music;
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    act(&mut a, Msg::Scrub(key, 40_000));
    act(&mut a, Msg::Scrub(key, 90_000));
    assert!(rx.try_recv().is_err());
    act(&mut a, Msg::Seek);
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [sound::Command::Seek {
            track: key,
            position: 90_000
        }]
    );
    assert_eq!(a.audio.track.as_ref().unwrap().position(0), 90_000);
    act(&mut a, Msg::Seek);
    act(&mut a, Msg::Scrub(key, 50_000));
    act(&mut a, Msg::Audio(snapshot(playing("Two"))));
    act(&mut a, Msg::Seek);
    assert!(rx.try_recv().is_err());
    assert_eq!(a.audio.track.as_ref().unwrap().position(0), 10_000);
}

fn picture(name: &str) -> Arc<t3::Attachment> {
    // Enough of a PNG for its type to be recognized.
    let start = b"\x89PNG\r\n\x1a\n".to_vec();
    Arc::new(t3::Attachment::from_bytes(name, start).unwrap())
}
fn wired() -> (App, std::sync::mpsc::Receiver<t3::Action>) {
    let mut a = test_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    act(&mut a, Msg::Native(Native::Scratch));
    (a, rx)
}
fn starts(rx: &std::sync::mpsc::Receiver<t3::Action>) -> Vec<t3::Launch> {
    rx.try_iter()
        .filter_map(|m| match m {
            t3::Action::Start(launch) => Some(launch),
            _ => None,
        })
        .collect()
}

#[test]
fn attachments_belong_to_their_draft_and_leave_with_the_accepted_message() {
    let (mut a, rx) = wired();
    let (one, two) = (picture("one.png"), picture("two.png"));
    let scratch = a.draft_key();
    a.gathering = 1;
    act(&mut a, Msg::Send(t3::Delivery::Send));
    assert!(starts(&rx).is_empty(), "Sent before its files were read");
    let both = vec![one.clone(), two.clone()];
    act(&mut a, Msg::Attached(scratch.clone(), both, None));
    let again = vec![one.clone()];
    act(&mut a, Msg::Attached(scratch.clone(), again, None));
    assert_eq!(a.files, [one.clone(), two.clone()]);
    act(&mut a, Msg::Detach(0));
    act(&mut a, Msg::Detach(9));
    assert_eq!(a.files, std::slice::from_ref(&two));

    // A thread has its own draft. Files read for Scratch still go there.
    act(&mut a, Msg::Open("a".into()));
    assert!(a.files.is_empty());
    act(&mut a, Msg::Attached(scratch, vec![one.clone()], None));
    assert!(a.files.is_empty());
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.files, [two.clone(), one.clone()]);

    // Files alone are a message. They stay until T3 has them.
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let sent = starts(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].files, [two.clone(), one.clone()]);
    act(&mut a, Msg::T3(t3::Event::Failed("T3 is busy".into())));
    assert_eq!(a.files.len(), 2);
    act(&mut a, Msg::Send(t3::Delivery::Send));
    assert_eq!(starts(&rx).len(), 1);
    let done = t3::Outcome::Started("new".into(), None);
    act(&mut a, Msg::T3(t3::Event::Complete(done)));
    act(&mut a, Msg::Native(Native::Scratch));
    assert!(a.files.is_empty());
}

#[test]
fn attachments_are_never_dropped_silently_on_another_machine() {
    let (mut a, rx) = paired_app();
    act(&mut a, Msg::Native(Native::Scratch));
    a.files = vec![picture("one.png")];
    write(&mut a, "Look at this");
    a.choose_destination(Some("away".into()), None, true);
    assert!(a.remote_draft());
    assert_eq!(a.files.len(), 1);
    act(&mut a, Msg::Send(t3::Delivery::Send));
    assert!(a.error.contains("attachments"));
    act(&mut a, Msg::Attach);
    act(&mut a, Msg::Paste);
    assert_eq!(a.gathering, 0);
    assert!(rx.try_iter().all(|m| !matches!(m, t3::Action::Start(_))));
}

#[test]
fn dictated_words_go_to_the_draft_they_were_spoken_for() {
    use voice::Stage;
    let (mut a, rx) = wired();
    let spoken = |rx: &std::sync::mpsc::Receiver<t3::Action>| {
        rx.try_iter()
            .filter_map(|m| match m {
                t3::Action::Transcribe(id, _) => Some(id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let said = |id, text: &str| Msg::T3(t3::Event::Transcript(id, Ok(text.into())));

    // Discarding sends nothing anywhere and leaves the panel open.
    act(&mut a, Msg::Dictate);
    assert!(a.recording());
    act(&mut a, Msg::Back);
    assert!(!a.recording());
    assert_eq!(a.panel, Panel::Scratch);
    assert!(spoken(&rx).is_empty());

    // Send ends the recording first, so the words aren't left out.
    write(&mut a, "");
    act(&mut a, Msg::Dictate);
    act(&mut a, Msg::Send(t3::Delivery::Send));
    let ids = spoken(&rx);
    assert_eq!(ids.len(), 1);
    act(&mut a, said(ids[0], "First thought."));
    assert_eq!(a.editor.text(), "First thought.");
    act(&mut a, said(ids[0], "First thought."));
    assert_eq!(a.editor.text(), "First thought.");

    // Leaving finishes the recording and its words wait in that draft.
    act(&mut a, Msg::Dictate);
    act(&mut a, Msg::Open("a".into()));
    let ids = spoken(&rx);
    assert_eq!(ids.len(), 1);
    assert!(a.dictation().is_none(), "Shown on another thread's draft");
    act(&mut a, said(ids[0], "Second."));
    assert!(a.editor.text().is_empty());
    act(&mut a, Msg::Native(Native::Scratch));
    assert_eq!(a.editor.text().matches("Second.").count(), 1);

    // A failure keeps the audio. An answer to the first attempt is ignored.
    act(&mut a, Msg::Dictate);
    act(&mut a, Msg::FinishDictation);
    let first = spoken(&rx)[0];
    let failed = t3::Event::Transcript(first, Err("T3 is busy".into()));
    act(&mut a, Msg::T3(failed));
    assert!(matches!(a.dictation(), Some(Stage::Failed(_))));
    assert_eq!(a.error, "T3 is busy");
    act(&mut a, Msg::Send(t3::Delivery::Send));
    act(&mut a, Msg::RetryDictation);
    let second = spoken(&rx)[0];
    assert_ne!(first, second);
    act(&mut a, said(first, "Late."));
    assert!(!a.editor.text().contains("Late."));
    act(&mut a, said(second, "Third."));
    assert!(a.editor.text().contains("Third."));
    assert!(a.dictation().is_none());
}

#[test]
fn composer_controls_sit_inside_the_box_and_respond_to_clicks() {
    let mut a = App::empty(Settings::default(), true);
    let (tx, _rx) = iced::futures::channel::mpsc::unbounded();
    crate::demo::setup(&mut a, "attached", tx);
    let hit = |a: &App, x, y| click_messages(a, x, y).pop();
    assert!(matches!(hit(&a, 38, 569), Some(Msg::Attach)));
    assert!(matches!(hit(&a, 300, 569), Some(Msg::Picker(_))));
    assert!(matches!(hit(&a, 420, 569), Some(Msg::Dictate)));
    assert!(matches!(hit(&a, 462, 569), Some(Msg::Send(_))));
    assert!(matches!(hit(&a, 140, 460), Some(Msg::Detach(0))));
    assert!(matches!(hit(&a, 293, 460), Some(Msg::Detach(1))));
    act(&mut a, Msg::Dictate);
    assert!(matches!(hit(&a, 38, 569), Some(Msg::DropDictation)));
    assert!(matches!(hit(&a, 462, 569), Some(Msg::FinishDictation)));
}

#[test]
fn the_text_box_keeps_the_keyboard_when_things_around_it_change() {
    use iced::advanced::{
        Layout, layout,
        widget::{Id, Operation, Tree, operation},
    };
    use iced::{Font, Pixels, Renderer, Size};
    let mut a = project_app();
    act(&mut a, Msg::NewIn("p".into()));
    a.online = false;
    let renderer = Renderer::new(Font::with_name("Segoe UI"), Pixels(16.));
    let mut tree = Tree::empty();
    let mut run = |a: &App, action: &mut dyn Operation| {
        let (w, h) = a.dimensions();
        let size = Size::new(w as f32, h as f32);
        let mut view = a.view();
        tree.diff(view.as_widget());
        let limits = layout::Limits::new(size, size);
        let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
        view.as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, action);
    };
    run(
        &a,
        &mut operation::black_box(&mut operation::focusable::focus::<()>(Id::new("composer"))),
    );
    type Step = (&'static str, fn(&mut App));
    let steps: [Step; 6] = [
        ("connecting", |a| a.online = true),
        ("a worktree", |a| act(a, Msg::Worktree)),
        ("full access", |a| {
            a.launch.mode = t3::PermissionMode::FullAccess
        }),
        ("an attachment", |a| a.files.push(picture("one.png"))),
        ("a recording", |a| act(a, Msg::Dictate)),
        ("disconnecting", |a| a.online = false),
    ];
    for (what, step) in steps {
        step(&mut a);
        let mut find = operation::focusable::find_focused();
        run(&a, &mut operation::black_box(&mut find));
        let operation::Outcome::Some(id) = find.finish() else {
            panic!("Lost the keyboard after {what}");
        };
        assert_eq!(id, Id::new("composer"), "{what}");
    }
}
#[test]
fn a_tucked_bar_comes_out_for_the_mouse_panels_and_alerts() {
    for (tuck, away) in [(Tuck::Sliver, (462, 6)), (Tuck::Tab, (104, 18))] {
        let mut a = test_app();
        act(&mut a, Msg::Tuck(tuck));
        assert_eq!(a.dimensions(), away);
        act(&mut a, Msg::Hover(true));
        assert_eq!(a.dimensions(), (462, 46));
        act(&mut a, Msg::Hover(false));
        assert_eq!(a.dimensions(), away);
        // The shortcut works without the mouse, and closing tucks it again.
        act(&mut a, Msg::Native(Native::Scratch));
        assert_eq!(a.dimensions(), (502, 428));
        act(&mut a, Msg::Close);
        assert_eq!(a.dimensions(), away);
        a.alert = Some(("t".into(), "Complete".into()));
        act(&mut a, Msg::Glide);
        assert_eq!(a.dimensions(), (462, 84));
        act(&mut a, Msg::Clear);
        assert_eq!(a.dimensions(), away);
        act(&mut a, Msg::Tuck(Tuck::Off));
        assert_eq!(a.dimensions(), (462, 46));
    }
}

fn voice_app() -> (App, std::sync::mpsc::Receiver<t3::Action>) {
    let mut a = project_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.t3 = Some(tx);
    (a, rx)
}
/// Holds the key, says something and lets go.
fn say(a: &mut App, text: &str) {
    act(a, Msg::Native(Native::Talk));
    assert!(a.listening(), "{text}: {}", a.talk.line);
    a.talk_release();
    let id = a.voice.next_id() - 1;
    act(
        a,
        Msg::TalkHeard(id, perch::platform::mic::Update::Done(Ok(Arc::default()))),
    );
    act(a, Msg::T3(t3::Event::Transcript(id, Ok(text.to_owned()))));
}
fn messages(rx: &std::sync::mpsc::Receiver<t3::Action>) -> Vec<(String, t3::Delivery, String)> {
    rx.try_iter()
        .filter_map(|m| match m {
            t3::Action::Message(id, how, prompt, _) => Some((id, how, prompt.text)),
            // Nothing spoken may answer a request.
            t3::Action::Reply(..) => panic!("Answered a request by voice"),
            _ => None,
        })
        .collect()
}

#[test]
fn voice_and_model_assistance_have_separate_switches() {
    let mut a = test_app();
    act(&mut a, Msg::Native(Native::Settings));
    click_app(&mut a, 420, 438);
    assert!(a.settings.talk && !a.settings.voice_assist);
    click_app(&mut a, 420, 505);
    assert!(a.settings.talk && a.settings.voice_assist);
    click_app(&mut a, 420, 505);
    assert!(a.settings.talk && !a.settings.voice_assist);
}

fn voice_checks(rx: &std::sync::mpsc::Receiver<t3::Action>) -> Vec<(u64, String)> {
    rx.try_iter()
        .filter_map(|action| match action {
            t3::Action::Interpret(id, heard) => Some((id, heard)),
            t3::Action::Message(..) | t3::Action::Start(_) | t3::Action::Reply(..) => {
                panic!("A question sent work to T3")
            }
            _ => None,
        })
        .collect()
}

#[test]
fn voice_checks_only_short_unmatched_commands_after_opt_in() {
    let (mut a, rx) = voice_app();
    act(&mut a, Msg::TalkKey);
    let question = "Anybody looking for my input?";
    say(&mut a, question);
    assert!(a.talk.line.contains(question));
    assert!(voice_checks(&rx).is_empty());

    act(&mut a, Msg::VoiceAssist);
    for heard in ["What can I do?", "Yes, can I do?"] {
        say(&mut a, heard);
        assert!(a.talk.line.contains("What needs me?"));
    }
    for heard in [
        "What needs me?",
        "Approve it",
        "Don't open that",
        "No, send it.",
        "Yes.",
    ] {
        say(&mut a, heard);
    }
    assert!(voice_checks(&rx).is_empty());

    say(&mut a, question);
    assert!(a.talking() && a.voice_blocked().is_some());
    let requests = voice_checks(&rx);
    assert_eq!(requests.len(), 1);
    let (id, heard) = &requests[0];
    assert_eq!(heard, question);
    let answer = Msg::T3(t3::Event::Interpretation(
        *id,
        Ok("Which agents need my input?".into()),
    ));
    act(&mut a, answer);
    assert!(!a.talking());
    assert!(a.talk.line.contains("Review needs a permission"));
    assert!(voice_checks(&rx).is_empty());

    // Only the meaning is remembered. The request is gone on the second ask.
    Arc::make_mut(&mut a.list).threads.remove("b");
    say(&mut a, "anybody looking for my input.");
    assert_eq!(a.talk.line, "Nothing needs you right now.");
    assert!(voice_checks(&rx).is_empty());
    act(&mut a, Msg::VoiceAssist);
    act(&mut a, Msg::VoiceAssist);
    say(&mut a, question);
    assert_eq!(voice_checks(&rx).len(), 1);
    act(&mut a, Msg::TalkDismiss);

    // Neither a voice draft nor speech meant for the editor is a question.
    say(&mut a, "Reply to the clean up thread: keep the original.");
    say(&mut a, "Would you do that now?");
    assert_eq!(a.editor.text().trim(), "keep the original.");
    say(&mut a, "Cancel.");
    assert!(voice_checks(&rx).is_empty());
    act(&mut a, Msg::Dictate);
    act(&mut a, Msg::FinishDictation);
    let id = rx
        .try_iter()
        .find_map(|action| match action {
            t3::Action::Transcribe(id, _) => Some(id),
            _ => None,
        })
        .unwrap();
    act(
        &mut a,
        Msg::T3(t3::Event::Transcript(id, Ok(question.into()))),
    );
    assert_eq!(a.editor.text().trim(), question);
    assert!(voice_checks(&rx).is_empty());
}

#[test]
fn a_model_cannot_issue_commands_or_take_over_a_later_recording() {
    let (mut a, rx) = voice_app();
    act(&mut a, Msg::TalkKey);
    act(&mut a, Msg::VoiceAssist);
    let ask = |a: &mut App| {
        say(a, "Any jobs in flight?");
        voice_checks(&rx)[0].0
    };
    let result = |id, text: &str| Msg::T3(t3::Event::Interpretation(id, Ok(text.into())));
    for text in [
        "Send it",
        "New thread: do it",
        "Unmute",
        "Open settings",
        "UNKNOWN",
    ] {
        let id = ask(&mut a);
        act(&mut a, result(id, text));
        assert!(!a.talking());
        assert!(a.talk.line.contains("Any jobs in flight?"));
        assert_eq!(a.panel, Panel::Threads);
        assert!(voice_checks(&rx).is_empty());
    }
    let id = ask(&mut a);
    act(
        &mut a,
        Msg::T3(t3::Event::Interpretation(id, Err("provider detail".into()))),
    );
    assert!(!a.talking() && a.talk.line.contains("couldn't check"));
    assert!(!a.talk.line.contains("provider detail"));

    let old = ask(&mut a);
    let new = ask(&mut a);
    act(&mut a, result(old, "Which agents failed?"));
    assert!(a.talking());
    act(&mut a, Msg::TalkDismiss);
    act(&mut a, result(new, "Which agents failed?"));
    assert!(a.talk.line.is_empty());
    let id = ask(&mut a);
    act(&mut a, Msg::VoiceAssist);
    act(&mut a, result(id, "Which agents failed?"));
    assert!(!a.talking() && a.talk.line.is_empty());
}

#[test]
fn a_spoken_reply_is_sent_only_after_send() {
    let (mut a, rx) = voice_app();
    say(&mut a, "Open the clean up thread.");
    assert_eq!((a.panel, a.current.as_str()), (Panel::Thread, "a"));
    say(&mut a, "Reply: Use the second option.");
    assert_eq!(a.editor.text().trim(), "Use the second option.");
    assert!(a.talk.line.contains("Clean up: Use the second option."));
    assert!(messages(&rx).is_empty());
    say(&mut a, "Send it.");
    let sent = messages(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "a");
    assert!(matches!(sent[0].1, t3::Delivery::Send));
    assert_eq!(sent[0].2.trim(), "Use the second option.");
    // The same words can't go twice.
    say(&mut a, "Send it.");
    assert!(messages(&rx).is_empty());
    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Sent("a".into(), None))),
    );
    assert_eq!(a.talk.line, "Sent.");

    act(&mut a, Msg::T3(t3::Event::Failed("T3 is busy".into())));
    say(&mut a, "Send it.");
    assert!(messages(&rx).is_empty());
}

#[test]
fn a_spoken_reply_never_sends_other_words_or_replaces_a_draft() {
    let (mut a, rx) = voice_app();
    say(&mut a, "Open the clean up thread.");
    write(&mut a, "typed by hand");
    say(&mut a, "Reply: something else.");
    assert_eq!(a.editor.text().trim(), "typed by hand");
    say(&mut a, "Send it.");
    say(&mut a, "Cancel.");
    assert_eq!(a.editor.text().trim(), "typed by hand");

    write(&mut a, "");
    say(&mut a, "Reply: first version.");
    write(&mut a, "first version, edited");
    say(&mut a, "Send it.");
    assert_eq!(a.editor.text().trim(), "first version, edited");

    // Going to another thread leaves the reply behind.
    write(&mut a, "");
    say(&mut a, "Reply: for clean up.");
    say(&mut a, "Open the email thread.");
    assert_eq!(a.current, "c");
    say(&mut a, "Send it.");
    assert!(messages(&rx).is_empty());

    say(&mut a, "Reply: not this.");
    say(&mut a, "Never mind.");
    assert!(a.draft_is_empty());
    say(&mut a, "Send it.");
    assert!(messages(&rx).is_empty());
}

#[test]
fn a_spoken_reply_to_a_busy_thread_waits_its_turn() {
    let (mut a, rx) = voice_app();
    let list = Arc::make_mut(&mut a.list);
    let thread = Arc::make_mut(list.threads.get_mut("a").unwrap());
    thread.status = "running".into();
    say(&mut a, "Open the clean up thread.");
    say(&mut a, "Reply: then run the tests.");
    say(&mut a, "Send it.");
    assert!(messages(&rx).is_empty());
    assert!(a.talk.line.contains("starting"));
    let list = Arc::make_mut(&mut a.list);
    let thread = Arc::make_mut(list.threads.get_mut("a").unwrap());
    thread.active_run = "run".into();
    say(&mut a, "Send it.");
    let sent = messages(&rx);
    assert!(matches!(&sent[..], [(_, t3::Delivery::Queue(run), _)] if run == "run"));
}

#[test]
fn permissions_are_never_answered_by_voice() {
    let (mut a, rx) = voice_app();
    say(&mut a, "What needs me?");
    assert!(a.talk.line.contains("Review needs a permission"));
    say(&mut a, "Open it.");
    assert_eq!(a.current, "b");
    act(&mut a, Msg::T3(t3::Event::Content(sample("b", "Run it?"))));
    for words in [
        "Approve it.",
        "Yes, allow that.",
        "Yes.",
        "Send it.",
        "Deny.",
    ] {
        say(&mut a, words);
        assert!(a.review.confirm.is_none(), "{words}");
        assert!(a.request().is_some_and(|r| r.active), "{words}");
    }
    assert!(messages(&rx).is_empty());
}

#[test]
fn agreeing_never_sends_and_an_old_draft_is_read_again_first() {
    let (mut a, rx) = voice_app();
    say(&mut a, "Open the clean up thread.");
    say(&mut a, "Reply: ship it.");
    for words in ["Yes.", "Sure, go ahead.", "Okay.", "Do it."] {
        say(&mut a, words);
        assert!(messages(&rx).is_empty(), "{words}");
        assert_eq!(a.talk.line, "To send it, say send it.");
    }
    let old = std::time::Instant::now().checked_sub(Duration::from_secs(600));
    a.talk.draft.as_mut().unwrap().at = old.unwrap();
    say(&mut a, "Send it.");
    assert!(messages(&rx).is_empty());
    assert!(
        a.talk
            .line
            .starts_with("That was a while ago. Reply to Clean up: ship it.")
    );
    say(&mut a, "Send it.");
    assert_eq!(messages(&rx).len(), 1);
}

#[test]
fn a_reply_goes_to_the_thread_it_names_or_the_one_last_opened() {
    let (mut a, rx) = voice_app();
    say(&mut a, "Open the clean up thread.");
    say(&mut a, "Reply to the email thread: shorter, please.");
    assert_eq!(a.current, "c");
    assert!(
        a.talk
            .line
            .starts_with("Reply to Draft an email: shorter, please.")
    );
    say(&mut a, "Cancel.");

    // An unknown name leaves nothing behind to send.
    say(&mut a, "Reply to the billing thread: pay it.");
    assert!(a.talk.line.contains("couldn't find"));
    assert!(a.draft_is_empty());
    say(&mut a, "Send it.");
    assert!(messages(&rx).is_empty());

    // "It" follows a click, not only what was said before it.
    say(&mut a, "Open the email thread.");
    act(&mut a, Msg::Open("a".into()));
    act(&mut a, Msg::Close);
    say(&mut a, "Tell it to stop.");
    assert_eq!(a.current, "a");
    say(&mut a, "Send it.");
    assert_eq!(messages(&rx)[0].0, "a");
}

#[test]
fn a_new_thread_starts_only_after_send_and_exactly_as_read_back() {
    let (mut a, rx) = voice_app();
    let list = Arc::make_mut(&mut a.list);
    list.projects[1].title = "Billing".into();
    say(&mut a, "Start a new thread in Atlas. Fix the tests.");
    assert_eq!(a.panel, Panel::Scratch);
    assert!(a.talk.line.starts_with("New thread in Atlas"));
    assert!(
        a.talk
            .line
            .ends_with("on Auto: Fix the tests. Say send or cancel.")
    );
    assert!(starts(&rx).is_empty());
    say(&mut a, "Yes.");
    assert!(starts(&rx).is_empty());

    // Any change to where or how it runs needs a new read-back.
    act(&mut a, Msg::Picker(Some(Picker::Model)));
    act(&mut a, Msg::Mode(t3::PermissionMode::FullAccess));
    assert_eq!(a.launch.mode, t3::PermissionMode::FullAccess);
    say(&mut a, "Send it.");
    assert!(starts(&rx).is_empty());
    assert!(a.talk.line.starts_with("That draft changed"));
    assert_eq!(a.editor.text().trim(), "Fix the tests.");

    // The words left behind are kept, and Full access never carries over.
    say(&mut a, "New thread in Atlas: something else.");
    assert!(a.talk.line.starts_with("There's already a draft in Atlas."));
    write(&mut a, "");
    say(&mut a, "New thread in Atlas: something else.");
    assert_eq!(a.launch.mode, t3::PermissionMode::Auto);
    act(&mut a, Msg::Worktree);
    say(&mut a, "Send it.");
    assert!(starts(&rx).is_empty());
    write(&mut a, "");
    act(&mut a, Msg::Worktree);
    say(&mut a, "New thread in Atlas: something else.");
    say(&mut a, "Send it.");
    let sent = starts(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].project.as_deref(), Some("p"));
    assert_eq!(sent[0].text.trim(), "something else.");
    assert_eq!(sent[0].mode, t3::PermissionMode::Auto);
    assert!(sent[0].worktree);

    act(
        &mut a,
        Msg::T3(t3::Event::Complete(t3::Outcome::Started("a".into(), None))),
    );
    assert_eq!((a.panel, a.current.as_str()), (Panel::Thread, "a"));
    assert_eq!(a.talk.line, "Started.");
    say(&mut a, "Send it.");
    assert!(starts(&rx).is_empty());
}

#[test]
fn a_new_thread_needs_a_known_place() {
    let (mut a, rx) = voice_app();
    say(&mut a, "New thread in Atlas: fix it.");
    assert!(a.talk.line.contains("More than one project"));
    say(&mut a, "New thread in Payroll: fix it.");
    assert!(a.talk.line.contains("payroll"));
    assert_eq!(a.panel, Panel::Threads);
    say(&mut a, "New thread: compare two tools.");
    assert!(a.talk.line.starts_with("New thread in Scratch"));
    assert_eq!(a.launch.project, None);
    say(&mut a, "Cancel.");
    assert!(a.draft_is_empty());
    say(&mut a, "Send it.");
    assert!(starts(&rx).is_empty());
}

fn asked(questions: &[(&str, &str, bool, &[&str])]) -> Msg {
    let questions = questions.iter().map(|&(id, title, multi, labels)| {
        let options = labels.iter().map(|label| t3::Choice {
            label: (*label).into(),
            value: format!("{id}:{label}"),
            ..Default::default()
        });
        t3::Question {
            id: id.into(),
            title: title.into(),
            options: options.collect(),
            multi,
            minimum: 1,
            required: true,
            ..Default::default()
        }
    });
    let request = t3::Request {
        id: "q".into(),
        thread: "b".into(),
        kind: "user_input".into(),
        active: true,
        questions: questions.collect(),
        ..Default::default()
    };
    Msg::T3(t3::Event::Content(Arc::new(t3::Detail {
        id: "b".into(),
        requests: vec![request],
        ..Default::default()
    })))
}

#[test]
fn an_answer_can_be_chosen_by_voice_but_only_a_click_sends_it() {
    let (mut a, rx) = voice_app();
    say(&mut a, "Option two.");
    assert!(a.talk.line.starts_with("There's no question open."));
    say(&mut a, "What's it asking?");
    assert_eq!(a.current, "b");
    act(
        &mut a,
        asked(&[
            ("db", "Which database?", false, &["Postgres", "SQLite"]),
            ("os", "Which systems?", true, &["Windows", "Linux"]),
        ]),
    );
    assert_eq!(a.tab, Tab::Review);
    assert!(
        a.talk
            .line
            .contains("Which database? Option 1, Postgres. Option 2, SQLite.")
    );
    let picked = |a: &App, id: &str| a.review.picks.get(id).cloned().unwrap_or_default();

    say(&mut a, "Redis, option nine.");
    say(&mut a, "Choose Redis.");
    assert!(picked(&a, "db").is_empty());
    say(&mut a, "Option two.");
    assert_eq!(picked(&a, "db"), ["db:SQLite"]);
    assert!(a.talk.line.contains("Next question. Which systems?"));
    say(&mut a, "Pick Windows.");
    assert_eq!(picked(&a, "os"), ["os:Windows"]);
    assert!(a.talk.line.ends_with("Click Send answers to send it."));
    // Nothing said from here on submits or clears it. `messages` fails if it does.
    for words in ["Send it.", "Yes.", "Submit.", "Option one.", "Go ahead."] {
        say(&mut a, words);
        assert_eq!(picked(&a, "db"), ["db:SQLite"], "{words}");
        assert_eq!(picked(&a, "os"), ["os:Windows"], "{words}");
    }
    assert!(messages(&rx).is_empty());
    let epoch = a.review.epoch;
    act(&mut a, Msg::Answer(epoch));
    assert!(rx.try_iter().any(|m| matches!(m, t3::Action::Reply(..))));
}

#[test]
fn choosing_one_of_several_twice_keeps_it() {
    let (mut a, rx) = voice_app();
    say(&mut a, "What's it asking?");
    act(
        &mut a,
        asked(&[("os", "Which systems?", true, &["Windows", "Linux"])]),
    );
    for words in ["Option one.", "Option one.", "Choose Linux."] {
        say(&mut a, words);
    }
    assert_eq!(a.review.picks["os"], ["os:Windows", "os:Linux"]);
    assert!(messages(&rx).is_empty());
}

#[test]
fn a_permission_is_read_out_and_left_for_a_click() {
    let (mut a, rx) = voice_app();
    say(&mut a, "What's the review thread asking?");
    act(
        &mut a,
        Msg::T3(t3::Event::Content(sample("b", "cargo test"))),
    );
    assert!(a.talk.line.contains("cargo test"));
    assert!(a.talk.line.ends_with("That needs a click."));
    for words in ["Option one.", "Yes.", "Choose allow."] {
        say(&mut a, words);
        assert!(
            a.talk.line.starts_with("Permissions need a click"),
            "{words}"
        );
        assert!(a.review.confirm.is_none(), "{words}");
    }
    say(&mut a, "What's the clean up thread asking?");
    assert_eq!(a.talk.line, "Clean up isn't asking anything.");
    assert!(messages(&rx).is_empty());
}

#[test]
fn sound_is_changed_by_voice_and_a_mute_is_confirmed() {
    let (mut a, _rx) = voice_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    let output = |id: &str, name: &str, selected| sound::Output {
        id: id.into(),
        name: name.into(),
        selected,
    };
    let audio = sound::Snapshot {
        mic_id: Some("m".into()),
        mic_muted: Some(false),
        output_id: Some("s".into()),
        outputs: vec![output("s", "Speakers", true), output("h", "Headset", false)],
        master: Some(95),
        apps: vec![sound::AppVolume {
            id: "spotify".into(),
            name: "Spotify".into(),
            level: 40,
        }],
        ..Default::default()
    };
    act(&mut a, Msg::Audio(Arc::new(audio.clone())));
    let heard = |a: &mut App, words: &str| {
        say(a, words);
        rx.try_iter()
            .filter(|c| {
                use sound::Command::{Hush, Look, MixerVisible};
                !matches!(c, Look | Hush(_) | MixerVisible(_))
            })
            .collect::<Vec<_>>()
    };
    let master = |level| sound::Command::SetMaster {
        id: "s".into(),
        level,
    };
    assert_eq!(heard(&mut a, "Volume thirty."), [master(30)]);
    assert_eq!(heard(&mut a, "Turn it up."), [master(100)]);
    assert_eq!(
        heard(&mut a, "Turn the music down."),
        [sound::Command::SetApp("spotify".into(), 30)]
    );
    assert!(heard(&mut a, "What's the volume?").is_empty());
    assert_eq!(a.talk.line, "Volume is at 95.");
    assert!(heard(&mut a, "Pause.").is_empty());
    assert!(a.talk.line.starts_with("Spotify isn't ready."));

    assert_eq!(
        heard(&mut a, "Switch to my headphones."),
        [sound::Command::SelectOutput("h".into())]
    );
    // Without word from Windows, it doesn't claim to have worked.
    act(&mut a, Msg::TalkUnsure(1));
    assert!(a.talk.line.starts_with("I couldn't confirm that."));

    let mute = sound::Command::SetMic {
        id: "m".into(),
        expected_muted: false,
        muted: true,
    };
    assert!(heard(&mut a, "Unmute my mic.").is_empty());
    assert_eq!(heard(&mut a, "Mute my mic."), [mute]);
    assert_eq!(a.talk.line, "Muting…");
    act(&mut a, Msg::Audio(Arc::new(audio.clone())));
    assert_eq!(a.talk.line, "Muting…");
    let muted = sound::Snapshot {
        mic_muted: Some(true),
        ..audio
    };
    act(&mut a, Msg::Audio(Arc::new(muted)));
    assert!(a.talk.line.starts_with("Muted."));
    act(&mut a, Msg::TalkUnsure(2));
    assert!(a.talk.line.starts_with("Muted."));
}

#[test]
fn spotify_waits_from_the_first_word_to_the_end_of_the_answer() {
    let (mut a, _rx) = voice_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    let hushes = || {
        rx.try_iter()
            .filter_map(|c| match c {
                sound::Command::Hush(on) => Some(on),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    act(&mut a, Msg::Native(Native::Talk));
    assert_eq!(hushes(), [true]);
    a.talk_release();
    let id = a.voice.next_id() - 1;
    let audio = perch::platform::mic::Update::Done(Ok(Arc::default()));
    act(&mut a, Msg::TalkHeard(id, audio));
    assert!(hushes().is_empty(), "It is still working on it");
    // The demo has no voice, so stand in for one.
    a.talk.reading = Some(7);
    let words = Ok("What needs me?".to_owned());
    act(&mut a, Msg::T3(t3::Event::Transcript(id, words)));
    assert!(hushes().is_empty());
    act(&mut a, Msg::TalkRead(6));
    assert!(hushes().is_empty(), "An older answer ended");
    // Talking over the answer doesn't let the music back in.
    act(&mut a, Msg::Native(Native::Talk));
    act(&mut a, Msg::TalkRead(7));
    assert!(hushes().is_empty());
    act(&mut a, Msg::TalkDismiss);
    assert_eq!(hushes(), [false]);

    // It waits for an answer that is on its way, but not forever.
    say(&mut a, "Read the clean up thread.");
    assert_eq!(hushes(), [true]);
    let shown = a.talk.line.clone();
    assert!(!shown.is_empty());
    for turn in 0..50 {
        act(&mut a, Msg::TalkFade(turn))
    }
    assert_eq!(hushes(), [false]);

    act(&mut a, Msg::HushMusic);
    say(&mut a, "What needs me?");
    assert!(hushes().is_empty());
}

#[test]
fn music_paused_for_the_voice_can_stay_paused() {
    let (mut a, _rx) = voice_app();
    let (tx, rx) = std::sync::mpsc::channel();
    a.sound = Some(tx);
    let track = sound::Track {
        title: "Song".into(),
        artist: "Band".into(),
        ..Default::default()
    };
    a.set_audio(Arc::new(sound::Snapshot {
        track: Some(track),
        hushed: true,
        ..Default::default()
    }));
    let music = |a: &mut App, words: &str| {
        say(a, words);
        rx.try_iter()
            .filter(|c| matches!(c, sound::Command::PlayPause | sound::Command::StayPaused))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        music(&mut a, "Pause the music."),
        [sound::Command::StayPaused]
    );
    assert!(music(&mut a, "Play music.").is_empty());
    assert_eq!(a.talk.line, "Playing.");
    assert!(music(&mut a, "What's playing?").is_empty());
    assert_eq!(a.talk.line, "This is Song by Band.");
}

#[test]
fn panels_open_by_voice() {
    let (mut a, _rx) = voice_app();
    for (words, panel) in [
        ("Open settings.", Panel::Settings),
        ("Show the mixer.", Panel::Mixer),
        ("Open the music player.", Panel::Music),
        ("Open Scratch.", Panel::Scratch),
        ("Go back.", Panel::Threads),
        ("Close.", Panel::Compact),
    ] {
        say(&mut a, words);
        assert_eq!(a.panel, panel, "{words}");
    }
}

#[test]
fn a_reply_is_read_once_its_thread_arrives() {
    let (mut a, _rx) = voice_app();
    say(&mut a, "Read the clean up thread.");
    let detail = |id: &str, text: &str| {
        let messages = vec![t3::Chat::new("assistant", text.into())];
        let detail = t3::Detail {
            id: id.into(),
            messages,
            ..Default::default()
        };
        Msg::T3(t3::Event::Content(Arc::new(detail)))
    };
    act(&mut a, detail("c", "Wrong thread."));
    assert!(!a.talk.line.contains("Wrong"));
    act(&mut a, detail("a", "All **done**.\n\n```\nlet a = 1;\n```"));
    assert_eq!(a.talk.line, "All done. There's a code block of one line.");
    // Later updates aren't read out by themselves.
    act(&mut a, detail("a", "Something newer."));
    assert!(a.talk.line.starts_with("All done."));

    let long = "This sentence is here to be read. ".repeat(60);
    act(&mut a, detail("a", &long));
    say(&mut a, "Read it.");
    assert!(a.talk.line.ends_with("Say keep going to hear it."));
    say(&mut a, "Keep going.");
    say(&mut a, "Keep going.");
    say(&mut a, "Keep going.");
    assert_eq!(a.talk.line, "That was all of it.");

    // Reading less changes only how much comes at once.
    act(&mut a, Msg::Aloud(Aloud::Start));
    say(&mut a, "Read it.");
    assert!(a.talk.line.len() < 330 && a.talk.line.ends_with("Say keep going to hear it."));
    say(&mut a, "Keep going.");
    assert!(a.talk.line.starts_with("This sentence"));
}

#[test]
fn voice_and_dictation_keep_out_of_each_others_way() {
    let (mut a, _rx) = voice_app();
    act(&mut a, Msg::Native(Native::Scratch));
    act(&mut a, Msg::Dictate);
    act(&mut a, Msg::Native(Native::Talk));
    assert!(a.recording() && !a.listening());
    act(&mut a, Msg::DropDictation);

    act(&mut a, Msg::Native(Native::Talk));
    assert!(a.listening() && a.voice_blocked().is_some());
    act(&mut a, Msg::Dictate);
    assert!(!a.recording());
    // Dismissing drops the words, even if they arrive later.
    a.talk_release();
    let id = a.voice.next_id() - 1;
    act(&mut a, Msg::TalkDismiss);
    let late = t3::Event::Transcript(id, Ok("Open the email thread.".into()));
    act(&mut a, Msg::T3(late));
    assert_eq!(a.panel, Panel::Scratch);
    assert!(a.editor.text().trim().is_empty());

    // Losing T3 while speaking says so, and later notices don't clear it.
    act(&mut a, Msg::Native(Native::Talk));
    for _ in 0..2 {
        act(&mut a, Msg::T3(t3::Event::Offline("offline".into())));
        assert!(!a.listening());
        assert!(a.talk.line.starts_with("T3 disconnected."));
    }
}

#[test]
fn a_natural_voice_is_used_only_once_it_is_here() {
    use perch::platform::speech::download::Update;
    let mut a = test_app();
    let files = |u| Msg::VoiceFiles(u);
    act(&mut a, Msg::Speaker("Zira".into()));
    assert_eq!(a.settings.speaker, "Zira");

    act(&mut a, Msg::Speaker("af_heart".into()));
    act(&mut a, files(Update::Percent(40)));
    assert_eq!(a.talk.download.as_ref().map(|d| d.percent), Some(40));
    assert_eq!(a.settings.speaker, "Zira");
    act(&mut a, files(Update::Done(Err("No room".into()))));
    assert!(a.talk.download.is_none());
    assert_eq!(a.talk.download_error, "No room");
    assert_eq!(a.settings.speaker, "Zira");

    // Cancelling, or going back to a Windows voice, drops a late finish.
    act(&mut a, Msg::Speaker("af_heart".into()));
    assert!(a.talk.download_error.is_empty());
    act(&mut a, Msg::CancelVoices);
    act(&mut a, files(Update::Done(Ok(()))));
    act(&mut a, Msg::Speaker("af_heart".into()));
    act(&mut a, Msg::Speaker("".into()));
    act(&mut a, files(Update::Done(Ok(()))));
    assert_eq!(a.settings.speaker, "");

    // Changing your mind mid-download doesn't start another.
    act(&mut a, Msg::Speaker("af_heart".into()));
    act(&mut a, files(Update::Percent(70)));
    act(&mut a, Msg::Speaker("bm_george".into()));
    assert_eq!(a.talk.download.as_ref().map(|d| d.percent), Some(70));
    act(&mut a, files(Update::Done(Ok(()))));
    assert_eq!(a.settings.speaker, "bm_george");
    assert_eq!(a.speaker_name(), "George");
    act(&mut a, Msg::Speaker("af_heart".into()));
    assert!(a.talk.download.is_none());
    assert_eq!(a.speaker_name(), "Heart");
}
