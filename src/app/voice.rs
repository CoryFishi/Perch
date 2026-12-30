use super::*;
use iced::futures::channel::mpsc;
use perch::platform::mic::{self, Recording, Update};
use std::time::Instant;

/// Bars in the level display.
pub const BARS: usize = 34;

#[derive(Debug, Default)]
pub enum Stage {
    #[default]
    Idle,
    Recording {
        /// Dropping it stops the microphone.
        input: Recording,
        since: Instant,
        levels: Vec<f32>,
        finishing: bool,
    },
    Transcribing(Arc<Vec<u8>>),
    /// The speech is kept so it doesn't have to be repeated.
    Failed(Arc<Vec<u8>>),
}

/// One dictation at a time, tied to the draft that started it.
#[derive(Default)]
pub struct Voice {
    pub stage: Stage,
    id: u64,
    key: Option<DraftKey>,
}

impl Voice {
    pub fn idle(&self) -> bool {
        matches!(self.stage, Stage::Idle)
    }
    /// Transcripts are matched to what asked for them.
    pub(super) fn next_id(&mut self) -> u64 {
        self.id += 1;
        self.id
    }
}

impl App {
    /// The current dictation, if it belongs to the draft on screen.
    pub fn dictation(&self) -> Option<&Stage> {
        let here = self.voice.key.clone().map(|k| self.current_key(k));
        (!matches!(self.voice.stage, Stage::Idle) && here == Some(self.draft_key()))
            .then_some(&self.voice.stage)
    }
    pub fn recording(&self) -> bool {
        matches!(self.voice.stage, Stage::Recording { .. })
    }
    /// Why the microphone button is off, if so.
    pub fn voice_blocked(&self) -> Option<&'static str> {
        if !self.online {
            Some("Open T3 to dictate")
        } else if !self.voice.idle() || self.talking() {
            Some("Still working on another recording")
        } else {
            None
        }
    }

    pub(super) fn dictate(&mut self) -> Task<Msg> {
        if self.voice_blocked().is_some() || !self.composing() {
            return Task::none();
        }
        self.error.clear();
        self.voice.id += 1;
        self.voice.key = Some(self.draft_key());
        let id = self.voice.id;
        let mut task = Task::none();
        let input = if self.demo {
            Recording::simulated()
        } else {
            let (tx, rx) = mpsc::unbounded();
            task = Task::run(rx, move |update| Msg::Heard(id, update));
            mic::record(t3::microphones, move |update| {
                let _ = tx.unbounded_send(update);
            })
        };
        self.voice.stage = Stage::Recording {
            input,
            since: Instant::now(),
            levels: Vec::new(),
            finishing: false,
        };
        self.dispatch(t3::Action::PrepareVoice);
        task
    }

    pub(super) fn finish_dictation(&mut self) {
        if let Stage::Recording {
            input, finishing, ..
        } = &mut self.voice.stage
        {
            input.finish();
            *finishing = true;
            if self.demo {
                self.transcribe(Arc::default());
            }
        }
    }

    pub(super) fn drop_dictation(&mut self) {
        self.voice.stage = Stage::Idle;
        self.voice.key = None;
    }

    pub(super) fn heard(&mut self, id: u64, update: Update) {
        if id != self.voice.id {
            return;
        }
        let Stage::Recording { levels, .. } = &mut self.voice.stage else {
            return;
        };
        match update {
            Update::Level(level) => {
                if levels.len() == BARS {
                    levels.remove(0);
                }
                levels.push(level);
            }
            Update::Done(Ok(audio)) => self.transcribe(audio),
            Update::Done(Err(reason)) => {
                self.drop_dictation();
                self.error = reason.into();
            }
        }
    }

    fn transcribe(&mut self, audio: Arc<Vec<u8>>) {
        self.voice.stage = Stage::Transcribing(audio.clone());
        self.dispatch(t3::Action::Transcribe(self.voice.id, audio));
    }

    pub(super) fn retry_dictation(&mut self) {
        if let Stage::Failed(audio) = &self.voice.stage {
            let audio = audio.clone();
            self.error.clear();
            // A late answer to the first attempt must not count as this one.
            self.voice.id += 1;
            self.transcribe(audio);
        }
    }

    pub(super) fn voice_ready(&mut self, result: Result<(), String>) {
        if let Err(reason) = result
            && self.recording()
        {
            self.drop_dictation();
            self.error = reason;
        }
    }

    pub(super) fn transcribed(&mut self, id: u64, result: Result<String, String>) -> Task<Msg> {
        let Stage::Transcribing(audio) = &self.voice.stage else {
            return Task::none();
        };
        if id != self.voice.id {
            return Task::none();
        }
        let speech = match result {
            Ok(speech) => speech,
            Err(reason) => {
                self.voice.stage = Stage::Failed(audio.clone());
                self.error = reason;
                return Task::none();
            }
        };
        let key = self.voice.key.take();
        self.drop_dictation();
        if speech.is_empty() {
            self.error = "T3 heard no words in that recording.".into();
            return Task::none();
        }
        let Some(key) = key.map(|k| self.current_key(k)) else {
            return Task::none();
        };
        if key == self.draft_key() {
            insert(&mut self.editor, &speech);
            self.claim_environment();
            if self.composing() {
                return Self::focus_editor();
            }
        } else {
            insert(&mut self.drafts.entry(key).or_default().editor, &speech);
        }
        Task::none()
    }

    /// Follows the prompt when it moves to another project.
    pub(super) fn move_dictation(&mut self, from: &DraftKey, to: &DraftKey) {
        if let Some(key) = self.voice.key.take() {
            let key = self.current_key(key);
            self.voice.key = Some(if key == *from { to.clone() } else { key });
        }
    }
}

/// Types at the cursor, apart from the words around it.
fn insert(editor: &mut text_editor::Content, speech: &str) {
    let cursor = editor.cursor();
    let (start, end) = match cursor.selection {
        Some(s) if (s.line, s.column) < (cursor.position.line, cursor.position.column) => {
            (s, cursor.position)
        }
        Some(s) => (cursor.position, s),
        None => (cursor.position, cursor.position),
    };
    let before = editor
        .line(start.line)
        .and_then(|l| l.text.get(..start.column)?.chars().next_back());
    let after = editor
        .line(end.line)
        .and_then(|l| l.text.get(end.column..)?.chars().next());
    let gap = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    let opening = matches!(before, Some('(' | '[' | '"' | '“' | '/'));
    let mut typed = String::new();
    if gap(before) && !opening {
        typed.push(' ');
    }
    typed.push_str(speech);
    if after.is_some_and(char::is_alphanumeric) {
        typed.push(' ');
    }
    editor.perform(text_editor::Action::Edit(text_editor::Edit::Paste(
        Arc::new(typed),
    )));
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor::{Action, Content, Cursor, Motion, Position};

    #[test]
    fn dictated_words_are_spaced_from_the_text_around_them() {
        let after = |text: &str, moves: &[Motion]| {
            let mut editor = Content::with_text(text);
            for m in moves {
                editor.perform(Action::Move(*m));
            }
            insert(&mut editor, "Hello there.");
            editor.text()
        };
        assert_eq!(after("", &[]), "Hello there.");
        assert_eq!(after("Well,", &[Motion::End]), "Well, Hello there.");
        assert_eq!(after("Well, ", &[Motion::End]), "Well, Hello there.");
        assert_eq!(after("(", &[Motion::End]), "(Hello there.");
        assert_eq!(after("next", &[]), "Hello there. next");
        assert_eq!(
            after("one\ntwo", &[Motion::Down, Motion::End]),
            "one\ntwo Hello there."
        );
        // Dictating over a selection replaces it.
        let mut editor = Content::with_text("say this now");
        editor.move_to(Cursor {
            position: Position { line: 0, column: 4 },
            selection: Some(Position { line: 0, column: 8 }),
        });
        insert(&mut editor, "that");
        assert_eq!(editor.text(), "say that now");
    }
}
