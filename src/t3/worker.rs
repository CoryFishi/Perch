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
    Offline(String),
    Progress(String),
    List(Arc<Sidebar>, Vec<String>),
    Content(Arc<Detail>),
    ContentError(String, String),
    Complete(Outcome),
    Failed(String),
    PatchError(String, u64, String),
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
    fn new(base: &Path, tx: &Sender<Event>) -> Result<Self> {
        let mut link = transport::Link::connect(base, false)?;
        let cfg = Arc::new(Catalog::parse(&link.call("server.getConfig", json!({}))?));
        let (working, by_sent) = preferences(base);
        let sidebar = Arc::new(Sidebar::from_value(
            &link.shell()?,
            working,
            by_sent,
            current(),
        ));
        link.subscribe(&sidebar)?;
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
pub fn inventory() -> Result<(usize, usize, usize, usize)> {
    let base = transport::home();
    ensure!(transport::can_connect(&base), "T3 is offline");
    let mut link = transport::Link::connect(&base, true)?;
    let (working, by_sent) = preferences(&base);
    let list = Sidebar::from_value(&link.shell()?, working, by_sent, current());
    let config = Catalog::parse(&link.call("server.getConfig", json!({}))?);
    let pending = list
        .threads
        .values()
        .filter(|r| !r.request.is_empty())
        .count();
    Ok((
        list.projects.len(),
        list.order.len(),
        config.models.len(),
        pending,
    ))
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
        if let Some(Action::Desktop(id)) = &action {
            let open = || -> Result<String> {
                ensure!(
                    session.is_some(),
                    "Reconnect to T3 Code to open this thread."
                );
                transport::local_thread_link(&base, id)
            };
            let _ = tx.send(match open().and_then(|url| launch(Some(&url))) {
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
                Action::Open(id) => {
                    view = Some(id.clone());
                    server.detail_due = Instant::now();
                }
                _ => {
                    let response =
                        actions::perform(&mut server.link, &server.sidebar, &server.cfg, &command);
                    match response {
                        Ok(outcome) => {
                            if let Outcome::Started(id) = &outcome {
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
    fn t3_only_explicit_intent_starts_desktop() {
        assert!(launches(&Action::Open("abc".into())));
        assert!(launches(&Action::Start(Launch::default())));
        assert!(launches(&Action::Message(
            "abc".into(),
            Delivery::Send,
            "go".into()
        )));
        assert!(!launches(&Action::Hide));
        assert!(!launches(&Action::Reconnect));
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
