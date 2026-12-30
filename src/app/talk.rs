//! Hold a key, speak, and let go. The bar shows and reads out the answer.
use super::*;
use iced::futures::channel::mpsc;
use perch::{
    platform::{
        mic::{self, Recording, Update},
        speech::{self, Speaker, download},
    },
    spoken::{self, Place, Request, assist},
};
use std::{collections::VecDeque, time::Instant};

mod audio;
mod compose;
mod questions;
use compose::{Draft, Sending};

/// About a minute of speech before asking whether to go on.
const PART: usize = 900;
/// The first few sentences.
const START: usize = 250;
const CLICK: &str = "Permissions need a click, so I can't do that one.";
const HELP: &str = "Try “What needs me?”, “Read it”, “Open settings” or “Skip this song”. \
Say “Reply” and your message, or “New thread” and what it should do. \
After I read it back, say “Send it” or “Cancel”.";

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
    Checking(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Want {
    Reply,
    Question,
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
    /// What is being read aloud, by number.
    pub(super) reading: Option<u64>,
    readings: u64,
    /// Spotify was asked to wait.
    hushing: bool,
    /// Recent matches, never the answers. Thread and audio state can change.
    matches: VecDeque<(String, Request)>,
    said: String,
    rest: String,
    /// Read this from the thread once it arrives.
    awaiting: Option<(String, Want)>,
    /// What "it" means.
    topic: Option<String>,
    pub(super) draft: Option<Draft>,
    sending: Option<Sending>,
    change: Option<audio::Change>,
    changes: u64,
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

impl Talk {
    /// What "it" means from here on.
    pub(super) fn about(&mut self, id: &str) {
        self.topic = Some(id.into())
    }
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
        if matches!(self.talk.stage, Stage::Checking(_)) {
            // A fresh recording takes precedence over a slow model.
            self.talk.stage = Stage::Idle;
        } else if self.talking() {
            return Task::none();
        }
        if !self.voice.idle() {
            return self.show("Finish dictating first.");
        }
        if !self.online {
            return self.say("T3 is offline. Open it to use voice.");
        }
        self.talk.change = None;
        if self.settings.aloud != Aloud::Off
            && speech::natural(&self.settings.speaker).is_some()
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
        self.sound_command(sound::Command::Look);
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
        self.talk.reading = None;
        if let Some(speaker) = &self.talk.speaker {
            speaker.stop()
        }
    }

    pub(super) fn talk_dismiss(&mut self) {
        self.talk_hush();
        self.talk.stage = Stage::Idle;
        self.talk.line.clear();
    }

    pub(super) fn stop_assistance(&mut self) {
        self.talk.matches.clear();
        if !self.settings.talk || matches!(self.talk.stage, Stage::Checking(_)) {
            self.talk_dismiss()
        }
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
        let sending = self.talk.sending.take().is_some();
        if self.talking() || sending {
            self.talk.stage = Stage::Idle;
            return self.say(if sending {
                "T3 disconnected. Check whether that was sent before trying again."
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
            Ok(text) => self.talk_command(text),
            Err(reason) => self.show(reason),
        })
    }

    fn talk_command(&mut self, heard: &str) -> Task<Msg> {
        let request = spoken::parse(heard);
        if request == Request::Unknown
            && self.settings.talk
            && self.settings.voice_assist
            && self.talk.draft.is_none()
            && self.online
            && self.t3.is_some()
            && assist::eligible(heard)
        {
            let phrase = heard.trim_end_matches(['?', '.', '!']);
            if let Some((_, matched)) = self.talk.matches.iter().find(|(saved, _)| {
                saved
                    .trim_end_matches(['?', '.', '!'])
                    .eq_ignore_ascii_case(phrase)
            }) {
                return self.obey(matched.clone(), heard);
            }
            self.dispatch(t3::Action::Interpret(self.talk.id, heard.into()));
            if self.online {
                self.talk.stage = Stage::Checking(heard.into());
                self.talk.line = format!("Checking with T3… {heard}");
                return Task::none();
            }
        }
        self.obey(request, heard)
    }

    pub(super) fn talk_interpretation(
        &mut self,
        id: u64,
        answer: Result<String, String>,
    ) -> Task<Msg> {
        if id != self.talk.id {
            return Task::none();
        }
        let Stage::Checking(heard) = &mut self.talk.stage else {
            return Task::none();
        };
        let heard = std::mem::take(heard);
        self.talk.stage = Stage::Idle;
        let Ok(answer) = answer else {
            return self.say(&format!("T3 couldn't check “{heard}”. Try saying “Help”."));
        };
        let request = assist::interpret(&answer);
        if request != Request::Unknown {
            self.talk
                .matches
                .push_front((heard.clone(), request.clone()));
            self.talk.matches.truncate(16);
        }
        self.obey(request, &heard)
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
        let shown = self.show(text);
        if self.settings.aloud == Aloud::Off {
            return shown;
        }
        let Some(done) = self.speak(text) else {
            return shown;
        };
        self.talk.readings += 1;
        let turn = self.talk.readings;
        self.talk.reading = Some(turn);
        // It's dropped rather than sent, which ends the wait too.
        Task::batch([shown, Task::perform(done, move |_| Msg::TalkRead(turn))])
    }

    /// Keeps Spotify paused from the first word to the end of the answer.
    pub(super) fn hush_music(&mut self) {
        let talk = &self.talk;
        // An answer is on its way. The line fades if it never comes.
        let coming = !talk.line.is_empty()
            && (talk.awaiting.is_some() || talk.sending.is_some() || talk.change.is_some());
        let hush = self.settings.hush_music && (self.talking() || talk.reading.is_some() || coming);
        if hush != talk.hushing {
            self.talk.hushing = hush;
            self.sound_command(sound::Command::Hush(hush))
        }
    }

    pub(super) fn talk_done(&mut self, turn: u64) {
        self.talk.reading.take_if(|now| *now == turn);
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

    /// The result resolves when it ends.
    fn speak(&mut self, text: &str) -> Option<tokio::sync::oneshot::Receiver<()>> {
        let reading = speech::Reading {
            voice: self.settings.speaker.clone(),
            rate: self.settings.pace.rate(),
        };
        self.speaker().map(|speaker| speaker.say(text, reading))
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
        self.speak("This is how I'll read to you. Two threads are waiting.");
    }

    pub(super) fn choose_pace(&mut self, pace: Pace) {
        self.settings.pace = pace;
        self.save_settings();
        self.speak("This is how fast I'll read to you.");
    }

    pub(super) fn choose_aloud(&mut self, aloud: Aloud) {
        self.settings.aloud = aloud;
        self.save_settings();
        if aloud == Aloud::Off {
            self.talk_hush()
        }
    }

    fn title(&self, id: &str) -> String {
        self.list
            .threads
            .get(id)
            .map_or_else(|| "that thread".into(), |t| t.title.clone())
    }

    fn obey(&mut self, request: Request, heard: &str) -> Task<Msg> {
        match request {
            Request::Waiting | Request::Running | Request::Finished | Request::Failed => {
                self.summary(&request)
            }
            Request::Open(query) => match self.pick(&query) {
                Ok(id) => {
                    self.visit(&id);
                    let line = format!("Opened {}.", self.title(&id));
                    self.say(&line)
                }
                Err(reason) => self.say(&reason),
            },
            Request::Read(query) => match self.pick(&query) {
                Ok(id) => self.fetch(&id, Want::Reply),
                Err(reason) => self.say(&reason),
            },
            Request::Asking(query) => self.talk_asking(&query),
            Request::Pick(choice) => self.talk_pick(&choice),
            Request::Show(place) => self.talk_show(place),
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
            Request::Reply { to, text } => self.talk_reply(to.as_deref(), &text),
            Request::Start { rest, direct } => self.talk_new(&rest, direct),
            Request::Send => self.talk_send(),
            Request::Yes => self.talk_yes(),
            Request::Cancel => self.talk_cancel(),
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
            Request::PauseMusic => self.talk_music(false),
            Request::PlayMusic => self.talk_music(true),
            Request::Song => self.talk_song(),
            Request::Shuffle(on) => self.talk_shuffle(on),
            Request::Volume { music, level } => self.talk_volume(music, level),
            Request::Mute(want) => self.talk_mute(want),
            Request::Output(name) => self.talk_output(&name),
            Request::Help => self.say(HELP),
            Request::Permission => self.say(CLICK),
            Request::Unknown => self.say(&format!("I heard “{heard}”. Say “Help” for examples.")),
        }
    }

    fn talk_show(&mut self, place: Place) -> Task<Msg> {
        self.talk.line.clear();
        self.nav(match place {
            Place::Threads => Panel::Threads,
            Place::Scratch => Panel::Scratch,
            Place::Sound => Panel::Mixer,
            Place::Music => Panel::Music,
            Place::Settings => Panel::Settings,
            Place::Spotify => return self.play(sound::Command::OpenSpotify, "Opening Spotify…"),
        })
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
                        && (t.state() == "failed"
                            || *request == Request::Finished && t.state() == "completed")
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
                "failed" if *request == Request::Finished => format!("{} failed", t.title),
                _ => t.title.clone(),
            })
            .collect();
        let first = rows.first().map(|t| t.id.clone());
        let (none, some) = match request {
            Request::Waiting => ("Nothing needs you right now.", "waiting for you"),
            Request::Running => ("Nothing is running.", "running"),
            Request::Failed => ("Nothing failed in the last twelve hours.", "failed"),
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
        self.talk.about(id);
        if self.panel != Panel::Thread || self.current != id {
            self.open(id.into());
        }
    }

    /// Opens a thread and reads this from it once it is here.
    fn fetch(&mut self, id: &str, want: Want) -> Task<Msg> {
        self.visit(id);
        self.talk.awaiting = Some((id.into(), want));
        if self.detail.is_some() {
            self.talk_read()
        } else {
            self.show("Opening it…")
        }
    }

    pub(super) fn talk_read(&mut self) -> Task<Msg> {
        let Some(detail) = self.detail.clone() else {
            return Task::none();
        };
        match self.talk.awaiting.take_if(|(id, _)| *id == detail.id) {
            None => return Task::none(),
            Some((_, Want::Question)) => return self.talk_question(),
            Some((_, Want::Reply)) => {}
        }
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
            Some("question") => text.push_str(" It also has a question. Ask me: what's it asking?"),
            Some("approval") => text.push_str(" It also needs a permission. Review it on screen."),
            _ => {}
        }
        self.say_part(&text)
    }

    pub(super) fn talk_unread(&mut self, id: &str) -> Task<Msg> {
        if self.talk.awaiting.take_if(|(it, _)| it == id).is_none() {
            return Task::none();
        }
        self.say("I couldn't load that thread.")
    }

    fn say_part(&mut self, text: &str) -> Task<Msg> {
        let limit = match self.settings.aloud {
            Aloud::Full => PART,
            Aloud::Start => START,
            Aloud::Off => usize::MAX,
        };
        let (part, rest) = spoken::split(text, limit);
        self.talk.rest = rest.into();
        if rest.is_empty() {
            self.say(part)
        } else {
            self.say(&format!("{part} There's more. Say keep going to hear it."))
        }
    }
}
