use crate::settings::{AgentIcon, Aloud, Pace, Settings, Tuck};
use iced::{
    Task,
    widget::{operation, text_editor},
};
use perch::{
    platform::{
        sound,
        window::{self, Native, Surface},
    },
    t3,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, mpsc::Sender},
    time::Duration,
};

mod attachments;
pub mod drafts;
use drafts::{DraftKey, SavedDraft};
mod events;
mod models;
mod remote;
mod runtime;
pub mod talk;
#[cfg(test)]
mod tests;
pub mod voice;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Working,
    Attention,
    Offline,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Compact,
    Threads,
    Scratch,
    Thread,
    Mixer,
    Music,
    Settings,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Chat,
    Review,
    Changes,
    Manage,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directory {
    Environments,
    Projects,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Environment,
    Project,
    Model,
    Output,
    Agent,
    Shortcut,
    Monitor,
    Speaker,
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum ModelScope {
    #[default]
    All,
    Favorites,
    Profile(String),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Ready(iced::window::Id, usize),
    Display(window::Display),
    Native(Native),
    Blur,
    /// The mouse settled on the bar, or left it.
    Hover(bool),
    /// One frame of the bar sliding out or away.
    Glide,
    Back,
    Close,
    Quit,
    Panel(Panel),
    Attention,
    Open(String),
    Tab(Tab),
    Search(String),
    Browse(Option<Directory>),
    BrowseMachine(String),
    OpenInDesktop(String, Option<String>),
    FindProject(String),
    Scope(Option<String>),
    NewIn(String),
    NewOn(String, Option<String>),
    OpenStarted(String),
    AllowRetry,
    Filter(String),
    More(t3::Section),
    PatchPage(usize),
    Fold(String),
    Send(t3::Delivery),
    Edit(text_editor::Action),
    Attach,
    Paste,
    Attached(DraftKey, t3::Attachments, Option<String>),
    Detach(usize),
    Dictate,
    Heard(u64, perch::platform::mic::Update),
    FinishDictation,
    DropDictation,
    RetryDictation,
    Picker(Option<Picker>),
    Project(Option<String>),
    Profile(ModelScope),
    Model(Option<(String, String)>),
    Effort(t3::EffortChoice),
    Mode(t3::PermissionMode),
    Worktree,
    BaseRef(String),
    T3(t3::Event),
    Manage(t3::Organize),
    Desktop,
    Refresh,
    Request(usize),
    Choose(u64, String),
    Select(u64, String, String),
    Custom(u64, String, String),
    Confirm(u64),
    Cancel,
    Answer(u64),
    Feedback(u64, String),
    Dismiss(u64),
    Copy(String),
    Link(perch::markdown::Link),
    Linked(Result<(), &'static str>),
    WrapCode,
    Audio(Arc<sound::Snapshot>),
    Sound(sound::Command),
    /// Song key and position in milliseconds, while the slider is held.
    Scrub(u64, u32),
    Seek,
    Tick,
    Floating(bool),
    Glass(window::Look),
    Tuck(Tuck),
    /// Index in `App::monitors`, or follow the mouse.
    Monitor(Option<usize>),
    Chime,
    QuietCalls,
    HushMusic,
    /// Reading aloud ended, by number.
    TalkRead(u64),
    TalkKey,
    VoiceAssist,
    /// Whether the talk key is still down.
    TalkCheck,
    TalkHeard(u64, perch::platform::mic::Update),
    TalkFade(u64),
    /// Time to say so if Windows never confirmed a change.
    TalkUnsure(u64),
    TalkDismiss,
    /// A voice to read with, by its id.
    Speaker(String),
    Pace(Pace),
    Aloud(Aloud),
    VoiceFiles(perch::platform::speech::download::Update),
    CancelVoices,
    AgentIcon(AgentIcon),
    Shortcut(usize),
    Clear,
    Fade(u64),
    Capture,
    Saved(bool),
}
#[derive(Default)]
pub struct Review {
    pub index: usize,
    pub epoch: u64,
    pub edit_page: usize,
    pub confirm: Option<String>,
    pub feedback: String,
    pub picks: t3::Answers,
    pub custom: HashMap<String, String>,
}
impl Review {
    fn load(&mut self, index: usize, request: Option<&t3::Request>) {
        *self = Self {
            epoch: self.epoch.wrapping_add(1),
            index,
            ..Self::default()
        };
        if let Some(r) = request {
            for q in &r.questions {
                if q.initial.is_empty() {
                    continue;
                }
                if let Some(choice) = q
                    .options
                    .iter()
                    .find(|o| o.value == q.initial || o.label == q.initial)
                {
                    self.picks.insert(q.id.clone(), vec![choice.value.clone()]);
                } else if q.custom {
                    self.custom.insert(q.id.clone(), q.initial.clone());
                }
            }
        }
    }
    fn answers(&self) -> t3::Answers {
        let mut answers = self.picks.clone();
        for (k, v) in self.custom.iter().filter(|(_, v)| !v.trim().is_empty()) {
            answers
                .entry(k.clone())
                .or_default()
                .push(v.trim().to_owned());
        }
        answers
    }
}
/// Keep image handles between frames. A new handle means a new upload.
pub struct Cover {
    source: Arc<sound::Art>,
    pub small: iced::widget::image::Handle,
    pub large: iced::widget::image::Handle,
}
#[derive(Default)]
pub struct App {
    pub surface: Surface,
    pub settings: Settings,
    pub monitors: Vec<window::Monitor>,
    pub demo: bool,
    pub panel: Panel,
    pub tab: Tab,
    pub picker: Option<Picker>,
    pub search: String,
    pub directory: Option<Directory>,
    pub remote: Option<String>,
    pub machines: remote::RemoteState,
    pub project_query: String,
    pub project_filter: Option<String>,
    pub filter: String,
    pub model_scope: ModelScope,
    pub folded: HashSet<String>,
    pub limits: HashMap<t3::Section, usize>,
    pub attention: bool,
    pub current: String,
    pub list: Arc<t3::Sidebar>,
    pub artwork: HashMap<Arc<t3::Favicon>, iced::widget::image::Handle>,
    pub catalog: Arc<t3::Catalog>,
    pub detail: Option<Arc<t3::Detail>>,
    pub online: bool,
    pub connection: String,
    pub progress: String,
    pub error: String,
    pub alert: Option<(String, String)>,
    pub audio: Arc<sound::Snapshot>,
    pub cover: Option<Cover>,
    pub scrub: Option<(u64, u32)>,
    pub review: Review,
    /// Long lines in code blocks scroll sideways.
    pub unwrapped: bool,
    pub patch: Option<String>,
    pub patch_error: String,
    pub patch_page: usize,
    pub launch: t3::Launch,
    pub editor: text_editor::Content,
    pub files: t3::Attachments,
    /// Reads of chosen or pasted files still in progress.
    pub gathering: usize,
    pub voice: voice::Voice,
    pub talk: talk::Talk,
    pub waiting: bool,
    pub audio_error: String,
    pub hidden: bool,
    hovered: bool,
    pub capture: Option<std::path::PathBuf>,
    pub window: Option<iced::window::Id>,
    pub t3: Option<Sender<t3::Action>>,
    pub sound: Option<Sender<sound::Command>>,
    generation: u64,
    /// The file picker is open in front of the panel.
    choosing: bool,
    reply: Option<String>,
    drafts: HashMap<DraftKey, SavedDraft>,
    sending: Option<drafts::PendingSend>,
    reply_efforts: HashMap<String, t3::EffortChoice>,
    explicit_model: bool,
    pending_patch: Option<(String, u64)>,
    initial_tab: bool,
    settings_from: Option<Panel>,
}
impl App {
    fn empty(settings: Settings, demo: bool) -> Self {
        Self {
            settings,
            demo,
            connection: "Connecting to T3…".into(),
            ..Default::default()
        }
    }
    fn save_settings(&mut self) {
        if !self.demo && self.settings.save().is_err() {
            self.error = "Windows could not save your preferences.".into();
        }
    }
    pub fn split(&self) -> bool {
        self.settings.floating
            && self
                .surface
                .display
                .is_some_and(|d| d.logical_width() >= 812)
            && matches!(self.panel, Panel::Threads | Panel::Thread | Panel::Scratch)
    }
    fn choosing_launch_model(&self) -> bool {
        self.panel == Panel::Scratch && self.picker == Some(Picker::Model)
    }
    pub fn wide_model_picker(&self) -> bool {
        self.choosing_launch_model()
            && self
                .surface
                .display
                .is_none_or(|d| d.logical_width() >= if self.split() { 988 } else { 690 })
    }
    pub fn dimensions(&self) -> (u32, u32) {
        if self.wide_model_picker() {
            return if self.split() { (976, 626) } else { (678, 510) };
        }
        match self.panel {
            Panel::Compact if self.noticed() => (462, 84),
            Panel::Compact => {
                let (w, h) = match self.settings.tuck {
                    Tuck::Off => (462, 46),
                    Tuck::Sliver => (462, 6),
                    Tuck::Tab => (104, 18),
                };
                let part = |open: u32, away: u32| {
                    let (open, away) = (open as f32, away as f32);
                    (open + (away - open) * self.surface.tucked).round() as u32
                };
                (part(462, w), part(46, h))
            }
            Panel::Settings => (476, 604),
            Panel::Mixer => (486, 514),
            Panel::Music => (486, 350),
            Panel::Scratch if !self.split() => (502, if self.picker.is_some() { 510 } else { 428 }),
            _ if self.split() => (800, 626),
            _ => (502, 606),
        }
    }
    pub fn pinned(&self) -> Option<&window::Monitor> {
        let pin = self.settings.monitor.as_ref()?;
        self.monitors.iter().find(|m| m.id == pin.id)
    }
    fn refresh_monitors(&mut self) {
        self.monitors = window::monitors();
        let pinned = self.pinned().cloned();
        self.surface.pin(pinned.as_ref());
    }
    /// A message is showing under the bar.
    pub fn noticed(&self) -> bool {
        self.alert.is_some() || !self.audio_error.is_empty() || !self.talk.line.is_empty()
    }
    fn place(&mut self, focus: bool) {
        let resting =
            self.settings.tuck != Tuck::Off && self.panel == Panel::Compact && !self.noticed();
        self.surface.tuck(resting && !self.hovered, !resting);
        let (w, h) = self.dimensions();
        let fullscreen = self.surface.display.is_some_and(|d| d.fullscreen);
        self.surface.place(
            w,
            h,
            self.settings.floating,
            // Nobody should be recorded without seeing it.
            self.talk.line.is_empty()
                && (self.hidden || fullscreen && self.panel == Panel::Compact),
            focus,
        );
    }
    fn reading_thread(&self) -> bool {
        self.panel == Panel::Thread || self.settings_from == Some(Panel::Thread)
    }
    fn goto(&mut self, panel: Panel) {
        let had_thread = self.reading_thread();
        if panel == Panel::Settings && self.panel != Panel::Settings {
            self.settings_from = match self.panel {
                Panel::Thread | Panel::Scratch => Some(self.panel),
                _ => None,
            };
            self.review.confirm = None;
            self.refresh_monitors();
        } else if panel != Panel::Settings {
            self.settings_from = None;
        }
        let mixes = |panel| matches!(panel, Panel::Mixer | Panel::Music);
        if mixes(self.panel) != mixes(panel) {
            self.sound_command(sound::Command::MixerVisible(mixes(panel)))
        }
        self.scrub = None;
        if had_thread && panel != Panel::Thread && self.settings_from != Some(Panel::Thread) {
            self.dispatch(t3::Action::Hide);
            self.invalidate_detail();
        }
        if panel == Panel::Scratch {
            self.switch_reply(None);
            if !matches!(self.panel, Panel::Scratch | Panel::Settings) && self.draft_is_empty() {
                self.reset_composer();
            }
        }
        self.panel = panel;
        self.directory = None;
        self.remote = None;
        self.project_query.clear();
        self.picker = None;
        self.hidden = false;
        self.alert = None;
        self.error.clear();
        self.filter.clear();
    }
    fn open(&mut self, id: String) {
        self.goto(Panel::Thread);
        self.invalidate_detail();
        self.current = id.clone();
        self.talk.about(&id);
        self.switch_reply(Some(id.clone()));
        self.tab = Tab::Chat;
        self.initial_tab = true;
        self.dispatch(t3::Action::Open(id))
    }
    fn invalidate_detail(&mut self) {
        self.detail = None;
        self.review.load(0, None);
        self.patch = None;
        self.patch_error.clear();
        self.patch_page = 0;
        self.pending_patch = None;
    }
    pub fn matches_thread(&self, thread: &t3::Thread, query: &str) -> bool {
        if self.attention && thread.request.is_empty()
            || self
                .project_filter
                .as_ref()
                .is_some_and(|id| *id != thread.project)
        {
            return false;
        }
        query.is_empty()
            || thread.title.to_lowercase().contains(query)
            || thread.group_name.to_lowercase().contains(query)
            || self
                .catalog
                .environment
                .name()
                .to_lowercase()
                .contains(query)
            || self
                .list
                .project(&thread.project)
                .is_some_and(|p| p.matches(query))
    }
    pub fn row(&self) -> Option<&t3::Thread> {
        self.list.threads.get(&self.current).map(|t| t.as_ref())
    }
    pub fn request(&self) -> Option<&t3::Request> {
        self.detail.as_ref()?.requests.get(self.review.index)
    }
    pub fn review_allowed(&self) -> bool {
        self.online
            && !self.waiting
            && self.request().is_some_and(|r| r.active)
            && self.row().is_none_or(|t| !t.user_only && !t.detached)
    }
    pub fn editable(&self) -> bool {
        self.row().is_some_and(t3::Thread::can_message)
    }
    pub fn activity(&self) -> (Activity, usize, usize) {
        if !self.online {
            return (Activity::Offline, 0, 0);
        }
        let mut busy = 0;
        let mut pending = 0;
        let now = chrono::Utc::now().timestamp_millis();
        for thread in self.list.threads.values() {
            if thread.detached
                || (thread.settled && thread.request.is_empty())
                || self.list.snoozed(thread, now)
            {
                continue;
            }
            if !thread.request.is_empty() {
                pending += 1
            }
            if thread.busy() || thread.holding {
                busy += 1
            }
        }
        let failed = self
            .alert
            .as_ref()
            .and_then(|(id, _)| self.list.threads.get(id))
            .is_some_and(|t| t.state() == "failed");
        let state = if pending > 0 || failed {
            Activity::Attention
        } else if busy > 0 {
            Activity::Working
        } else {
            Activity::Idle
        };
        (state, busy, pending)
    }
    fn dispatch(&mut self, action: t3::Action) {
        if let Some(tx) = &self.t3
            && tx.send(action).is_err()
        {
            self.online = false;
            self.waiting = false;
            self.error = "T3 connection stopped. Restart Perch to reconnect.".into()
        }
    }
    pub fn set_audio(&mut self, audio: Arc<sound::Snapshot>) {
        let art = audio.track.as_ref().and_then(|track| track.art.as_ref());
        if self.cover.as_ref().map(|cover| &cover.source) != art {
            let handle = |p: &sound::Picture| {
                iced::widget::image::Handle::from_rgba(p.side, p.side, p.rgba.clone())
            };
            self.cover = art.map(|art| Cover {
                source: art.clone(),
                small: handle(&art.small),
                large: handle(&art.large),
            });
        }
        self.audio = audio;
    }
    fn sound_command(&mut self, command: sound::Command) {
        if let Some(tx) = &self.sound
            && tx.send(command).is_err()
        {
            self.audio_error = "Audio controls unavailable. Restart Perch.".into()
        }
    }
    fn send(&mut self, how: t3::Delivery) {
        if matches!(self.dictation(), Some(voice::Stage::Failed(_))) {
            self.error = "Try the recording again or discard it before sending.".into();
            return;
        }
        if self.dictation().is_some() || self.gathering > 0 {
            // The words or files on their way belong in this message.
            self.finish_dictation();
            return;
        }
        let body = t3::Prompt {
            text: self.editor.text(),
            files: self.files.clone(),
        };
        if self.waiting
            || self.remote.is_some()
            || self.picker == Some(Picker::Environment)
            || body.is_empty()
        {
            return;
        }
        if !body.files.is_empty()
            && let Some(reason) = self.attachments_blocked()
        {
            self.error = reason.into();
            return;
        }
        let mut reply_effort = None;
        let action = match self.panel {
            Panel::Scratch => {
                if let Some(origin) = &self.launch.remote {
                    if origin.submitted() {
                        self.error =
                            "Check T3 for this thread before allowing another attempt.".into();
                        return;
                    }
                    if !self.can_send_remote() {
                        self.error =
                            "Refresh the remote machine and choose a destination again.".into();
                        return;
                    }
                } else if let Err(reason) = self.launch.check_environment(&self.catalog) {
                    self.error = reason.to_string();
                    return;
                }
                t3::Action::Start(t3::Launch {
                    text: body.text.clone(),
                    files: body.files.clone(),
                    environment: if self.launch.remote.is_some() {
                        self.launch.environment.clone()
                    } else {
                        self.catalog.environment.id.clone()
                    },
                    ..self.launch.clone()
                })
            }
            Panel::Thread if self.editable() && self.tab == Tab::Chat => {
                if !matches!(how, t3::Delivery::Steer(_)) {
                    reply_effort = self.reply_efforts.get(&self.current).cloned();
                }
                t3::Action::Message(
                    self.current.clone(),
                    how,
                    body.clone(),
                    reply_effort.clone(),
                )
            }
            _ => return,
        };
        self.waiting = true;
        self.sending = Some(drafts::PendingSend {
            key: self.draft_key(),
            body,
            remote: self.remote_draft(),
            reply_effort,
        });
        self.error.clear();
        self.progress = "Sending…".into();
        self.dispatch(action);
    }
    fn respond(&mut self, epoch: u64, response: t3::Response) {
        if self.review.epoch != epoch || !self.review_allowed() {
            return;
        }
        let Some(request) = self.request().cloned() else {
            return;
        };
        if let Err(e) = self.detail.as_ref().unwrap().reply(&request, &response) {
            self.error = e.to_string();
            return;
        }
        self.error.clear();
        self.waiting = true;
        self.progress = "Sending response…".into();
        self.dispatch(t3::Action::Reply(Box::new(request), response));
    }
    fn follow(&self, link: perch::markdown::Link) -> Task<Msg> {
        let mut root = self.detail.as_ref().map_or("", |d| d.cwd.as_str());
        if root.is_empty() {
            root = self
                .row()
                .and_then(|t| self.list.project(&t.project))
                .map_or("", |p| p.root.as_str());
        }
        let root = root.to_owned();
        let (send, reply) = iced::futures::channel::oneshot::channel();
        // Windows can take seconds to answer.
        std::thread::spawn(move || send.send(perch::platform::shell::open(&link, &root)));
        Task::perform(reply, |result| Msg::Linked(result.unwrap_or(Ok(()))))
    }
    fn request_patch(&mut self) {
        if !self.online || self.pending_patch.is_some() {
            return;
        }
        if let Some(detail) = &self.detail
            && detail.last_turn > 0
        {
            let to = detail.last_turn;
            self.patch_error.clear();
            self.pending_patch = Some((self.current.clone(), to));
            self.dispatch(t3::Action::Diff(self.current.clone(), to));
        }
    }
    fn fade(&mut self) -> Task<Msg> {
        self.generation = self.generation.wrapping_add(1);
        let value = self.generation;
        Task::perform(
            async { tokio::time::sleep(Duration::from_millis(4400)).await },
            move |_| Msg::Fade(value),
        )
    }
    /// The text box is on screen.
    pub fn composing(&self) -> bool {
        self.picker.is_none()
            && self.remote.is_none()
            && match self.panel {
                Panel::Scratch => true,
                Panel::Thread => self.tab == Tab::Chat && self.editable(),
                _ => false,
            }
    }
    // Remember where a draft was written before the first connection.
    fn claim_environment(&mut self) {
        if self.panel == Panel::Scratch
            && self.launch.environment.is_empty()
            && !self.draft_is_empty()
        {
            self.launch
                .environment
                .clone_from(&self.catalog.environment.id);
        }
    }
    fn focus_editor() -> Task<Msg> {
        operation::focus("composer")
    }
}
