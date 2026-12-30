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
        if self.tab != Tab::Chat && self.picker == Some(Picker::Model) {
            self.picker = None;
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
            Event::Artwork(key, pixels) => {
                if self
                    .list
                    .projects
                    .iter()
                    .any(|p| p.favicon.as_ref() == Some(&key))
                {
                    if let Some(image) = pixels {
                        self.artwork.insert(
                            key,
                            iced::widget::image::Handle::from_rgba(
                                image.width(),
                                image.height(),
                                image.as_raw().clone(),
                            ),
                        );
                    } else {
                        self.artwork.remove(&key);
                    }
                }
            }
            Event::RemoteProjects(host, id, result) => self.receive_machine(host, id, result),
            Event::Online(catalog) => {
                if self.remote.as_ref().is_some_and(|id| {
                    !catalog.linked.iter().any(|e| &e.id == id)
                        || self.catalog.environment.id != catalog.environment.id
                }) {
                    self.remote = None;
                }
                if self.catalog.environment.id != catalog.environment.id {
                    if self.catalog.environment.id.is_empty() {
                        self.bind_initial_scratch(&catalog.environment.id);
                    }
                    self.machines.started.clear();
                    self.machines.loading.clear();
                    self.machines.errors.clear();
                    self.artwork.clear();
                    self.reply_efforts.clear();
                    self.project_filter = None;
                }
                self.reply_efforts.retain(|_, pick| {
                    catalog
                        .model(&pick.provider, &pick.model)
                        .is_some_and(|m| pick.valid_for(m))
                });
                let newly_linked = self.remote.clone().filter(|id| {
                    catalog.peers.contains(id) && (!self.online || !self.catalog.peers.contains(id))
                });
                self.catalog = catalog;
                if let Some(saved) = self.launch.deferred_model.take() {
                    self.launch.restore_model(&self.catalog, Some(&saved));
                }
                if self.choosing_launch_model()
                    && matches!(&self.model_scope, ModelScope::Profile(id) if self.model_catalog().profile(id).is_none())
                {
                    self.model_scope = self.selected_scope();
                }
                self.online = true;
                if let Some(id) = newly_linked {
                    self.load_machine(&id);
                }
                self.connection.clear();
                if !self.waiting {
                    self.progress.clear();
                }
            }
            Event::Offline(message) => {
                if self.panel == Panel::Thread && self.picker == Some(Picker::Model) {
                    self.picker = None;
                }
                self.connection = message;
                self.online = false;
                self.invalidate_detail();
                self.machines.loading.clear();
                if !self.sending.as_ref().is_some_and(|s| s.remote) {
                    self.waiting = false;
                    self.progress.clear();
                    self.sending = None;
                }
                self.alert = None;
                self.initial_tab = true;
                return self.talk_offline();
            }
            Event::Progress(message) => self.progress = message,
            Event::List(list, ids) => {
                self.artwork.retain(|key, _| {
                    list.projects
                        .iter()
                        .any(|p| p.favicon.as_ref() == Some(key))
                });
                if self
                    .project_filter
                    .as_ref()
                    .is_some_and(|id| list.project(id).is_none())
                {
                    self.project_filter = None;
                    self.limits.clear();
                }
                self.reply_efforts.retain(|id, pick| {
                    list.threads
                        .get(id)
                        .is_some_and(|row| row.provider == pick.provider && row.model == pick.model)
                });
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
            Event::Content(detail) => {
                let task = self.on_content(detail);
                return Task::batch([task, self.talk_read()]);
            }
            Event::ContentError(id, reason) => {
                if self.reading_thread() && id == self.current {
                    self.invalidate_detail();
                    self.error = reason;
                    self.progress.clear();
                }
                return self.talk_unread(&id);
            }
            Event::Complete(what) => {
                if !matches!(what, Outcome::Patch(..) | Outcome::Desktop) {
                    self.waiting = false;
                    self.progress.clear()
                }
                // Restore the next draft from the acknowledged selection. Save
                // after navigation so a write error remains visible.
                let save_model = match &what {
                    Outcome::RemoteStarted(receipt) => {
                        let models = &mut self.settings.remote_models;
                        let id = &receipt.environment;
                        if models.get(id) == receipt.preference.as_ref() {
                            false
                        } else {
                            if let Some(p) = &receipt.preference {
                                models.insert(id.clone(), p.clone());
                            } else {
                                models.remove(id);
                            }
                            true
                        }
                    }
                    Outcome::Started(_, Some(used)) | Outcome::Sent(_, Some(used))
                        if self.settings.last_model.as_ref() != Some(used) =>
                    {
                        self.settings.last_model = Some(used.clone());
                        true
                    }
                    _ => false,
                };
                let mut spoken = Task::none();
                match what {
                    Outcome::RemoteStarted(created) => {
                        let current = self.clear_sent();
                        let id = created.environment.clone();
                        let same_host = self.catalog.environment.id == created.host;
                        if same_host {
                            self.machines.started.insert(id.clone(), created);
                        }
                        if current {
                            self.reset_composer();
                            if self.panel == Panel::Scratch && same_host {
                                self.goto(Panel::Threads);
                                self.directory = Some(Directory::Environments);
                                self.remote = Some(id);
                                if save_model {
                                    self.save_settings();
                                }
                                return operation::snap_to(
                                    "desktop-projects",
                                    iced::widget::scrollable::RelativeOffset::START,
                                );
                            }
                        }
                    }
                    Outcome::Started(id, _) => {
                        let current = self.clear_sent();
                        if current {
                            self.reset_composer();
                        }
                        if current && self.panel == Panel::Scratch {
                            self.open(id);
                        } else if self.panel != Panel::Thread {
                            self.dispatch(Action::Hide)
                        }
                        spoken = self.talk_sent(true);
                    }
                    Outcome::Sent(..) => {
                        self.clear_sent();
                        spoken = self.talk_sent(true);
                    }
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
                if save_model {
                    self.save_settings();
                }
                return spoken;
            }
            Event::PatchError(id, to, error) => {
                if self.pending_patch.as_ref() == Some(&(id, to)) {
                    self.pending_patch = None;
                    self.patch_error = error;
                }
            }
            Event::VoiceReady(Err(reason)) if self.listening() => {
                return self.talk_failed(&reason);
            }
            Event::VoiceReady(result) => self.voice_ready(result),
            Event::Transcript(id, result) => {
                if let Some(task) = self.talk_transcript(id, &result) {
                    return task;
                }
                return self.transcribed(id, result);
            }
            Event::Interpretation(id, answer) => return self.talk_interpretation(id, answer),
            Event::Failed(e) => {
                self.waiting = false;
                self.sending = None;
                self.progress.clear();
                self.error = e;
                self.review.confirm = None;
                return self.talk_sent(false);
            }
        }
        Task::none()
    }
    pub(super) fn nav(&mut self, panel: Panel) -> Task<Msg> {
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
        if event == Native::Reposition {
            self.refresh_monitors();
        }
        self.surface.follow(self.panel != Panel::Compact);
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
            Native::Quit => self.quit(),
            Native::Talk => {
                self.surface.follow(self.panel != Panel::Compact);
                self.talk_start()
            }
            Native::Reposition => {
                self.surface.invalidate();
                Task::none()
            }
        }
    }
    pub(super) fn select(&mut self, epoch: u64, id: String, value: String) {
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
    fn quit(&mut self) -> Task<Msg> {
        // Ends the audio worker, which puts Spotify back as it was.
        self.sound = None;
        iced::exit()
    }
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let task = self.handle(msg);
        self.hush_music();
        task
    }
    fn handle(&mut self, msg: Msg) -> Task<Msg> {
        let focus = matches!(
            msg,
            Msg::Native(Native::Scratch | Native::Threads | Native::Settings | Native::Sound)
        );
        let return_focus = matches!(
            msg,
            Msg::Close
                | Msg::Back
                | Msg::Native(Native::Toggle)
                | Msg::Sound(sound::Command::Next | sound::Command::PlayPause)
        );
        let mut task = Task::none();
        match msg {
            Msg::Ready(id, handle) => task = self.attach(id, handle),
            Msg::Display(d) => {
                // An open panel stays put while the mouse visits another monitor.
                let here = |s: window::Display| (s.x, s.y) == (d.x, d.y);
                if self.panel == Panel::Compact || self.surface.display.is_none_or(here) {
                    self.surface.display = Some(d)
                }
            }
            Msg::Native(Native::Toggle) if self.hidden => self.hidden = false,
            Msg::TalkCheck => {
                if !window::talk_held() {
                    self.talk_release()
                }
            }
            Msg::TalkHeard(id, update) => task = self.talk_heard(id, update),
            Msg::TalkRead(turn) => self.talk_done(turn),
            Msg::TalkFade(shown) => self.talk_fade(shown),
            Msg::TalkDismiss => self.talk_dismiss(),
            Msg::TalkUnsure(request) => task = self.talk_unsure(request),
            Msg::Speaker(id) => task = self.choose_speaker(id),
            Msg::Pace(pace) => self.choose_pace(pace),
            Msg::Aloud(aloud) => self.choose_aloud(aloud),
            Msg::VoiceFiles(update) => self.voice_files(update),
            Msg::CancelVoices => self.talk.download = None,
            Msg::TalkKey => {
                self.settings.talk = !self.settings.talk;
                if !self.settings.talk {
                    self.stop_assistance()
                }
                if !self.demo {
                    self.surface.talk_key(self.settings.talk)
                }
                self.save_settings()
            }
            Msg::VoiceAssist => {
                self.settings.voice_assist = !self.settings.voice_assist;
                if !self.settings.voice_assist {
                    self.stop_assistance()
                }
                self.save_settings()
            }
            Msg::Native(event) => task = self.native(event),
            Msg::Blur
                if self.capture.is_none()
                    && !self.choosing
                    && !self.recording()
                    && !self.surface.focused()
                    && self.panel != Panel::Compact =>
            {
                self.goto(Panel::Compact);
                self.surface.follow(false);
            }
            Msg::Blur => {}
            Msg::Hover(over) => self.hovered = over,
            // Placing the bar below moves it along.
            Msg::Glide => {}
            Msg::Close => self.goto(Panel::Compact),
            Msg::Back if self.recording() => {
                self.drop_dictation();
                task = Self::focus_editor()
            }
            Msg::Back if self.remote.is_some() => {
                self.remote = None;
                self.project_query.clear();
            }
            Msg::Back => {
                if self.directory.take().is_some() {
                    self.project_query.clear();
                } else if self.review.confirm.take().is_some() {
                    self.error.clear()
                } else if self.picker.take().is_some() {
                    self.filter.clear();
                    if matches!(self.panel, Panel::Scratch | Panel::Thread) {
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
            Msg::Quit => task = self.quit(),
            Msg::Panel(panel) => task = self.nav(panel),
            Msg::Attention => {
                let was = self.attention && matches!(self.panel, Panel::Threads | Panel::Thread);
                self.goto(Panel::Threads);
                self.attention = !was;
                self.project_filter = None;
                self.limits.clear();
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
            Msg::Browse(page) => {
                self.directory = page;
                self.remote = None;
                self.project_query.clear();
                self.picker = None;
                if page == Some(Directory::Environments) && self.online && !self.waiting {
                    self.dispatch(Action::RefreshEnvironments);
                }
                if page == Some(Directory::Projects) {
                    task = operation::focus("project-query");
                }
            }
            Msg::BrowseMachine(id) => {
                if (self.directory == Some(Directory::Environments)
                    || self.picker == Some(Picker::Environment))
                    && self.catalog.linked.iter().any(|e| e.id == id)
                {
                    self.load_machine(&id);
                    self.remote = Some(id);
                    self.filter.clear();
                    self.project_query.clear();
                    task = operation::snap_to(
                        "desktop-projects",
                        iced::widget::scrollable::RelativeOffset::START,
                    );
                }
            }
            Msg::NewOn(id, project) => {
                if self.remote.as_ref() == Some(&id)
                    && !self.waiting
                    && let Some(live) = self.remote_ready(&id)
                    && project
                        .as_ref()
                        .is_none_or(|p| live.projects.iter().any(|item| item.id == *p))
                {
                    let composing =
                        self.panel == Panel::Scratch && self.picker == Some(Picker::Environment);
                    task = self.nav(Panel::Scratch);
                    self.choose_destination(Some(id), project, composing);
                }
            }
            Msg::OpenStarted(id) => {
                if self.online
                    && !self.waiting
                    && self.remote.as_ref() == Some(&id)
                    && let Some(receipt) = self.machines.started.get(&id)
                {
                    self.dispatch(Action::DesktopStarted(receipt.clone()));
                }
            }
            Msg::OpenInDesktop(id, thread) => {
                if !self.waiting && self.online && self.remote.as_ref() == Some(&id) {
                    self.dispatch(Action::DesktopEnvironment(id, thread))
                }
            }
            Msg::FindProject(q) => {
                self.project_query = q;
                task = operation::snap_to(
                    if self.remote.is_some() {
                        "desktop-projects"
                    } else {
                        "directory"
                    },
                    iced::widget::scrollable::RelativeOffset::START,
                )
            }
            Msg::Scope(id) => {
                self.remote = None;
                self.project_filter = id.filter(|id| self.list.project(id).is_some());
                self.directory = None;
                self.project_query.clear();
                self.search.clear();
                self.attention = false;
                self.limits.clear();
                task = operation::snap_to("list", iced::widget::scrollable::RelativeOffset::START);
            }
            Msg::NewIn(id) => {
                if let Some(project) = self.list.project(&id) {
                    let target = (!project.scratch).then_some(id);
                    task = self.nav(Panel::Scratch);
                    self.choose_project(target, false);
                } else {
                    self.error = "That project is no longer available.".into();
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
            Msg::Edit(action) => {
                self.editor.perform(action);
                self.claim_environment();
            }
            Msg::Attach => task = self.attach_files(),
            Msg::Paste => task = self.paste_files(),
            Msg::Attached(key, files, problem) => {
                task = self.add_files(key, files, problem);
                self.claim_environment();
            }
            Msg::Detach(i) => {
                if i < self.files.len() {
                    self.files.remove(i);
                    self.error.clear();
                    task = Self::focus_editor()
                }
            }
            Msg::Dictate => task = self.dictate(),
            Msg::Heard(id, update) => self.heard(id, update),
            Msg::FinishDictation => {
                self.finish_dictation();
                task = Self::focus_editor()
            }
            Msg::DropDictation => {
                self.drop_dictation();
                self.error.clear();
                task = Self::focus_editor()
            }
            Msg::RetryDictation => self.retry_dictation(),
            Msg::AllowRetry => {
                if !self.waiting
                    && self.remote_draft()
                    && let Some(origin) = &self.launch.remote
                    && origin.submitted()
                {
                    self.launch.remote = Some(t3::RemoteOrigin::new(&origin.host));
                    self.error.clear();
                    task = Self::focus_editor();
                }
            }
            Msg::Send(how) => self.send(how),
            Msg::Picker(Some(Picker::Project))
                if self.remote_draft() && self.picker != Some(Picker::Environment) =>
            {
                let id = self.launch.environment.clone();
                self.picker = Some(Picker::Environment);
                self.directory = None;
                self.filter.clear();
                self.project_query.clear();
                self.load_machine(&id);
                self.remote = Some(id);
                task = operation::snap_to(
                    "desktop-projects",
                    iced::widget::scrollable::RelativeOffset::START,
                );
            }
            Msg::Picker(picker) => {
                self.directory = None;
                self.remote = None;
                self.project_query.clear();
                self.filter.clear();
                self.picker = picker;
                if picker == Some(Picker::Speaker) {
                    self.load_voices();
                }
                if picker == Some(Picker::Environment) && self.online && !self.waiting {
                    self.dispatch(Action::RefreshEnvironments);
                }
                if picker == Some(Picker::Model) {
                    if self.panel == Panel::Scratch {
                        self.model_scope = self.selected_scope();
                    }
                    if self.online && !self.waiting && !self.remote_draft() {
                        self.dispatch(Action::RefreshModels);
                    }
                }
                if self.panel == Panel::Scratch
                    && matches!(picker, Some(Picker::Project | Picker::Model))
                {
                    task = operation::focus("filter")
                }
                if matches!(self.panel, Panel::Scratch | Panel::Thread) && picker.is_none() {
                    task = Self::focus_editor()
                }
            }
            Msg::Project(id) => {
                self.picker = None;
                self.remote = None;
                self.error.clear();
                self.choose_project(id, true);
                task = Self::focus_editor()
            }
            Msg::Profile(scope) if self.choosing_launch_model() => {
                self.model_scope = scope;
                self.filter.clear();
                task = Task::batch([
                    operation::focus("filter"),
                    operation::snap_to("chooser", iced::widget::scrollable::RelativeOffset::START),
                ]);
            }
            Msg::Model(key) if self.choosing_launch_model() => {
                let reset = key.is_none();
                if self.select_model(key) {
                    if reset || !self.selected_model_visible() {
                        self.filter.clear();
                        self.model_scope = self.selected_scope();
                    }
                    task = operation::snap_to(
                        "levels",
                        iced::widget::scrollable::RelativeOffset::START,
                    );
                }
            }
            Msg::Effort(pick) => {
                if self.select_effort(pick) && self.panel == Panel::Thread {
                    self.picker = None;
                    task = Self::focus_editor()
                }
            }
            Msg::Mode(mode) if self.choosing_launch_model() && !self.remote_draft() => {
                self.launch.mode = mode;
            }
            Msg::Model(_) | Msg::Profile(_) | Msg::Mode(_) => {}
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
                if self.online
                    && let Some(id) = self.remote.clone()
                {
                    self.dispatch(Action::RefreshEnvironments);
                    self.load_machine(&id);
                } else if self.directory.is_some() || self.picker == Some(Picker::Environment) {
                    self.dispatch(if self.online {
                        Action::RefreshProjects
                    } else {
                        Action::Reconnect
                    });
                } else if self.panel == Panel::Thread {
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
            Msg::Select(epoch, id, value) => self.select(epoch, id, value),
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
            Msg::WrapCode => self.unwrapped = !self.unwrapped,
            Msg::Link(link) => {
                self.error.clear();
                // The simulated app never leaves its own window.
                if !self.demo {
                    task = self.follow(link)
                }
            }
            Msg::Linked(result) => {
                if let Err(e) = result {
                    self.error = e.into()
                }
            }
            Msg::Audio(s) => {
                if let Some(e) = &s.error
                    && self.audio.error != s.error
                {
                    self.audio_error = e.clone();
                    task = self.fade()
                }
                self.set_audio(s);
                task = Task::batch([task, self.talk_confirmed()])
            }
            Msg::Sound(c) => {
                if matches!(c, sound::Command::SelectOutput(_)) {
                    self.picker = None
                }
                self.audio_error.clear();
                self.sound_command(c)
            }
            Msg::Scrub(song, at) => self.scrub = Some((song, at)),
            Msg::Seek => {
                if let Some((song, position)) = self.scrub.take()
                    && self.audio.track.as_ref().is_some_and(|t| t.key() == song)
                {
                    // Hold the new position until Spotify reports it.
                    if let Some(track) = &mut Arc::make_mut(&mut self.audio).track {
                        track.moved_to(position, chrono::Utc::now().timestamp_millis());
                    }
                    self.audio_error.clear();
                    self.sound_command(sound::Command::Seek {
                        track: song,
                        position,
                    });
                }
            }
            // The update itself redraws the position.
            Msg::Tick => {}
            Msg::Floating(value) => {
                self.settings.floating = value;
                self.save_settings()
            }
            Msg::Glass(look) => {
                self.settings.set_look(look);
                self.surface.set_glass(look);
                self.save_settings()
            }
            Msg::Tuck(tuck) => {
                self.settings.tuck = tuck;
                self.save_settings()
            }
            Msg::Monitor(index) => {
                self.settings.monitor =
                    index
                        .and_then(|i| self.monitors.get(i))
                        .map(|m| crate::settings::Pin {
                            id: m.id.clone(),
                            name: m.name.clone(),
                        });
                self.picker = None;
                self.refresh_monitors();
                // Show the choice at once. Unpinning leaves the panel here.
                self.surface.follow(self.settings.monitor.is_none());
                self.save_settings()
            }
            Msg::Chime => {
                self.settings.chime = !self.settings.chime;
                self.save_settings()
            }
            Msg::QuietCalls => {
                self.settings.quiet_calls = !self.settings.quiet_calls;
                self.sound_command(sound::Command::QuietCalls(self.settings.quiet_calls));
                self.save_settings()
            }
            Msg::HushMusic => {
                self.settings.hush_music = !self.settings.hush_music;
                self.save_settings()
            }
            Msg::AgentIcon(icon) => {
                self.settings.agent_icon = icon;
                self.picker = None;
                self.save_settings();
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
        // Nobody should be recorded without seeing it.
        if self.recording() && (!self.composing() || self.dictation().is_none()) {
            self.finish_dictation();
        }
        if return_focus && self.panel == Panel::Compact {
            self.surface.restore_focus();
            self.surface.follow(false);
        }
        self.place(focus);
        task
    }
}
