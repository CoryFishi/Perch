use crate::settings::Settings;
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

mod events;
mod runtime;
#[cfg(test)]
mod tests;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Compact,
    Threads,
    Scratch,
    Thread,
    Mixer,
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
pub enum Picker {
    Project,
    Model,
    Mode,
    Output,
    Shortcut,
}
#[derive(Debug, Clone)]
pub enum Msg {
    Attached(iced::window::Id, usize),
    Display(window::Display),
    Native(Native),
    Blur,
    Back,
    Close,
    Quit,
    Panel(Panel),
    Attention,
    Open(String),
    Tab(Tab),
    Search(String),
    Filter(String),
    More(t3::Section),
    PatchPage(usize),
    Fold(String),
    Send(t3::Delivery),
    Edit(text_editor::Action),
    Picker(Option<Picker>),
    Project(Option<String>),
    Model(Option<usize>),
    Mode(&'static str),
    Plan,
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
    Audio(Arc<sound::Snapshot>),
    Sound(sound::Command),
    Floating(bool),
    Chime,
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
#[derive(Default)]
pub struct App {
    pub surface: Surface,
    pub settings: Settings,
    pub demo: bool,
    pub panel: Panel,
    pub tab: Tab,
    pub picker: Option<Picker>,
    pub search: String,
    pub filter: String,
    pub folded: HashSet<String>,
    pub limits: HashMap<t3::Section, usize>,
    pub attention: bool,
    pub current: String,
    pub list: Arc<t3::Sidebar>,
    pub catalog: Arc<t3::Catalog>,
    pub detail: Option<Arc<t3::Detail>>,
    pub online: bool,
    pub connection: String,
    pub progress: String,
    pub error: String,
    pub alert: Option<(String, String)>,
    pub audio: Arc<sound::Snapshot>,
    pub review: Review,
    pub patch: Option<String>,
    pub patch_error: String,
    pub patch_page: usize,
    pub launch: t3::Launch,
    pub editor: text_editor::Content,
    pub waiting: bool,
    pub audio_error: String,
    pub hidden: bool,
    pub capture: Option<std::path::PathBuf>,
    pub window: Option<iced::window::Id>,
    pub t3: Option<Sender<t3::Action>>,
    pub sound: Option<Sender<sound::Command>>,
    generation: u64,
    draft: String,
    drafts: HashMap<String, text_editor::Content>,
    sending: Option<(String, String)>,
    pending_patch: Option<(String, u64)>,
    initial_tab: bool,
    settings_from: Option<Panel>,
}
impl App {
    fn empty(settings: Settings, demo: bool) -> Self {
        Self {
            settings,
            demo,
            folded: HashSet::from(["Settled".into()]),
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
    pub fn dimensions(&self) -> (u32, u32) {
        match self.panel {
            Panel::Compact => (
                462,
                if self.alert.is_some() || !self.audio_error.is_empty() {
                    84
                } else {
                    46
                },
            ),
            Panel::Settings => (476, 474),
            Panel::Mixer => (486, 514),
            Panel::Scratch if !self.split() => (502, if self.picker.is_some() { 510 } else { 358 }),
            _ if self.split() => (800, 626),
            _ => (502, 606),
        }
    }
    fn place(&mut self, focus: bool) {
        let (w, h) = self.dimensions();
        let fullscreen = self.surface.display.is_some_and(|d| d.fullscreen);
        self.surface.place(
            w,
            h,
            self.settings.floating,
            self.hidden || fullscreen && self.panel == Panel::Compact,
            focus,
        );
    }
    fn switch_draft(&mut self, key: String) {
        if self.draft != key {
            let old = std::mem::replace(&mut self.draft, key.clone());
            if !self.editor.text().is_empty() {
                self.drafts.insert(old, std::mem::take(&mut self.editor));
            }
            self.editor = self.drafts.remove(&key).unwrap_or_default();
        }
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
        } else if panel != Panel::Settings {
            self.settings_from = None;
        }
        if self.panel == Panel::Mixer && panel != Panel::Mixer {
            self.sound_command(sound::Command::MixerVisible(false))
        }
        if self.panel != Panel::Mixer && panel == Panel::Mixer {
            self.sound_command(sound::Command::MixerVisible(true))
        }
        if had_thread && panel != Panel::Thread && self.settings_from != Some(Panel::Thread) {
            self.dispatch(t3::Action::Hide);
            self.invalidate_detail();
        }
        if panel == Panel::Scratch {
            self.switch_draft(String::new());
            if !matches!(self.panel, Panel::Scratch | Panel::Settings)
                && self.editor.text().trim().is_empty()
            {
                self.launch = t3::Launch::default();
            }
        }
        self.panel = panel;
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
        self.switch_draft(id.clone());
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
    pub fn counts(&self) -> (usize, usize) {
        let mut busy = 0;
        let mut pending = 0;
        let now = chrono::Utc::now().timestamp_millis();
        for thread in self.list.threads.values() {
            if thread.detached || thread.settled || self.list.snoozed(thread, now) {
                continue;
            }
            if !thread.request.is_empty() {
                pending += 1
            }
            if thread.busy() || thread.holding {
                busy += 1
            }
        }
        (busy, pending)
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
    fn sound_command(&mut self, command: sound::Command) {
        if let Some(tx) = &self.sound
            && tx.send(command).is_err()
        {
            self.audio_error = "Audio controls unavailable. Restart Perch.".into()
        }
    }
    fn send(&mut self, how: t3::Delivery) {
        let body = self.editor.text();
        if self.waiting || body.trim().is_empty() {
            return;
        }
        let action = match self.panel {
            Panel::Scratch => t3::Action::Start(t3::Launch {
                text: body.clone(),
                ..self.launch.clone()
            }),
            Panel::Thread if self.editable() && self.tab == Tab::Chat => {
                t3::Action::Message(self.current.clone(), how, body.clone())
            }
            _ => return,
        };
        self.waiting = true;
        self.sending = Some((self.draft.clone(), body));
        self.error.clear();
        self.progress = "Sending…".into();
        self.dispatch(action);
    }
    fn clear_sent(&mut self) {
        if let Some((key, body)) = self.sending.take() {
            if key == self.draft {
                if self.editor.text() == body {
                    self.editor = text_editor::Content::new()
                }
            } else if self
                .drafts
                .get(&key)
                .is_some_and(|content| content.text() == body)
            {
                self.drafts.remove(&key);
            }
        }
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
    fn focus_editor() -> Task<Msg> {
        operation::focus("composer")
    }
}
