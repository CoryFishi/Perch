use super::*;
use anyhow::{Result, ensure};
use chrono::Utc;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub enum Event {
    Online(Arc<Catalog>),
    RemoteProjects(String, String, Result<Arc<RemoteWorkspace>, String>),
    Artwork(Arc<Favicon>, Option<Arc<image::RgbaImage>>),
    Offline(String),
    Progress(String),
    List(Arc<Sidebar>, Vec<String>),
    Content(Arc<Detail>),
    ContentError(String, String),
    Complete(Outcome),
    Failed(String),
    PatchError(String, u64, String),
    /// Whether dictation can work, found while the user is already speaking.
    VoiceReady(Result<(), String>),
    Transcript(u64, Result<String, String>),
    Interpretation(u64, Result<String, String>),
}
fn launches(a: &Action) -> bool {
    matches!(a, Action::Open(_) | Action::Start(_) | Action::Message(..))
}

fn preferences(base: &Path) -> (bool, bool) {
    let path = base.join("userdata/client-settings.json");
    let v: serde_json::Value = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    (
        v["sidebarWorkingShelfEnabled"] == true,
        v["boringSidebarEnabled"] == true,
    )
}
fn current() -> i64 {
    Utc::now().timestamp_millis()
}

struct Session {
    link: transport::Link,
    sidebar: Arc<Sidebar>,
    cfg: Arc<Catalog>,
    baseline: Attention,
    dirty: bool,
    detail_due: Instant,
    last_sync: Instant,
    last_preferences: Instant,
}
impl Session {
    fn models(link: &mut transport::Link, previous: &Catalog) -> Result<Arc<Catalog>> {
        let mut config = Catalog::parse(&link.call("server.getConfig", json!({}))?);
        config.linked.clone_from(&previous.linked);
        config.peers.clone_from(&previous.peers);
        Ok(Arc::new(config))
    }

    fn catalog(link: &mut transport::Link, base: &Path) -> Result<Arc<Catalog>> {
        let config = link.call("server.getConfig", json!({}))?;
        let mut cfg = Catalog::parse(&config);
        if let Ok(file) = std::fs::File::open(base.join("userdata/saved-environments.json")) {
            cfg.saved_names(std::io::BufReader::new(file));
        }
        if config["environment"]["capabilities"]["peerLinks"] == true
            && let Ok(reply) = link.call("peerLinks.names", json!({}))
        {
            cfg.add_links(&reply);
        }
        for machine in desktop_cache::machines(base, &cfg.environment.id) {
            if let Some(peer) = cfg.linked.iter_mut().find(|other| other.id == machine.id) {
                peer.machine = machine.machine;
                peer.projects = machine.projects;
            } else {
                cfg.linked.push(machine);
            }
        }
        Ok(Arc::new(cfg))
    }
    fn refresh_projects(&mut self, base: &Path, tx: &Sender<Event>) -> Result<()> {
        let cfg = Self::catalog(&mut self.link, base)?;
        let shell = self.link.shell()?;
        ensure!(
            cfg.environment.id == self.cfg.environment.id
                && shell["eventLogId"] == self.sidebar.event_log,
            "The T3 environment changed. Reconnect in Settings."
        );
        self.cfg = cfg;
        self.sidebar = Arc::new(Sidebar::from_value(
            &shell,
            self.sidebar.working,
            self.sidebar.by_sent,
            current(),
        ));
        if let Some(artwork) = self.link.artwork.as_mut() {
            artwork.invalidate();
        }
        let _ = tx.send(Event::Online(self.cfg.clone()));
        self.publish(tx);
        Ok(())
    }
    fn new(base: &Path, tx: &Sender<Event>) -> Result<Self> {
        let mut link = transport::Link::connect(base, false)?;
        let cfg = Self::catalog(&mut link, base)?;
        let (working, by_sent) = preferences(base);
        let sidebar = Arc::new(Sidebar::from_value(
            &link.shell()?,
            working,
            by_sent,
            current(),
        ));
        link.subscribe(&sidebar)?;
        link.artwork = artwork::Artwork::start(link.port, tx.clone());
        let _ = tx.send(Event::Online(cfg.clone()));
        let now = Instant::now();
        let mut server = Self {
            link,
            sidebar,
            cfg,
            baseline: Attention::default(),
            dirty: false,
            detail_due: now,
            last_sync: now,
            last_preferences: now,
        };
        server.publish(tx);
        Ok(server)
    }
    fn publish(&mut self, tx: &Sender<Event>) {
        if self.dirty {
            Arc::make_mut(&mut self.sidebar).sort(current())
        }
        let s = &self.sidebar;
        if let Some(icons) = self.link.artwork.as_mut() {
            icons.sync(&s.projects);
        }
        let now = current();
        let states = s
            .threads
            .values()
            .filter(|t| {
                (!t.settled || !t.request.is_empty())
                    && !s.snoozed(t, now)
                    && !t.quiet
                    && (!t.child
                        || t.side_chat
                        || !t.request.is_empty() && s.child_waiting(&t.parent))
            })
            .map(|t| (t.id.clone(), t.stamp()))
            .collect::<Vec<_>>();
        let alerts = self.baseline.advance(&states);
        let _ = tx.send(Event::List(s.clone(), alerts));
        self.dirty = false;
        self.last_sync = Instant::now();
    }
    fn tick(&mut self, base: &Path, tx: &Sender<Event>, view: Option<&str>) -> Result<()> {
        self.link.poll()?;
        for event in std::mem::take(&mut self.link.events) {
            match text(&event["kind"]) {
                "snapshot" | "snapshot-required" | "thread.patched" => {
                    let mut raw = event;
                    let fetch = raw["kind"] != "snapshot";
                    let full = if fetch {
                        self.link.shell()?
                    } else {
                        raw["snapshot"].take()
                    };
                    ensure!(full["threads"].is_array(), "Unexpected T3 list response.");
                    let s = Sidebar::from_value(
                        &full,
                        self.sidebar.working,
                        self.sidebar.by_sent,
                        current(),
                    );
                    if fetch {
                        self.link.subscribe(&s)?
                    }
                    self.sidebar = Arc::new(s);
                    self.baseline = Attention::default();
                    self.dirty = true;
                }
                "synchronized" | "cursor" => {}
                _ => {
                    if let Some(id) = view
                        && event["thread"]["id"] == id
                        && self.detail_due > Instant::now() + Duration::from_millis(480)
                    {
                        self.detail_due = Instant::now() + Duration::from_millis(450);
                    }
                    self.dirty |= Arc::make_mut(&mut self.sidebar).apply(&event);
                }
            }
        }
        let now = Instant::now();
        if self.last_preferences.elapsed() >= Duration::from_secs(5) {
            self.last_preferences = now;
            let (working, sent) = preferences(base);
            if let Some(icons) = self.link.artwork.as_mut() {
                icons.sync(&self.sidebar.projects);
            }
            if (working, sent) != (self.sidebar.working, self.sidebar.by_sent) {
                let s = Arc::make_mut(&mut self.sidebar);
                s.working = working;
                s.by_sent = sent;
                self.dirty = true;
            }
            if self.sidebar.order.iter().any(|(section, id)| {
                *section == Section::Snoozed && self.sidebar.threads[id].snooze <= current()
            }) {
                self.dirty = true
            }
            ensure!(
                self.link.started.elapsed() < Duration::from_secs(3 * 3600 + 55 * 60),
                "Refreshing T3 access…"
            );
            ensure!(
                transport::local_port(base)? == self.link.port,
                "Connecting to the new T3 process…"
            );
        }
        if self.dirty && self.last_sync.elapsed() >= Duration::from_millis(225) {
            self.publish(tx)
        }
        if let Some(id) = view
            && now >= self.detail_due
        {
            let busy = self
                .sidebar
                .threads
                .get(id)
                .is_some_and(|t| t.busy() || !t.request.is_empty());
            self.detail_due = now
                + if busy {
                    Duration::from_millis(1500)
                } else {
                    Duration::from_secs(20)
                };
            match self.link.detail(id) {
                Ok(detail) => {
                    let _ = tx.send(Event::Content(Arc::new(detail)));
                }
                Err(e) => {
                    let _ = tx.send(Event::ContentError(id.to_owned(), e.to_string()));
                }
            }
        }
        Ok(())
    }
}

/// Inspect a running profile without requesting permission to change it or launching T3.
pub fn inventory() -> Result<(usize, usize, usize, usize, usize)> {
    let base = transport::home();
    ensure!(transport::can_connect(&base), "T3 is offline");
    let mut link = transport::Link::connect(&base, true)?;
    let (working, by_sent) = preferences(&base);
    let list = Sidebar::from_value(&link.shell()?, working, by_sent, current());
    let config = Session::catalog(&mut link, &base)?;
    let pending = list
        .threads
        .values()
        .filter(|r| !r.request.is_empty())
        .count();
    Ok((
        list.projects.len(),
        list.order.len(),
        config.models.iter().filter(|m| !m.hidden).count(),
        pending,
        config.linked.len() + 1,
    ))
}

/// Speech can take a minute, so it never holds up the worker.
fn speech(local: Option<transport::Local>, base: &Path, tx: &Sender<Event>, job: Action) {
    let (base, tx) = (base.to_path_buf(), tx.clone());
    std::thread::spawn(move || {
        let local = local.ok_or_else(|| anyhow::anyhow!("Open T3 to dictate."));
        let failed = |e: anyhow::Error| e.to_string();
        let _ = tx.send(match job {
            Action::Transcribe(id, pcm) => {
                let text = local.and_then(|l| voice::transcribe(&l, &base, &pcm));
                Event::Transcript(id, text.map_err(failed))
            }
            Action::Interpret(id, heard) => {
                let answer = local.and_then(|l| voice::interpret(&l, &heard));
                Event::Interpretation(id, answer.map_err(failed))
            }
            _ => Event::VoiceReady(local.and_then(|l| voice::prepare(&l)).map_err(failed)),
        });
    });
}

pub fn spawn() -> (Sender<Action>, Receiver<Event>) {
    let (tx, rx) = mpsc::channel();
    let (events, out) = mpsc::channel();
    std::thread::Builder::new()
        .name("Perch T3".into())
        .spawn(move || run(transport::home(), rx, events, transport::start_desktop))
        .expect("T3 worker");
    (tx, out)
}
pub(super) fn run(
    base: PathBuf,
    rx: Receiver<Action>,
    tx: Sender<Event>,
    mut launch: impl FnMut(Option<&str>) -> Result<()>,
) {
    let mut session: Option<Session> = None;
    let mut remotes = remote::Queue::default();
    let mut view: Option<String> = None;
    let mut retry = Instant::now();
    let mut failure = String::new();
    let mut pending = None;
    loop {
        let action = if pending.is_some() {
            pending.take()
        } else if session.is_none() && retry > Instant::now() {
            match rx.recv_timeout(retry.saturating_duration_since(Instant::now())) {
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(_) => None,
                Ok(a) => Some(a),
            }
        } else {
            match rx.try_recv() {
                Ok(a) => Some(a),
                Err(mpsc::TryRecvError::Disconnected) => return,
                Err(_) => None,
            }
        };
        // Looking at choices must not start T3, reload threads or disturb a
        // pending command. Only refresh the desktop cache for Environments.
        if matches!(
            action,
            Some(Action::RefreshModels | Action::RefreshEnvironments)
        ) {
            let Some(server) = session.as_mut() else {
                continue;
            };
            let result = if matches!(action, Some(Action::RefreshModels)) {
                Session::models(&mut server.link, &server.cfg)
            } else {
                Session::catalog(&mut server.link, &base)
            };
            if let Ok(cfg) = result
                && cfg.environment.id == server.cfg.environment.id
                && cfg != server.cfg
            {
                server.cfg = cfg;
                let _ = tx.send(Event::Online(server.cfg.clone()));
            }
            continue;
        }
        if let Some(job @ (Action::PrepareVoice | Action::Transcribe(..) | Action::Interpret(..))) =
            action
        {
            speech(session.as_ref().map(|s| s.link.local()), &base, &tx, job);
            continue;
        }
        if matches!(action, Some(Action::Hide)) {
            view = None;
            continue;
        }
        if matches!(action, Some(Action::Reconnect)) {
            session = None;
            let _ = tx.send(Event::Offline("Reconnecting to T3…".to_string()));
            retry = Instant::now();
            failure.clear();
            continue;
        }
        if let Some(Action::LoadRemote(host, id)) = action.as_ref() {
            let fallback = "Reconnect to T3 and refresh Environments.";
            let result = session
                .as_ref()
                .ok_or(fallback)
                .and_then(|server| remotes.submit(&base, &tx, &server.cfg, host, id, None));
            if let Err(e) = result {
                let _ = tx.send(Event::RemoteProjects(
                    host.clone(),
                    id.clone(),
                    Err(e.into()),
                ));
            }
            continue;
        }
        if let Some(
            destination @ (Action::Desktop(_)
            | Action::DesktopEnvironment(..)
            | Action::DesktopStarted(_)),
        ) = &action
        {
            let open = || -> Result<Option<String>> {
                let Some(server) = session.as_ref() else {
                    anyhow::bail!("Reconnect to T3 Code to open this thread.")
                };
                match destination {
                    Action::Desktop(id) => transport::local_thread_link(&base, id).map(Some),
                    Action::DesktopStarted(created) => {
                        ensure!(
                            server.cfg.environment.id == created.host
                                && server
                                    .cfg
                                    .linked
                                    .iter()
                                    .any(|e| e.id == created.environment),
                            "This machine is no longer available. Refresh Environments."
                        );
                        transport::thread_link(&created.environment, &created.thread).map(Some)
                    }
                    Action::DesktopEnvironment(env, id) => {
                        transport::desktop_destination(&server.cfg, env, id.as_deref())
                    }
                    _ => unreachable!(),
                }
            };
            let _ = tx.send(match open().and_then(|url| launch(url.as_deref())) {
                Ok(()) => Event::Complete(Outcome::Desktop),
                Err(e) => Event::Failed(e.to_string()),
            });
            continue;
        }
        if session.is_none() {
            let requested = action.as_ref().is_some_and(launches);
            if action.is_some() && !requested {
                let _ = tx.send(Event::Failed(
                    "The connection changed. Reopen the thread to continue.".into(),
                ));
                continue;
            }
            let result = (|| -> Result<Session> {
                if !transport::can_connect(&base) {
                    ensure!(requested, "T3 Code is offline.");
                    tx.send(Event::Progress("Opening T3 Code…".into())).ok();
                    launch(None)?;
                    let started = Instant::now();
                    while !transport::can_connect(&base) {
                        ensure!(
                            started.elapsed() < Duration::from_secs(25),
                            "T3 is still starting. Your draft was kept."
                        );
                        std::thread::sleep(Duration::from_millis(260));
                    }
                }
                Session::new(&base, &tx)
            })();
            match result {
                Ok(link) => {
                    session = Some(link);
                    failure.clear();
                    pending = action;
                    continue;
                }
                Err(e) => {
                    let message = e.to_string();
                    if action.is_some() {
                        let _ = tx.send(Event::Failed(message.clone()));
                    }
                    if failure != message {
                        failure = message;
                        let _ = tx.send(Event::Offline(failure.clone()));
                    }
                    let seconds = if failure == "T3 Code is offline." {
                        3
                    } else {
                        18
                    };
                    retry = Instant::now() + Duration::from_secs(seconds);
                    continue;
                }
            }
        }
        let server = session.as_mut().expect("connected");
        if let Some(command) = action {
            match &command {
                Action::Start(req) if req.remote.is_some() => {
                    let host = &req.remote.as_ref().unwrap().host;
                    if let Err(e) =
                        remotes.submit(&base, &tx, &server.cfg, host, &req.environment, Some(req))
                    {
                        let _ = tx.send(Event::Failed(e.into()));
                    }
                }
                Action::RefreshProjects => {
                    if let Err(e) = server.refresh_projects(&base, &tx) {
                        let _ = tx.send(Event::Failed(e.to_string()));
                    }
                }
                Action::Open(id) => {
                    view = Some(id.clone());
                    server.detail_due = Instant::now();
                }
                _ => {
                    let response =
                        actions::perform(&mut server.link, &server.sidebar, &server.cfg, &command);
                    match response {
                        Ok(outcome) => {
                            if let Outcome::Started(id, _) = &outcome {
                                view = Some(id.clone())
                            }
                            if !matches!(outcome, Outcome::Patch(..)) {
                                server.detail_due = Instant::now();
                            }
                            let _ = tx.send(Event::Complete(outcome));
                        }
                        Err(err) => {
                            if let Action::Diff(id, to) = &command {
                                let _ =
                                    tx.send(Event::PatchError(id.clone(), *to, err.to_string()));
                            } else {
                                server.detail_due = Instant::now();
                                let _ = tx.send(Event::Failed(err.to_string()));
                            }
                        }
                    }
                }
            }
        }
        if server.link.broken {
            let _ = tx.send(Event::Offline(
                "T3 disconnected. Check its last action before retrying.".into(),
            ));
            session = None;
            retry = Instant::now() + Duration::from_secs(3);
            continue;
        }
        if let Err(e) = server.tick(&base, &tx, view.as_deref()) {
            let _ = tx.send(Event::Offline(e.to_string()));
            session = None;
            retry = Instant::now() + Duration::from_secs(3);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "read-only comparison against the running T3 desktop"]
    fn t3_read_only_environments() -> Result<()> {
        let base = transport::home();
        let mut link = transport::Link::connect(&base, true)?;
        let catalog = Session::catalog(&mut link, &base)?;
        let mut names = std::iter::once(&catalog.environment)
            .chain(&catalog.linked)
            .map(Environment::name)
            .collect::<Vec<_>>();
        assert!(!catalog.environment.id.is_empty());
        assert!(
            catalog
                .linked
                .iter()
                .all(|e| e.id != catalog.environment.id)
        );
        println!("{} environments, including this PC", names.len());
        for e in &catalog.linked {
            let threads = e.projects.iter().map(|p| p.threads.len()).sum::<usize>();
            for thread in e.projects.iter().flat_map(|p| &p.threads) {
                let url = transport::desktop_destination(&catalog, &e.id, Some(&thread.id))?;
                assert_eq!(
                    url,
                    Some(format!(
                        "t3code://threads/{}/{}",
                        e.id,
                        thread.id.replace('%', "%25")
                    ))
                );
            }
            println!(
                "Other machine, {} cached projects, {threads} recent threads",
                e.projects.len()
            );
        }
        // Only reach a real peer when a tester explicitly supplies its ID.
        // Exercise the same picker path as Perch without submitting a launch.
        if let Ok(id) = std::env::var("PERCH_CHECK_REMOTE_ID") {
            ensure!(
                catalog.peers.contains(&id),
                "The requested machine is not linked for Perch."
            );
            let target = catalog.linked.iter().find(|m| m.id == id).ok_or_else(|| {
                anyhow::anyhow!("The linked machine is missing from Environments.")
            })?;
            let mut client = remote::Client::connect(&base)?;
            let live = client.load(&catalog.environment.id, target)?;
            ensure!(live.host == catalog.environment.id && live.catalog.environment.id == id);
            ensure!(
                live.projects
                    .iter()
                    .all(|p| !p.scratch && p.favicon.is_none())
            );
            println!(
                "Selected peer returned {} named projects, {} runnable profiles and {} model choices. Scratch is separate.",
                live.projects.len(),
                live.catalog.profiles.len(),
                live.catalog.models.len()
            );
        }
        if let Ok(expected) = std::env::var("PERCH_EXPECT_ENVIRONMENTS") {
            let mut expected = expected.split('|').collect::<Vec<_>>();
            expected.sort();
            names.sort();
            assert_eq!(names, expected);
        }
        Ok(())
    }

    #[test]
    fn t3_only_explicit_intent_starts_desktop() {
        assert!(launches(&Action::Open("abc".into())));
        assert!(launches(&Action::Start(Launch::default())));
        assert!(launches(&Action::Message(
            "abc".into(),
            Delivery::Send,
            "go".into(),
            None,
        )));
        assert!(!launches(&Action::Hide));
        assert!(!launches(&Action::Reconnect));
        assert!(!launches(&Action::RefreshProjects));
        assert!(!launches(&Action::RefreshModels));
        assert!(!launches(&Action::RefreshEnvironments));
        assert!(!launches(&Action::Interpret(
            1,
            "Any jobs in flight?".into()
        )));
        assert!(!launches(&Action::Manage(
            "abc".into(),
            Organize::Stop("run".into())
        )));
        assert!(!launches(&Action::Reply(
            Box::default(),
            Response::Decide("accept".into())
        )));
    }
}
