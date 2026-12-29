use super::*;
use t3::{Action, Event, Outcome};
impl App {
    fn on_content(&mut self, detail: Arc<t3::Detail>) -> Task<Msg> {
        if !self.reading_thread() || detail.id != self.current || !self.online {
            return Task::none();
        }
        let index = self
            .request()
            .and_then(|before| detail.requests.iter().position(|r| r.id == before.id))
            .unwrap_or_default();
        let request = detail.requests.get(index);
        let reset = self.request() != request;
        if reset {
            self.review.load(index, request);
            self.error.clear()
        } else {
            self.review.index = index;
        }
        if self.initial_tab || reset && request.is_some() {
            self.tab = if request.is_some() {
                Tab::Review
            } else {
                Tab::Chat
            };
        }
        if request.is_none() && self.tab == Tab::Review {
            self.tab = Tab::Chat
        }
        if self
            .detail
            .as_ref()
            .is_none_or(|d| d.last_turn != detail.last_turn)
        {
            self.patch = None;
            self.patch_error.clear();
            self.pending_patch = None;
        }
        self.initial_tab = false;
        self.detail = Some(detail);
        if self.tab == Tab::Changes && self.patch.is_none() && self.patch_error.is_empty() {
            self.request_patch()
        }
        if reset {
            operation::snap_to("review", iced::widget::scrollable::RelativeOffset::START)
        } else {
            Task::none()
        }
    }
    fn on_t3(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Online(catalog) => {
                self.catalog = catalog;
                self.online = true;
                self.connection.clear();
                self.progress.clear();
            }
            Event::Offline(message) => {
                self.connection = message;
                self.online = false;
                self.invalidate_detail();
                self.waiting = false;
                self.progress.clear();
                self.alert = None;
                self.initial_tab = true;
                self.sending = None;
            }
            Event::Progress(message) => self.progress = message,
            Event::List(list, ids) => {
                self.list = list;
                if self.reading_thread()
                    && self.row().is_none_or(|r| r.detached)
                    && self.detail.is_some()
                {
                    self.invalidate_detail();
                    self.error = "This thread was moved or removed. Open it in T3.".into();
                }
                if let Some(t) = ids
                    .iter()
                    .filter_map(|id| self.list.threads.get(id))
                    .min_by_key(|t| match t.state() {
                        "approval" | "question" => 0,
                        "failed" => 1,
                        _ => 2,
                    })
                {
                    let kind = match t.state() {
                        "failed" => "Error",
                        "approval" => "Approval",
                        "question" => "Question",
                        _ => "Complete",
                    };
                    let extra = if ids.len() > 1 {
                        format!("  +{}", ids.len() - 1)
                    } else {
                        String::new()
                    };
                    self.alert = Some((t.id.clone(), format!("{kind}  ·  {}{extra}", t.title)));
                    if self.settings.chime && !self.surface.display.is_some_and(|d| d.fullscreen) {
                        self.sound_command(sound::Command::Chime)
                    }
                    return self.fade();
                }
            }
            Event::Content(detail) => return self.on_content(detail),
            Event::ContentError(id, reason) => {
                if self.reading_thread() && id == self.current {
                    self.invalidate_detail();
                    self.error = reason;
                    self.progress.clear();
                }
            }
            Event::Complete(what) => {
                if !matches!(what, Outcome::Patch(..) | Outcome::Desktop) {
                    self.waiting = false;
                    self.progress.clear()
                }
                match what {
                    Outcome::Started(id) => {
                        self.clear_sent();
                        self.launch = t3::Launch::default();
                        if self.panel == Panel::Scratch {
                            self.open(id);
                        } else if self.panel != Panel::Thread {
                            self.dispatch(Action::Hide)
                        }
                    }
                    Outcome::Sent(_) => self.clear_sent(),
                    Outcome::Answered(id) if id == self.current => {
                        self.invalidate_detail();
                        self.tab = Tab::Chat;
                        self.initial_tab = true;
                    }
                    Outcome::Patch(id, turn, value)
                        if self.pending_patch.as_ref().is_some_and(|(thread, to)| {
                            thread == &id
                                && *to == turn
                                && self.detail.as_ref().is_some_and(|d| d.last_turn == *to)
                        }) =>
                    {
                        self.pending_patch = None;
                        self.patch = Some(value);
                        self.patch_page = 0;
                        return operation::snap_to(
                            "changes",
                            iced::widget::scrollable::RelativeOffset::START,
                        );
                    }
                    _ => {}
                }
            }
            Event::PatchError(id, to, error) => {
                if self.pending_patch.as_ref() == Some(&(id, to)) {
                    self.pending_patch = None;
                    self.patch_error = error;
                }
            }
            Event::Failed(e) => {
                self.waiting = false;
                self.sending = None;
                self.progress.clear();
                self.error = e;
                self.review.confirm = None;
            }
        }
        Task::none()
    }
    fn nav(&mut self, panel: Panel) -> Task<Msg> {
        self.goto(panel);
        if panel == Panel::Threads {
            self.attention = false
        }
        if panel == Panel::Scratch {
            Self::focus_editor()
        } else {
            Task::none()
        }
    }
    fn native(&mut self, event: Native) -> Task<Msg> {
        self.surface.follow(false);
        match event {
            Native::Scratch => self.nav(Panel::Scratch),
            Native::Threads => self.nav(Panel::Threads),
            Native::Sound => self.nav(Panel::Mixer),
            Native::Settings => self.nav(Panel::Settings),
            Native::Toggle => {
                self.goto(Panel::Compact);
                self.hidden = true;
                Task::none()
            }
            Native::Quit => iced::exit(),
            Native::Reposition => {
                self.surface.invalidate();
                Task::none()
            }
        }
    }
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let focus = matches!(
            msg,
            Msg::Native(Native::Scratch | Native::Threads | Native::Settings | Native::Sound)
        );
        let return_focus = matches!(
            msg,
            Msg::Close
                | Msg::Back
                | Msg::Native(Native::Toggle)
                | Msg::Sound(
                    sound::Command::Next
                        | sound::Command::PlayPause
                        | sound::Command::SetMic { .. }
                )
        );
        let mut task = Task::none();
        match msg {
            Msg::Attached(id, handle) => task = self.attach(id, handle),
            Msg::Display(d) => {
                if self.panel == Panel::Compact || !self.surface.focused() {
                    self.surface.display = Some(d)
                }
            }
            Msg::Native(Native::Toggle) if self.hidden => self.hidden = false,
            Msg::Native(event) => task = self.native(event),
            Msg::Blur
                if self.capture.is_none()
                    && !self.surface.focused()
                    && self.panel != Panel::Compact =>
            {
                self.goto(Panel::Compact);
                self.surface.follow(false);
            }
            Msg::Blur => {}
            Msg::Close => self.goto(Panel::Compact),
            Msg::Back => {
                if self.review.confirm.take().is_some() {
                    self.error.clear()
                } else if self.picker.take().is_some() {
                    self.filter.clear();
                    if self.panel == Panel::Scratch {
                        task = Self::focus_editor()
                    }
                } else if self.panel == Panel::Settings {
                    let previous = self.settings_from.unwrap_or(Panel::Threads);
                    self.goto(previous);
                    if previous == Panel::Scratch {
                        task = Self::focus_editor()
                    }
                } else if self.panel == Panel::Thread {
                    self.goto(Panel::Threads)
                } else {
                    self.goto(Panel::Compact)
                }
            }
            Msg::Quit => task = iced::exit(),
            Msg::Panel(panel) => task = self.nav(panel),
            Msg::Attention => {
                let was = self.attention && matches!(self.panel, Panel::Threads | Panel::Thread);
                self.goto(Panel::Threads);
                self.attention = !was;
                self.search.clear();
                task = operation::snap_to("list", iced::widget::scrollable::RelativeOffset::START);
            }
            Msg::Open(id) => self.open(id),
            Msg::Tab(tab) => {
                self.tab = tab;
                self.error.clear();
                self.review.confirm = None;
                self.initial_tab = false;
                if tab == Tab::Changes && self.patch.is_none() {
                    self.request_patch()
                }
                if tab == Tab::Chat {
                    task = Self::focus_editor()
                }
            }
            Msg::PatchPage(index) if self.tab == Tab::Review => {
                self.review.edit_page = index;
                task =
                    operation::snap_to("review", iced::widget::scrollable::RelativeOffset::START);
            }
            Msg::PatchPage(index) => {
                self.patch_page = index;
                task =
                    operation::snap_to("changes", iced::widget::scrollable::RelativeOffset::START);
            }
            Msg::More(s) => {
                if s == t3::Section::Settled {
                    *self.limits.entry(s).or_insert(10) += 25
                } else {
                    *self.limits.entry(s).or_insert(45) += 60
                }
            }
            Msg::Search(q) => {
                self.search = q;
                self.limits.clear();
                task = operation::snap_to("list", iced::widget::scrollable::RelativeOffset::START)
            }
            Msg::Filter(q) => {
                self.filter = q;
                task =
                    operation::snap_to("chooser", iced::widget::scrollable::RelativeOffset::START)
            }
            Msg::Fold(label) => {
                if !self.folded.remove(&label) {
                    self.folded.insert(label);
                }
            }
            Msg::Edit(action) => self.editor.perform(action),
            Msg::Send(how) => self.send(how),
            Msg::Picker(picker) => {
                self.filter.clear();
                self.picker = picker;
                if matches!(picker, Some(Picker::Project | Picker::Model)) {
                    task = operation::focus("filter")
                }
                if self.panel == Panel::Scratch && picker.is_none() {
                    task = Self::focus_editor()
                }
            }
            Msg::Project(id) => {
                self.picker = None;
                self.launch.project = id;
                self.launch.base_ref.clear();
                let project = self
                    .launch
                    .project
                    .as_ref()
                    .and_then(|id| self.list.project(id));
                self.launch.worktree = project.is_some_and(|p| p.worktree);
                self.launch.selection = project
                    .map(|p| p.model.clone())
                    .filter(|m| m["model"].is_string() && m["instanceId"].is_string());
                task = Self::focus_editor()
            }
            Msg::Model(i) => {
                self.picker = None;
                self.launch.selection = i
                    .and_then(|i| self.catalog.models.get(i))
                    .map(|m| m.selection.clone());
                task = Self::focus_editor()
            }
            Msg::Mode(mode) => {
                self.launch.mode = Some(mode.into());
                self.picker = None;
                task = Self::focus_editor()
            }
            Msg::Plan => self.launch.plan = !self.launch.plan,
            Msg::Worktree if self.launch.project.is_some() => {
                self.launch.worktree = !self.launch.worktree
            }
            Msg::Worktree => {}
            Msg::BaseRef(base) => self.launch.base_ref = base,
            Msg::T3(event) => task = self.on_t3(event),
            Msg::Manage(op)
                if !self.waiting
                    && self.online
                    && self.row().is_some_and(|t| !t.child && !t.detached) =>
            {
                self.waiting = true;
                self.error.clear();
                self.progress = "Updating…".into();
                self.dispatch(Action::Manage(self.current.clone(), op))
            }
            Msg::Manage(_) => {}
            Msg::Desktop if self.online && self.panel == Panel::Thread => {
                self.dispatch(Action::Desktop(self.current.clone()))
            }
            Msg::Desktop => {}
            Msg::Refresh => {
                self.error.clear();
                if self.panel == Panel::Thread {
                    self.open(self.current.clone())
                } else {
                    self.dispatch(Action::Reconnect)
                }
            }
            Msg::Request(index) => {
                if let Some(r) = self.detail.as_ref().and_then(|d| d.requests.get(index)) {
                    self.review.load(index, Some(r));
                    self.error.clear();
                    task = operation::snap_to(
                        "review",
                        iced::widget::scrollable::RelativeOffset::START,
                    )
                }
            }
            Msg::Choose(epoch, id) => {
                if self.review_allowed()
                    && epoch == self.review.epoch
                    && self
                        .request()
                        .is_some_and(|r| r.options.iter().any(|o| o.id == id))
                {
                    self.review.confirm = Some(id);
                    self.error.clear();
                    task = operation::snap_to(
                        "review",
                        iced::widget::scrollable::RelativeOffset::START,
                    );
                }
            }
            Msg::Select(epoch, id, value) => {
                if self.review_allowed()
                    && epoch == self.review.epoch
                    && let Some(question) = self
                        .request()
                        .and_then(|r| r.questions.iter().find(|q| q.id == id))
                {
                    let multi = question.multi;
                    let picks = self.review.picks.entry(id.clone()).or_default();
                    if !multi {
                        picks.clear();
                        self.review.custom.remove(&id);
                    }
                    if picks.contains(&value) {
                        picks.retain(|v| v != &value)
                    } else {
                        picks.push(value)
                    }
                    self.error.clear()
                }
            }
            Msg::Custom(epoch, id, body) => {
                if self.review_allowed()
                    && epoch == self.review.epoch
                    && let Some(q) = self
                        .request()
                        .and_then(|r| r.questions.iter().find(|q| q.id == id && q.custom))
                {
                    if !q.multi && !body.is_empty() {
                        self.review.picks.remove(&id);
                    }
                    self.review.custom.insert(id, body);
                    self.error.clear()
                }
            }
            Msg::Confirm(epoch) => {
                if let Some(id) = self.review.confirm.clone() {
                    let response = if id == "decline" && !self.review.feedback.trim().is_empty() {
                        t3::Response::Feedback(self.review.feedback.clone())
                    } else {
                        t3::Response::Decide(id)
                    };
                    self.respond(epoch, response)
                }
            }
            Msg::Feedback(epoch, value) => {
                if self.review.epoch == epoch && self.review.confirm.as_deref() == Some("decline") {
                    self.review.feedback = value
                }
            }
            Msg::Dismiss(epoch) => self.respond(epoch, t3::Response::Dismiss),
            Msg::Cancel => self.review.confirm = None,
            Msg::Answer(epoch) => self.respond(epoch, t3::Response::Answers(self.review.answers())),
            Msg::Copy(s) => task = iced::clipboard::write(s),
            Msg::Audio(s) => {
                if let Some(e) = &s.error
                    && self.audio.error != s.error
                {
                    self.audio_error = e.clone();
                    task = self.fade()
                }
                self.audio = s;
            }
            Msg::Sound(c) => {
                if matches!(c, sound::Command::SelectOutput(_)) {
                    self.picker = None
                }
                self.audio_error.clear();
                self.sound_command(c)
            }
            Msg::Floating(value) => {
                self.settings.floating = value;
                self.save_settings()
            }
            Msg::Chime => {
                self.settings.chime = !self.settings.chime;
                self.save_settings()
            }
            Msg::Shortcut(i) => {
                if i < window::HOTKEYS.len() {
                    self.settings.shortcut = i;
                    self.picker = None;
                    if !self.demo {
                        self.surface.hotkey(i)
                    }
                    self.save_settings()
                }
            }
            Msg::Clear => {
                self.error.clear();
                self.alert = None;
                self.audio_error.clear()
            }
            Msg::Fade(token) if token == self.generation => {
                self.alert = None;
                self.audio_error.clear()
            }
            Msg::Fade(_) => {}
            Msg::Capture => task = self.screenshot(),
            Msg::Saved(ok) => {
                if !ok {
                    eprintln!("Could not save the demo image.")
                }
                task = iced::exit()
            }
        }
        if return_focus && self.panel == Panel::Compact {
            self.surface.restore_focus();
            self.surface.follow(false);
        }
        self.place(focus);
        task
    }
}
