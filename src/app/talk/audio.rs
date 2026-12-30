//! Spotify, volume, the microphone and outputs by voice.
use super::*;
use perch::spoken::Level;

/// Said once Windows reports it, since a mute that failed matters.
pub struct Change {
    want: Wanted,
    request: u64,
}

enum Wanted {
    Muted(bool),
    Output(String),
}

const NO_SPOTIFY: &str = "Spotify isn't ready. Play something there first.";

impl App {
    // Music answers for itself, so only show these.
    pub(super) fn play(&mut self, command: sound::Command, line: &str) -> Task<Msg> {
        self.audio_error.clear();
        self.sound_command(command);
        self.show(line)
    }

    pub(super) fn talk_music(&mut self, play: bool) -> Task<Msg> {
        match self.audio.track.as_ref().map(|t| t.playing) {
            None => self.say(NO_SPOTIFY),
            // It only waits for this to end.
            Some(_) if self.audio.hushed && play => self.show("Playing."),
            Some(_) if self.audio.hushed => self.play(sound::Command::StayPaused, "Paused."),
            Some(playing) if playing == play => self.show(if play {
                "It's already playing."
            } else {
                "It's already paused."
            }),
            Some(_) => self.play(
                sound::Command::PlayPause,
                if play { "Playing." } else { "Paused." },
            ),
        }
    }

    pub(super) fn talk_song(&mut self) -> Task<Msg> {
        let Some(track) = &self.audio.track else {
            return self.say(NO_SPOTIFY);
        };
        let state = if track.playing || self.audio.hushed {
            "This is"
        } else {
            "Paused on"
        };
        let by = if track.artist.is_empty() {
            String::new()
        } else {
            format!(" by {}", track.artist)
        };
        let line = format!("{state} {}{by}.", track.title);
        self.say(&line)
    }

    pub(super) fn talk_shuffle(&mut self, on: bool) -> Task<Msg> {
        let line = if on { "Shuffle on." } else { "Shuffle off." };
        match self.audio.track.as_ref().map(|t| t.shuffle) {
            None => self.say(NO_SPOTIFY),
            Some(None) => self.say("Spotify won't change shuffle right now."),
            Some(Some(now)) if now == on => self.show(line),
            Some(_) => self.play(sound::Command::Shuffle(on), line),
        }
    }

    pub(super) fn talk_volume(&mut self, music: bool, level: Level) -> Task<Msg> {
        let (name, now) = if music {
            let spotify = self.audio.spotify_volume();
            ("Spotify", spotify.map(|app| app.level))
        } else {
            ("Volume", self.audio.master)
        };
        let Some(now) = now else {
            return self.say(if music {
                "Spotify isn't making any sound yet."
            } else {
                "I can't change this output's volume."
            });
        };
        let to = match level {
            Level::Ask => return self.say(&format!("{name} is at {now}.")),
            Level::To(level) => level,
            Level::By(step) => now.saturating_add_signed(step).min(100),
        };
        let command = if music {
            let app = self.audio.spotify_volume();
            app.map(|app| sound::Command::SetApp(app.id.clone(), to))
        } else {
            self.audio.set_master(to)
        };
        match command {
            Some(command) => self.play(command, &format!("{name} {to}.")),
            None => self.say("I can't change this output's volume."),
        }
    }

    pub(super) fn talk_mute(&mut self, want: Option<bool>) -> Task<Msg> {
        let Some(muted) = self.audio.mic_muted else {
            return self.say("I can't find a microphone.");
        };
        let state = if muted {
            "Your microphone is muted."
        } else {
            "Your microphone is on."
        };
        let command = self.audio.toggle_mic();
        match (want, command) {
            (Some(want), Some(command)) if want != muted => {
                let line = if want { "Muting…" } else { "Unmuting…" };
                self.change(Wanted::Muted(want), command, line)
            }
            _ => self.say(state),
        }
    }

    pub(super) fn talk_output(&mut self, query: &str) -> Task<Msg> {
        let outputs = &self.audio.outputs;
        if query.is_empty() {
            let line = match outputs.iter().find(|o| o.selected) {
                Some(output) => format!("Sound plays through {}.", output.name),
                None => "I can't find an output.".into(),
            };
            return self.say(&line);
        }
        let names: Vec<_> = outputs.iter().map(|o| o.name.as_str()).collect();
        let found = spoken::output(&names, query);
        let line = match found[..] {
            [] => format!("I couldn't find an output called {query}."),
            [only] if outputs[only].selected => {
                format!("Sound already plays through {}.", names[only])
            }
            [only] => {
                let id = outputs[only].id.clone();
                let command = sound::Command::SelectOutput(id.clone());
                return self.change(Wanted::Output(id), command, "Switching…");
            }
            [one, two, ..] => format!("That could be {} or {}.", names[one], names[two]),
        };
        self.say(&line)
    }

    fn change(&mut self, want: Wanted, command: sound::Command, line: &str) -> Task<Msg> {
        self.talk.changes += 1;
        let request = self.talk.changes;
        self.talk.change = Some(Change { want, request });
        let shown = self.play(command, line);
        let wait = async { tokio::time::sleep(Duration::from_secs(3)).await };
        Task::batch([
            shown,
            Task::perform(wait, move |_| Msg::TalkUnsure(request)),
        ])
    }

    /// Windows reported something new.
    pub(in crate::app) fn talk_confirmed(&mut self) -> Task<Msg> {
        let line = match self.talk.change.as_ref().map(|c| &c.want) {
            Some(Wanted::Muted(want)) if self.audio.mic_muted == Some(*want) => {
                if *want {
                    "Muted. Unmute it in Sound before you talk to me again.".to_owned()
                } else {
                    "Your microphone is on.".to_owned()
                }
            }
            Some(Wanted::Output(id)) if self.audio.output_id.as_ref() == Some(id) => {
                let output = self.audio.outputs.iter().find(|o| o.id == *id);
                let name = output.map_or("the new output", |o| o.name.as_str());
                format!("Sound plays through {name}.")
            }
            _ => return Task::none(),
        };
        self.talk.change = None;
        self.say(&line)
    }

    pub(in crate::app) fn talk_unsure(&mut self, request: u64) -> Task<Msg> {
        if self
            .talk
            .change
            .as_ref()
            .is_none_or(|c| c.request != request)
        {
            return Task::none();
        }
        self.talk.change = None;
        self.say("I couldn't confirm that. Check it in Sound.")
    }
}
