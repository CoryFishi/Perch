use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DraftKey {
    New(String, Option<String>),
    Thread(String),
}

pub(super) struct PendingSend {
    pub key: DraftKey,
    pub body: t3::Prompt,
    pub remote: bool,
    pub reply_effort: Option<t3::EffortChoice>,
}

#[derive(Default)]
pub(super) struct SavedDraft {
    pub editor: text_editor::Content,
    pub files: t3::Attachments,
    options: Option<(t3::Launch, bool)>,
}

impl SavedDraft {
    fn holds(&self, sent: &t3::Prompt) -> bool {
        self.editor.text() == sent.text && self.files == sent.files
    }
}

impl App {
    /// Work that began in the first Scratch while T3 was closed belongs to the
    /// connected one.
    pub(super) fn current_key(&self, key: DraftKey) -> DraftKey {
        match key {
            DraftKey::New(env, None) if env.is_empty() => {
                DraftKey::New(self.catalog.environment.id.clone(), None)
            }
            key => key,
        }
    }

    pub fn draft_is_empty(&self) -> bool {
        self.editor.text().trim().is_empty() && self.files.is_empty()
    }

    pub(super) fn draft_key(&self) -> DraftKey {
        if let Some(id) = &self.reply {
            return DraftKey::Thread(id.clone());
        }
        let env = if self.launch.environment.is_empty() {
            &self.catalog.environment.id
        } else {
            &self.launch.environment
        };
        DraftKey::New(env.clone(), self.launch.project.clone())
    }

    // The first Scratch can be sent before Nightly starts. Give its pending
    // acknowledgment the same key as the editor when the environment arrives.
    pub(super) fn bind_initial_scratch(&mut self, environment: &str) {
        let offline = DraftKey::New(String::new(), None);
        let connected = DraftKey::New(environment.to_owned(), None);
        if let Some(pending) = self.sending.as_mut().filter(|s| s.key == offline) {
            pending.key = connected.clone();
        }
        if let Some(saved) = self.drafts.remove(&offline) {
            self.drafts.entry(connected).or_insert(saved);
        }
    }

    fn park_editor(&mut self) {
        let editor = std::mem::take(&mut self.editor);
        let files = std::mem::take(&mut self.files);
        if !editor.text().is_empty() || !files.is_empty() {
            let options = self
                .reply
                .is_none()
                .then(|| (self.launch.clone(), self.explicit_model));
            self.drafts.insert(
                self.draft_key(),
                SavedDraft {
                    editor,
                    files,
                    options,
                },
            );
        }
    }

    fn restore_editor(&mut self) {
        if let Some(saved) = self.drafts.remove(&self.draft_key()) {
            self.editor = saved.editor;
            self.files = saved.files;
            if let Some((launch, explicit)) = saved.options {
                self.launch = launch;
                if let Some(saved) = self.launch.deferred_model.take() {
                    self.launch.restore_model(&self.catalog, Some(&saved));
                }
                self.explicit_model = explicit;
            }
        }
    }

    pub(super) fn switch_reply(&mut self, id: Option<String>) {
        if self.reply != id {
            self.park_editor();
            self.reply = id;
            self.restore_editor();
        }
    }

    pub(super) fn reset_composer(&mut self) {
        self.launch = t3::Launch::default();
        self.explicit_model = false;
        self.launch
            .restore_model(&self.catalog, self.settings.last_model.as_ref());
        self.restore_editor();
    }

    // A directory shortcut opens a separate draft. The composer's picker can
    // move the current prompt, unless that would replace a draft or a pending send.
    pub(super) fn choose_project(&mut self, id: Option<String>, move_prompt: bool) {
        self.choose_destination(None, id, move_prompt);
    }

    pub(super) fn choose_destination(
        &mut self,
        remote: Option<String>,
        id: Option<String>,
        move_prompt: bool,
    ) {
        let env = remote
            .clone()
            .unwrap_or_else(|| self.catalog.environment.id.clone());
        let target = DraftKey::New(env.clone(), id.clone());
        if self.draft_key() == target && self.launch.remote.is_some() == remote.is_some() {
            self.launch.environment = env;
            return;
        }
        let pending = self
            .sending
            .as_ref()
            .is_some_and(|pending| pending.key == self.draft_key());
        if !move_prompt || self.drafts.contains_key(&target) || pending {
            self.park_editor();
            self.launch = t3::Launch::default();
            self.explicit_model = false;
        } else {
            self.move_dictation(&self.draft_key(), &target);
        }
        if self.launch.remote.is_some() != remote.is_some()
            || !self.launch.environment.is_empty() && self.launch.environment != env
        {
            self.explicit_model = false;
            self.launch = t3::Launch::default();
        }
        self.launch.remote = remote
            .as_ref()
            .map(|_| t3::RemoteOrigin::new(&self.catalog.environment.id));
        if remote.is_some() {
            self.launch.mode = t3::PermissionMode::ApprovalRequired;
        }
        self.launch.environment = env;
        self.launch.project = id;
        self.launch.base_ref.clear();
        let project = self
            .launch
            .project
            .as_deref()
            .and_then(|id| self.draft_project(id));
        let model = project.map(|p| p.model.clone());
        self.launch.worktree = project.is_some_and(|p| p.worktree);
        if !self.explicit_model {
            self.launch.selection =
                model.filter(|m| m["model"].is_string() && m["instanceId"].is_string());
            if let Some(peer) = remote {
                if let Some(live) = self.machines.live.get(&peer) {
                    // With no explicit override, let the remote T3 project supply its defaults.
                    self.launch.selection = None;
                    self.launch
                        .restore_model(&live.catalog, self.settings.remote_models.get(&peer));
                }
            } else {
                self.launch
                    .restore_model(&self.catalog, self.settings.last_model.as_ref());
            }
        }
        self.restore_editor();
    }

    // Only navigate away if this is still the exact draft that was submitted.
    pub(super) fn clear_sent(&mut self) -> bool {
        let Some(PendingSend {
            key,
            body,
            reply_effort,
            ..
        }) = self.sending.take()
        else {
            return false;
        };
        if let (DraftKey::Thread(id), Some(pick)) = (&key, reply_effort)
            && self.reply_efforts.get(id) == Some(&pick)
        {
            self.reply_efforts.remove(id);
        }
        if key == self.draft_key() {
            if self.editor.text() == body.text && self.files == body.files {
                self.editor = text_editor::Content::new();
                self.files.clear();
                return true;
            }
            if self.reply.is_none()
                && let Some(origin) = &self.launch.remote
            {
                // A confirmed launch may have finished while the user typed a new prompt.
                self.launch.remote = Some(t3::RemoteOrigin::new(&origin.host));
            }
        } else if self.drafts.get(&key).is_some_and(|d| d.holds(&body)) {
            self.drafts.remove(&key);
        } else if let Some((launch, _)) = self.drafts.get_mut(&key).and_then(|d| d.options.as_mut())
            && let Some(origin) = &launch.remote
        {
            launch.remote = Some(t3::RemoteOrigin::new(&origin.host));
        }
        false
    }
}
