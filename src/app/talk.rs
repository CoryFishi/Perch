//! Hold a key, speak, and let go. The bar shows and reads out the answer.
use super::*;
use iced::futures::channel::mpsc;
use perch::{
    platform::{
        mic::{self, Recording, Update},
        speech::{self, Speaker, download},
    },
    spoken::{self, Request},
};

/// About a minute of speech before asking whether to go on.
const PART: usize = 900;

#[derive(Default)]
pub enum Stage {
    #[default]
    Idle,
    Listening {
        /// Dropping it stops the microphone.
        input: Recording,
        finishing: bool,
    },
    Thinking,
}

#[derive(Default)]
pub struct Talk {
    pub stage: Stage,
    /// Shown under the bar.
    pub line: String,
    id: u64,
    /// Lines clear themselves, unless a newer one took their place.
    shown: u64,
    /// The voice starts with its first words.
    speaker: Option<Speaker>,
    said: String,
    rest: String,
    /// Read this thread once its messages arrive.
    awaiting: Option<String>,
    /// What "it" means.
    topic: Option<String>,
    /// A reply waiting for "send", exactly as it was read back.
    draft: Option<(String, String)>,
    sending: bool,
    /// Installed in Windows, once the picker has been opened.
    pub voices: Vec<speech::Voice>,
    /// Whether the natural voices are here.
    pub natural: bool,
    pub download: Option<Fetching>,
    pub download_error: String,
}

pub struct Fetching {
    /// Dropping it cancels.
    _handle: download::Download,
    pub percent: u8,
    /// Used once it's here.
    pub voice: String,
}

impl App {
    pub fn listening(&self) -> bool {
        matches!(self.talk.stage, Stage::Listening { .. })
    }
    pub(super) fn talking(&self) -> bool {
        !matches!(self.talk.stage, Stage::Idle)
    }

    pub(super) fn talk_start(&mut self) -> Task<Msg> {
        self.talk_hush();
        if self.talking() {
            return Task::none();
        }
        if !self.voice.idle() {
            return self.show("Finish dictating first.");
        }
        if !self.online {
            return self.say("T3 is offline. Open it to use voice.");
        }
        if speech::natural(&self.settings.speaker).is_some()
            && let Some(speaker) = self.speaker()
        {
            // It loads while the person is still talking.
            speaker.warm()
        }
        let id = self.voice.next_id();
        self.talk.id = id;
        let mut task = Task::none();
        let input = if self.demo {
            Recording::simulated()
        } else {
            let (tx, rx) = mpsc::unbounded();
            task = Task::run(rx, move |update| Msg::TalkHeard(id, update));
            mic::record(t3::microphones, move |update| {
                let _ = tx.unbounded_send(update);
            })
        };
        self.talk.stage = Stage::Listening {
            input,
            finishing: false,
        };
        self.talk.line = "Listening. Let go when you're done.".into();
        self.talk.shown += 1;
        self.dispatch(t3::Action::PrepareVoice);
        task
    }

    /// The key came up.
    pub(super) fn talk_release(&mut self) {
        if let Stage::Listening { input, finishing } = &mut self.talk.stage
            && !*finishing
        {
            input.finish();
            *finishing = true;
            self.talk.line = "One moment…".into();
        }
    }

    pub(super) fn talk_hush(&mut self) {
        self.talk.awaiting = None;
        if let Some(speaker) = &self.talk.speaker {
            speaker.stop()
        }
    }

    pub(super) fn talk_dismiss(&mut self) {
        self.talk_hush();
        self.talk.stage = Stage::Idle;
        self.talk.line.clear();
    }

    pub(super) fn talk_heard(&mut self, id: u64, update: Update) -> Task<Msg> {
        if id != self.talk.id || !self.listening() {
            return Task::none();
        }
        match update {
            Update::Level(_) => Task::none(),
            Update::Done(Ok(audio)) => {
                self.talk.stage = Stage::Thinking;
                self.dispatch(t3::Action::Transcribe(id, audio));
                Task::none()
            }
            Update::Done(Err(reason)) => self.talk_failed(reason),
        }
    }

    pub(super) fn talk_failed(&mut self, reason: &str) -> Task<Msg> {
        self.talk.stage = Stage::Idle;
        self.show(reason)
    }

    /// This repeats while T3 stays closed, so only speak up when it interrupts.
    pub(super) fn talk_offline(&mut self) -> Task<Msg> {
        self.talk.awaiting = None;
        // A lost connection leaves a send unconfirmed.
        let sending = std::mem::take(&mut self.talk.sending);
        if self.talking() || sending {
            self.talk.stage = Stage::Idle;
            return self.say(if sending {
                "T3 disconnected. Check the thread before sending again."
            } else {
                "T3 disconnected. Try again once it's open."
            });
        }
        Task::none()
    }

    /// Takes the transcript if this request asked for it.
    pub(super) fn talk_transcript(
        &mut self,
        id: u64,
        result: &Result<String, String>,
    ) -> Option<Task<Msg>> {
        if id != self.talk.id || !matches!(self.talk.stage, Stage::Thinking) {
            return None;
        }
        self.talk.stage = Stage::Idle;
        Some(match result {
            Ok(text) if text.trim().is_empty() => self.show("I didn't hear any words."),
            Ok(text) => self.obey(text),
            Err(reason) => self.show(reason),
        })
    }

    fn show(&mut self, line: &str) -> Task<Msg> {
        self.talk.line = line.into();
        self.talk.shown += 1;
        let shown = self.talk.shown;
        // Keep it up for about as long as it takes to say.
        let wait = Duration::from_millis((line.chars().count() as u64 * 75).clamp(4_000, 90_000));
        Task::perform(async move { tokio::time::sleep(wait).await }, move |_| {
            Msg::TalkFade(shown)
        })
    }

    pub(super) fn talk_fade(&mut self, shown: u64) {
        if shown == self.talk.shown && !self.talking() {
            self.talk.line.clear()
        }
    }

    fn say(&mut self, text: &str) -> Task<Msg> {
        self.talk.said = text.into();
        self.speak(text);
        self.show(text)
    }

    fn speaker(&mut self) -> Option<&Speaker> {
        if self.demo {
            return None;
        }
        Some(
            self.talk
                .speaker
                .get_or_insert_with(|| Speaker::new(Self::voice_folder())),
        )
    }

    fn speak(&mut self, text: &str) {
        let voice = self.settings.speaker.clone();
        if let Some(speaker) = self.speaker() {
            speaker.say(text, &voice)
        }
    }

    fn voice_folder() -> std::path::PathBuf {
        Settings::folder()
            .unwrap_or_default()
            .join(download::FOLDER)
    }

    /// The name shown in Settings.
    pub fn speaker_name(&self) -> String {
        let id = &self.settings.speaker;
        if id.is_empty() {
            return "Windows default".into();
        }
        if let Some(name) = speech::natural(id) {
            return name.into();
        }
        let known = self.talk.voices.iter().find(|v| v.id == *id);
        known.map_or_else(|| "Windows voice".into(), |v| v.name.clone())
    }

    pub(super) fn load_voices(&mut self) {
        self.talk.download_error.clear();
        if !self.demo {
            self.talk.voices = speech::installed();
            self.talk.natural = download::ready(&Self::voice_folder());
        }
    }

    pub(super) fn choose_speaker(&mut self, id: String) -> Task<Msg> {
        self.talk.download_error.clear();
        if speech::natural(&id).is_none() || self.talk.natural {
            self.talk.download = None;
            self.use_speaker(id);
            return Task::none();
        }
        // The last one picked is used when the download ends.
        if let Some(fetching) = &mut self.talk.download {
            fetching.voice = id;
            return Task::none();
        }
        let (handle, task) = if self.demo {
            (download::Download::simulated(), Task::none())
        } else {
            let (tx, rx) = mpsc::unbounded();
            let handle = download::start(Self::voice_folder(), move |update| {
                let _ = tx.unbounded_send(update);
            });
            (handle, Task::run(rx, Msg::VoiceFiles))
        };
        self.talk.download = Some(Fetching {
            _handle: handle,
            percent: 0,
            voice: id,
        });
        task
    }

    pub(super) fn voice_files(&mut self, update: download::Update) {
        // Nothing more is wanted from a cancelled one.
        let Some(fetching) = &mut self.talk.download else {
            return;
        };
        match update {
            download::Update::Percent(percent) => fetching.percent = percent,
            download::Update::Done(result) => {
                let voice = std::mem::take(&mut fetching.voice);
                self.talk.download = None;
                match result {
                    Ok(()) => {
                        self.talk.natural = true;
                        self.use_speaker(voice)
                    }
                    Err(reason) => self.talk.download_error = reason,
                }
            }
        }
    }

    /// Saves the choice and lets it introduce itself.
    fn use_speaker(&mut self, id: String) {
        self.settings.speaker = id;
        self.save_settings();
        self.speak("This is how I'll read to you. Two threads are waiting.")
    }

    fn title(&self, id: &str) -> String {
        self.list
            .threads
            .get(id)
            .map_or_else(|| "that thread".into(), |t| t.title.clone())
    }

    fn obey(&mut self, heard: &str) -> Task<Msg> {
        let request = spoken::parse(heard);
        match request {
            Request::Waiting | Request::Running | Request::Finished => self.summary(&request),
            Request::Open(query) => match self.pick(&query) {
                Ok(id) => {
                    self.visit(&id);
                    let line = format!("Opened {}.", self.title(&id));
                    self.say(&line)
                }
                Err(reason) => self.say(&reason),
            },
            Request::Read(query) => match self.pick(&query) {
                Ok(id) => {
                    self.visit(&id);
                    self.talk.awaiting = Some(id);
                    if self.detail.is_some() {
                        self.talk_read()
                    } else {
                        self.show("Opening it…")
                    }
                }
                Err(reason) => self.say(&reason),
            },
            Request::More if self.talk.rest.is_empty() => self.say("That was all of it."),
            Request::More => {
                let rest = std::mem::take(&mut self.talk.rest);
                self.say_part(&rest)
            }
            Request::Repeat => {
                let said = self.talk.said.clone();
                if said.is_empty() {
                    self.show("I haven't said anything yet.")
                } else {
                    self.say(&said)
                }
            }
            Request::Reply(text) => self.talk_reply(&text),
            Request::Send => self.talk_send(),
            Request::Cancel => {
                if self.draft_matches() {
                    self.editor = text_editor::Content::new();
                    self.talk.draft = None;
                    self.say("Cancelled.")
                } else {
                    self.show("There's no reply to cancel.")
                }
            }
            Request::Stop => {
                self.talk.line.clear();
                Task::none()
            }
            Request::Close => {
                self.goto(Panel::Compact);
                self.talk.line.clear();
                Task::none()
            }
            Request::NextSong => self.play(sound::Command::Next, "Next song."),
            Request::PreviousSong => self.play(sound::Command::Previous, "Previous song."),
            Request::PauseMusic | Request::PlayMusic => {
                let play = request == Request::PlayMusic;
                match self.audio.track.as_ref().map(|t| t.playing) {
                    None => self.say("Spotify isn't ready. Play something there first."),
                    Some(playing) if playing == play => Task::none(),
                    Some(_) => self.play(
                        sound::Command::PlayPause,
                        if play { "Playing." } else { "Paused." },
                    ),
                }
            }
            Request::Permission => self.say("Permissions need a click, so I can't do that one."),
            Request::Unknown => {
                let line = format!("I heard: {heard} I don't know how to do that yet.");
                self.say(&line)
            }
        }
    }

    // Music answers for itself, so only show these.
    fn play(&mut self, command: sound::Command, line: &str) -> Task<Msg> {
        self.sound_command(command);
        self.show(line)
    }

    fn summary(&mut self, request: &Request) -> Task<Msg> {
        let now = chrono::Utc::now().timestamp_millis();
        let mut rows: Vec<_> = self
            .list
            .threads
            .values()
            .filter(|t| !t.detached && !self.list.snoozed(t, now))
            .filter(|t| match request {
                Request::Waiting => !t.request.is_empty(),
                Request::Running => !t.child && t.state() == "running",
                _ => {
                    !t.child
                        && matches!(t.state(), "completed" | "failed")
                        && now - t.completed < 12 * 60 * 60 * 1000
                }
            })
            .collect();
        rows.sort_by_key(|t| std::cmp::Reverse(t.request_at.max(t.completed).max(t.started)));
        let count = rows.len();
        let names: Vec<_> = rows
            .iter()
            .take(3)
            .map(|t| match t.state() {
                "question" => format!("{} has a question", t.title),
                "approval" => format!("{} needs a permission", t.title),
                "failed" => format!("{} failed", t.title),
                _ => t.title.clone(),
            })
            .collect();
        let first = rows.first().map(|t| t.id.clone());
        let (none, some) = match request {
            Request::Waiting => ("Nothing needs you right now.", "waiting for you"),
            Request::Running => ("Nothing is running.", "running"),
            _ => ("Nothing finished in the last twelve hours.", "finished"),
        };
        let Some(first) = first else {
            return self.say(none);
        };
        // "Open it" means the one just named first.
        self.talk.topic = Some(first);
        let threads = if count == 1 { "thread" } else { "threads" };
        let mut line = format!("{count} {threads} {some}. {}.", names.join(". "));
        if count > names.len() {
            line.push_str(&format!(" And {} more.", count - names.len()));
        }
        self.say(&line)
    }

    fn pick(&self, query: &str) -> Result<String, String> {
        if query.is_empty() {
            let known = |id: &String| self.list.threads.get(id).is_some_and(|t| !t.detached);
            if let Some(id) = self.talk.topic.clone().filter(known) {
                return Ok(id);
            }
            if self.panel == Panel::Thread && known(&self.current) {
                return Ok(self.current.clone());
            }
        }
        spoken::find(&self.list, query)
            .map(|t| t.id.clone())
            .ok_or_else(|| format!("I couldn't find a thread about {query}."))
    }

    fn visit(&mut self, id: &str) {
        self.talk.topic = Some(id.into());
        if self.panel != Panel::Thread || self.current != id {
            self.open(id.into());
        }
    }

    /// Reads the thread that was asked for, once it is here.
    pub(super) fn talk_read(&mut self) -> Task<Msg> {
        let Some(detail) = self
            .detail
            .clone()
            .filter(|d| self.talk.awaiting.as_ref() == Some(&d.id))
        else {
            return Task::none();
        };
        self.talk.awaiting = None;
        let reply = detail
            .messages
            .iter()
            .rev()
            .find(|m| m.who == "assistant" && !m.text.trim().is_empty());
        let mut text = match reply {
            None => "There's no reply yet.".to_owned(),
            Some(m) if m.streaming => {
                format!("It's still writing. So far: {}", spoken::prose(&m.body))
            }
            Some(m) => spoken::prose(&m.body),
        };
        match self.row().map(t3::Thread::state) {
            Some("question") => text.push_str(" It also has a question for you on screen."),
            Some("approval") => text.push_str(" It also needs a permission. Review it on screen."),
            _ => {}
        }
        self.say_part(&text)
    }

    pub(super) fn talk_unread(&mut self, id: &str) -> Task<Msg> {
        if self.talk.awaiting.as_deref() != Some(id) {
            return Task::none();
        }
        self.talk.awaiting = None;
        self.say("I couldn't load that thread.")
    }

    fn say_part(&mut self, text: &str) -> Task<Msg> {
        let (part, rest) = spoken::split(text, PART);
        self.talk.rest = rest.into();
        if rest.is_empty() {
            self.say(part)
        } else {
            self.say(&format!("{part} There's more. Say keep going to hear it."))
        }
    }

    fn draft_matches(&self) -> bool {
        self.talk.draft.as_ref().is_some_and(|(id, text)| {
            self.panel == Panel::Thread
                && self.current == *id
                && self.reply.as_ref() == Some(id)
                && self.files.is_empty()
                && self.editor.text().trim() == text
        })
    }

    fn talk_reply(&mut self, text: &str) -> Task<Msg> {
        let text = text.trim();
        if text.is_empty() {
            return self.say("Say reply, then your message.");
        }
        let id = match self.pick("") {
            Ok(id) if self.talk.topic.is_some() || self.panel == Panel::Thread => id,
            _ => return self.say("Open a thread first."),
        };
        self.visit(&id);
        self.tab = Tab::Chat;
        self.initial_tab = false;
        self.picker = None;
        let title = self.title(&id);
        if !self.composing() {
            return self.say(&format!("{title} can't take replies here. Open it in T3."));
        }
        if !self.draft_is_empty() && !self.draft_matches() {
            return self.say(&format!(
                "{title} already has a draft. Send or clear it first."
            ));
        }
        self.editor = text_editor::Content::with_text(text);
        self.talk.draft = Some((id, text.into()));
        self.say(&format!("Reply to {title}: {text} Say send or cancel."))
    }

    fn talk_send(&mut self) -> Task<Msg> {
        if self.talk.draft.is_none() {
            return self.say("There's no reply to send.");
        }
        // Only the words that were read back, to the thread that was named.
        if !self.draft_matches() {
            self.talk.draft = None;
            return self.say("That draft changed, so I didn't send it.");
        }
        let how = match self.row() {
            Some(row) if row.busy() && row.active_run.is_empty() => {
                return self.say("The thread is still starting. Try again in a moment.");
            }
            Some(row) if row.busy() => t3::Delivery::Queue(row.active_run.clone()),
            _ => t3::Delivery::Send,
        };
        if self.waiting {
            return self.say("Something else is still sending. Try again in a moment.");
        }
        let queued = matches!(how, t3::Delivery::Queue(_));
        self.tab = Tab::Chat;
        self.picker = None;
        self.send(how);
        if !self.waiting {
            return self.say("I couldn't send that. Check the thread.");
        }
        self.talk.draft = None;
        self.talk.sending = true;
        self.show(if queued { "Queueing…" } else { "Sending…" })
    }

    pub(super) fn talk_sent(&mut self, ok: bool) -> Task<Msg> {
        if !std::mem::take(&mut self.talk.sending) {
            return Task::none();
        }
        self.say(if ok {
            "Sent."
        } else {
            "That may not have been sent. Check the thread."
        })
    }
}
