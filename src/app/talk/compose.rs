//! Replies and new threads by voice. Both are read back, then wait for "send".
use super::*;

/// After this long, "send it" may be about something else.
const FRESH: Duration = Duration::from_secs(5 * 60);

/// Words waiting for "send", exactly as they were read back.
pub struct Draft {
    target: Target,
    text: String,
    pub(in crate::app) at: Instant,
}

enum Target {
    Thread(String),
    /// Its project, model and permissions were read back too.
    New(Box<t3::Launch>),
}

/// What was just sent, until T3 confirms it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sending {
    Reply,
    Thread,
}

impl App {
    fn draft_matches(&self) -> bool {
        self.talk.draft.as_ref().is_some_and(|draft| {
            let there = match &draft.target {
                Target::Thread(id) => {
                    self.panel == Panel::Thread
                        && self.current == *id
                        && self.reply.as_ref() == Some(id)
                }
                Target::New(launch) => {
                    self.panel == Panel::Scratch && self.reply.is_none() && self.launch == **launch
                }
            };
            there && self.files.is_empty() && self.editor.text().trim() == draft.text
        })
    }

    fn read_back(&self, draft: &Draft) -> String {
        let text = &draft.text;
        let launch = match &draft.target {
            Target::Thread(id) => {
                let title = self.title(id);
                return format!("Reply to {title}: {text} Say send or cancel.");
            }
            Target::New(launch) => launch,
        };
        let model = self.selection();
        let model = self.model_name(t3::text(&model["instanceId"]), t3::text(&model["model"]));
        let model = if model.is_empty() || launch.deferred_model.is_some() {
            String::new()
        } else {
            format!(", with {model}")
        };
        let place = self.launch_place();
        let mode = launch.mode.name();
        format!("New thread in {place}{model}, on {mode}: {text} Say send or cancel.")
    }

    fn launch_place(&self) -> &str {
        self.launch
            .project
            .as_ref()
            .and_then(|id| self.list.project(id))
            .map_or("Scratch", |p| p.title.as_str())
    }

    fn hold(&mut self, target: Target, text: &str) -> Task<Msg> {
        self.editor = text_editor::Content::with_text(text);
        let draft = Draft {
            target,
            text: text.into(),
            at: Instant::now(),
        };
        let line = self.read_back(&draft);
        self.talk.draft = Some(draft);
        self.say(&line)
    }

    pub(super) fn talk_reply(&mut self, to: Option<&str>, text: &str) -> Task<Msg> {
        let text = text.trim();
        let id = match to {
            Some(name) => match self.pick(name) {
                Ok(id) => id,
                Err(reason) => return self.say(&reason),
            },
            None if text.is_empty() => return self.say("Say reply, then your message."),
            None => match self.pick("") {
                Ok(id) if self.talk.topic.is_some() || self.panel == Panel::Thread => id,
                _ => return self.say("Open a thread first."),
            },
        };
        self.visit(&id);
        let title = self.title(&id);
        if text.is_empty() {
            return self.say(&format!("Opened {title}. Say reply, then your message."));
        }
        self.tab = Tab::Chat;
        self.initial_tab = false;
        self.picker = None;
        if !self.composing() {
            return self.say(&format!("{title} can't take replies here. Open it in T3."));
        }
        if !self.draft_is_empty() && !self.draft_matches() {
            return self.say(&format!(
                "{title} already has a draft. Send or clear it first."
            ));
        }
        self.hold(Target::Thread(id), text)
    }

    pub(super) fn talk_new(&mut self, rest: &str, direct: bool) -> Task<Msg> {
        if self.waiting {
            return self.say("Something else is still sending. Try again in a moment.");
        }
        let (project, text) = match spoken::destination(&self.list, rest, direct) {
            Ok(found) => found,
            Err(reason) => return self.say(&reason),
        };
        self.goto(Panel::Scratch);
        self.choose_project(project, false);
        let text = text.trim();
        let place = self.launch_place().to_owned();
        if !self.draft_is_empty() && !self.draft_matches() {
            return self.say(&format!(
                "There's already a draft in {place}. Send or clear it first."
            ));
        }
        if self.launch.mode == t3::PermissionMode::FullAccess {
            // That takes a click.
            self.launch.mode = t3::PermissionMode::default();
        }
        if text.is_empty() {
            let line = format!("{place} is open. Say new thread, then what it should do.");
            return Task::batch([Self::focus_editor(), self.say(&line)]);
        }
        self.hold(Target::New(Box::new(self.launch.clone())), text)
    }

    pub(super) fn talk_send(&mut self) -> Task<Msg> {
        let Some(draft) = &self.talk.draft else {
            return self.say("There's nothing to send.");
        };
        // Only the words that were read back, to the place that was named.
        if !self.draft_matches() {
            self.talk.draft = None;
            return self.say("That draft changed, so I didn't send it.");
        }
        if draft.at.elapsed() > FRESH {
            let line = format!("That was a while ago. {}", self.read_back(draft));
            if let Some(draft) = &mut self.talk.draft {
                draft.at = Instant::now()
            }
            return self.say(&line);
        }
        let (how, sending) = match (&draft.target, self.row()) {
            (Target::New(_), _) => (t3::Delivery::Send, Sending::Thread),
            (_, Some(row)) if row.busy() && row.active_run.is_empty() => {
                return self.say("The thread is still starting. Try again in a moment.");
            }
            (_, Some(row)) if row.busy() => {
                (t3::Delivery::Queue(row.active_run.clone()), Sending::Reply)
            }
            _ => (t3::Delivery::Send, Sending::Reply),
        };
        if self.waiting {
            return self.say("Something else is still sending. Try again in a moment.");
        }
        let line = match (&how, sending) {
            (_, Sending::Thread) => "Starting…",
            (t3::Delivery::Queue(_), _) => "Queueing…",
            _ => "Sending…",
        };
        if sending == Sending::Reply {
            self.tab = Tab::Chat
        }
        self.picker = None;
        self.send(how);
        if !self.waiting {
            return self.say("I couldn't send that. Check it on screen.");
        }
        self.talk.draft = None;
        self.talk.sending = Some(sending);
        self.show(line)
    }

    pub(in crate::app) fn talk_sent(&mut self, ok: bool) -> Task<Msg> {
        let line = match (self.talk.sending.take(), ok) {
            (None, _) => return Task::none(),
            (Some(Sending::Reply), true) => "Sent.",
            (Some(Sending::Thread), true) => "Started.",
            (Some(Sending::Reply), false) => "That may not have been sent. Check the thread.",
            (Some(Sending::Thread), false) => "That may not have started. Check T3.",
        };
        self.say(line)
    }

    pub(super) fn talk_cancel(&mut self) -> Task<Msg> {
        if !self.draft_matches() {
            return self.show("There's nothing to cancel.");
        }
        self.editor = text_editor::Content::new();
        self.talk.draft = None;
        self.say("Cancelled.")
    }

    /// Agreement is easy to say in passing, so it never sends.
    pub(super) fn talk_yes(&mut self) -> Task<Msg> {
        if self.draft_matches() {
            return self.say("To send it, say send it.");
        }
        let permission = self
            .request()
            .is_some_and(|request| request.questions.is_empty());
        if permission {
            return self.say(CLICK);
        }
        self.show("There's nothing to confirm.")
    }
}
