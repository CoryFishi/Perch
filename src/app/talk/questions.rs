//! Reads what an agent wants. Voice can mark an answer to a question, but
//! sending it takes a click, and so does every permission.
use super::*;

fn clip(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}, and more", text[..end].trim_end()),
        None => text,
    }
}

impl App {
    pub(super) fn talk_asking(&mut self, query: &str) -> Task<Msg> {
        let asks = |t: &t3::Thread| !t.detached && !t.request.is_empty();
        let known = self.pick(query);
        let id = match known {
            Err(reason) if !query.is_empty() => return self.say(&reason),
            Ok(id) if self.list.threads.get(&id).is_some_and(|t| asks(t)) => id,
            Ok(id) if !query.is_empty() => {
                self.talk.about(&id);
                let line = format!("{} isn't asking anything.", self.title(&id));
                return self.say(&line);
            }
            _ => {
                let now = chrono::Utc::now().timestamp_millis();
                let newest = self
                    .list
                    .threads
                    .values()
                    .filter(|t| asks(t) && !self.list.snoozed(t, now))
                    .max_by_key(|t| (t.request_at, t.updated));
                match newest {
                    Some(thread) => thread.id.clone(),
                    None => return self.say("Nothing is asking you anything."),
                }
            }
        };
        self.fetch(&id, Want::Question)
    }

    pub(super) fn talk_question(&mut self) -> Task<Msg> {
        let line = self.request_line();
        if self.request().is_some() {
            self.tab = Tab::Review;
            self.picker = None
        }
        self.say(&line)
    }

    fn request_line(&self) -> String {
        let title = self.title(&self.current);
        let allowed = self.row().is_none_or(|t| !t.user_only);
        let Some(request) = self.request().filter(|r| r.active && allowed) else {
            return match self.row() {
                Some(row) if row.request.is_empty() => format!("{title} isn't asking anything."),
                _ => format!("{title} needs you, but only T3 can take the answer."),
            };
        };
        let more = self.detail.as_ref().map_or(0, |d| d.requests.len()) > 1;
        let mut out = String::new();
        if request.questions.is_empty() {
            let app = if request.app_name.is_empty() {
                "a tool"
            } else {
                &request.app_name
            };
            let wants = match request.kind.as_str() {
                "command" => "run a command".to_owned(),
                "file-read" => "read a file".to_owned(),
                "file-change" => "change a file".to_owned(),
                "mcp-elicitation" => format!("use {app}"),
                _ => "do something that needs permission".to_owned(),
            };
            spoken::sentence(&mut out, &format!("{title} wants to {wants}"));
            for part in [&request.prompt, &request.reason, &request.warning] {
                spoken::sentence(&mut out, &clip(part, 200))
            }
            spoken::sentence(&mut out, "That needs a click");
        } else {
            let at = self.unanswered().unwrap_or(0);
            spoken::sentence(&mut out, &format!("{title} asks"));
            spoken::sentence(&mut out, &self.question_line(&request.questions[at]));
        }
        if more {
            spoken::sentence(&mut out, "There's another request after this one")
        }
        out
    }

    fn question_line(&self, question: &t3::Question) -> String {
        let mut out = String::new();
        spoken::sentence(&mut out, &clip(&question.title, 400));
        for (i, option) in question.options.iter().enumerate() {
            let label = &option.label;
            let mut line = format!("Option {}, {label}", i + 1);
            if self.settings.aloud == Aloud::Full && !option.description.is_empty() {
                line.push_str(&format!(": {}", clip(&option.description, 140)))
            }
            spoken::sentence(&mut out, &line)
        }
        spoken::sentence(
            &mut out,
            if question.options.is_empty() {
                "Type the answer on screen"
            } else if question.multi {
                "You can choose several. Say option and a number"
            } else {
                "Say option and a number"
            },
        );
        out
    }

    fn unanswered(&self) -> Option<usize> {
        let review = &self.review;
        self.request()?.questions.iter().position(|q| {
            let picked = review.picks.get(&q.id).map_or(0, Vec::len);
            let typed = review
                .custom
                .get(&q.id)
                .is_some_and(|text| !text.trim().is_empty());
            picked < q.minimum.max(1) && !typed
        })
    }

    pub(super) fn talk_pick(&mut self, heard: &str) -> Task<Msg> {
        let Some(request) = self.request().filter(|_| self.panel == Panel::Thread) else {
            return self.say("There's no question open. Ask me: what's it asking?");
        };
        if request.questions.is_empty() {
            return self.say(CLICK);
        }
        if !self.review_allowed() {
            return self.say("I can't answer that one here. Check it on screen.");
        }
        let Some(at) = self
            .unanswered()
            .or((request.questions.len() == 1).then_some(0))
        else {
            return self
                .say("Those are all answered. Change one on screen, or click Send answers.");
        };
        let question = &request.questions[at];
        let labels: Vec<_> = question.options.iter().map(|o| o.label.as_str()).collect();
        let choice = match spoken::choose(&labels, heard)[..] {
            [only] => &question.options[only],
            [] => return self.say("I couldn't match that. Say option and its number."),
            _ => return self.say("That fits more than one. Say option and its number."),
        };
        let (id, value) = (question.id.clone(), choice.value.clone());
        let mut line = String::new();
        spoken::sentence(&mut line, &format!("Chose {}", choice.label));
        self.tab = Tab::Review;
        self.picker = None;
        // Choosing one of several again would take it back.
        let chosen = self.review.picks.get(&id);
        if !chosen.is_some_and(|picks| picks.contains(&value)) {
            self.select(self.review.epoch, id, value)
        }
        match self.unanswered() {
            Some(next) if next != at => {
                let next = &self.request().expect("checked above").questions[next];
                spoken::sentence(&mut line, "Next question");
                spoken::sentence(&mut line, &self.question_line(next))
            }
            Some(_) => spoken::sentence(&mut line, "It needs another one too"),
            None => spoken::sentence(&mut line, "Click Send answers to send it"),
        }
        self.say(&line)
    }
}
