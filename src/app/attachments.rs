use super::*;
use perch::platform::{clipboard, picker};
use std::path::PathBuf;
use t3::{Attachment, Attachments};

type Loaded = (Attachments, Option<String>);

fn load(paths: Vec<PathBuf>) -> Loaded {
    let mut files = Attachments::new();
    let mut problem = None;
    for path in paths {
        match Attachment::open(&path) {
            Ok(file) => files.push(Arc::new(file)),
            Err(e) => problem = problem.or(Some(e)),
        }
    }
    (files, problem)
}

impl App {
    /// Why this draft can't take files, if so.
    pub fn attachments_blocked(&self) -> Option<&'static str> {
        self.remote_draft()
            .then_some("Perch can’t send attachments to another machine.")
    }

    fn gather(&mut self, read: impl FnOnce() -> Loaded + Send + 'static) -> Task<Msg> {
        self.error.clear();
        self.gathering += 1;
        let key = self.draft_key();
        let (send, reply) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || send.send(read()));
        Task::perform(reply, move |loaded| {
            let (files, problem) = loaded.unwrap_or_default();
            Msg::Attached(key.clone(), files, problem)
        })
    }

    pub(super) fn attach_files(&mut self) -> Task<Msg> {
        if self.choosing || self.attachments_blocked().is_some() || self.demo {
            return Task::none();
        }
        self.choosing = true;
        let owner = self.surface.raw();
        self.gather(move || match picker::files(owner) {
            Ok(paths) => load(paths),
            Err(e) => (Vec::new(), Some(e.into())),
        })
    }

    pub(super) fn paste_files(&mut self) -> Task<Msg> {
        if let Some(reason) = self.attachments_blocked() {
            self.error = reason.into();
            return Task::none();
        }
        self.gather(|| match clipboard::read() {
            Some(clipboard::Pasted::Files(paths)) => load(paths),
            Some(clipboard::Pasted::Png(bytes)) => {
                match Attachment::from_bytes("Pasted image.png", bytes) {
                    Ok(file) => (vec![Arc::new(file)], None),
                    Err(e) => (Vec::new(), Some(e)),
                }
            }
            None => (Vec::new(), Some("Windows couldn’t paste that.".into())),
        })
    }

    /// Files belong to the draft that asked for them, even if it was left.
    pub(super) fn add_files(
        &mut self,
        key: DraftKey,
        mut files: Attachments,
        problem: Option<String>,
    ) -> Task<Msg> {
        self.gathering = self.gathering.saturating_sub(1);
        self.choosing = false;
        let key = self.current_key(key);
        let draft = if key == self.draft_key() {
            &mut self.files
        } else if files.is_empty() {
            return Task::none();
        } else {
            &mut self.drafts.entry(key).or_default().files
        };
        files.retain(|f| !draft.contains(f));
        draft.extend(files);
        let limit = t3::check_attachments(draft).err();
        if let Some(e) = problem.or(limit) {
            self.error = e;
        }
        if self.composing() {
            Self::focus_editor()
        } else {
            Task::none()
        }
    }
}
