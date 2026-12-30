//! Pauses Spotify while someone talks to Perch and while Perch answers.
use std::time::{Duration, Instant};

/// Spotify can report its old state for a moment after a change.
const SETTLE: Duration = Duration::from_secs(2);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Whatever Spotify is doing isn't this one's work.
    #[default]
    Free,
    Pausing(Instant),
    Held,
    Resuming(Instant),
}

#[derive(Default)]
pub(super) struct Hush {
    on: bool,
    /// Music still has to be looked at since it was turned on.
    fresh: bool,
    state: State,
}

impl Hush {
    pub(super) fn set(&mut self, on: bool) {
        self.fresh = on && (self.fresh || !self.on);
        self.on = on;
    }

    /// Whether there is anything left to watch.
    pub(super) fn active(&self) -> bool {
        self.on || self.state != State::Free
    }

    /// Music is paused only for the voice and comes back after it.
    pub(super) fn holding(&self) -> bool {
        matches!(self.state, State::Pausing(_) | State::Held)
    }

    /// Someone else wants it paused, so it stays paused.
    pub(super) fn give(&mut self) {
        self.state = State::Free
    }

    /// A call is about to pause or play it. True if passing the pause on
    /// is enough: to the call when it starts, or back when it ends.
    pub(super) fn trade(&mut self, play: bool) -> bool {
        let enough = if play { self.on } else { self.holding() };
        if enough {
            self.state = if play { State::Held } else { State::Free }
        }
        enough
    }

    /// `set` pauses or plays.
    pub(super) fn step(
        &mut self,
        playing: Option<bool>,
        now: Instant,
        mut set: impl FnMut(bool) -> bool,
    ) {
        let settled = |since: Instant| now.duration_since(since) >= SETTLE;
        self.state = match (self.state, playing) {
            (State::Pausing(_), Some(false)) => State::Held,
            // Playing again is the listener's choice.
            (State::Held, Some(true)) | (State::Resuming(_), Some(true)) => State::Free,
            (State::Pausing(since) | State::Resuming(since), _) if settled(since) => State::Free,
            (state, _) => state,
        };
        match self.state {
            State::Free if self.fresh => {
                self.fresh = false;
                // Music started later is the listener's choice too.
                if playing == Some(true) && set(false) {
                    self.state = State::Pausing(now)
                }
            }
            State::Held if !self.on => {
                set(true);
                self.state = State::Resuming(now)
            }
            State::Held | State::Pausing(_) => self.fresh = false,
            State::Free | State::Resuming(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spotify, with changes that show only after `lag` steps.
    struct Music {
        hush: Hush,
        now: Instant,
        shown: bool,
        coming: Option<(u32, bool)>,
        lag: u32,
        commands: Vec<bool>,
    }
    impl Music {
        fn new(playing: bool, lag: u32) -> Self {
            Self {
                hush: Hush::default(),
                now: Instant::now(),
                shown: playing,
                coming: None,
                lag,
                commands: vec![],
            }
        }
        fn run(&mut self, on: bool, steps: u32) {
            self.hush.set(on);
            for _ in 0..steps {
                if let Some((left, playing)) = self.coming {
                    if left == 0 {
                        self.shown = playing;
                        self.coming = None
                    } else {
                        self.coming = Some((left - 1, playing))
                    }
                }
                let (coming, commands, lag) = (&mut self.coming, &mut self.commands, self.lag);
                self.hush.step(Some(self.shown), self.now, |play| {
                    commands.push(play);
                    *coming = Some((lag, play));
                    true
                });
                self.now += Duration::from_millis(200)
            }
        }
    }

    #[test]
    fn music_pauses_for_the_voice_and_comes_back() {
        for lag in 0..4 {
            let mut music = Music::new(true, lag);
            music.run(true, 20);
            assert!(!music.shown && music.hush.holding());
            music.run(false, 10);
            assert_eq!(music.commands, [false, true]);
            assert!(music.shown && !music.hush.active());
        }
    }

    #[test]
    fn a_tap_shorter_than_spotify_takes_still_brings_it_back() {
        let mut music = Music::new(true, 3);
        music.run(true, 1);
        music.run(false, 12);
        assert_eq!(music.commands, [false, true]);
        assert!(music.shown);
    }

    #[test]
    fn talking_again_at_once_pauses_again() {
        let mut music = Music::new(true, 3);
        music.run(true, 6);
        music.run(false, 1);
        music.run(true, 12);
        assert!(!music.shown && music.hush.holding());
        music.run(false, 12);
        assert_eq!(music.commands, [false, true, false, true]);
        assert!(music.shown);
    }

    #[test]
    fn paused_music_stays_paused() {
        let mut music = Music::new(false, 0);
        music.run(true, 5);
        music.run(false, 5);
        assert!(music.commands.is_empty());
    }

    #[test]
    fn the_listener_can_play_or_keep_it_paused() {
        let mut music = Music::new(true, 0);
        music.run(true, 5);
        music.shown = true;
        music.run(true, 5);
        assert_eq!(music.commands, [false], "It isn't paused twice");
        music.run(false, 5);
        assert!(music.shown);

        let mut music = Music::new(true, 0);
        music.run(true, 5);
        music.hush.give();
        music.run(false, 5);
        assert_eq!(music.commands, [false]);
        assert!(!music.shown);
    }

    #[test]
    fn a_call_and_the_voice_hand_the_pause_over() {
        // The call starts during the voice and keeps it paused.
        let mut music = Music::new(true, 0);
        assert!(!music.hush.trade(false), "Nobody is talking");
        music.run(true, 5);
        assert!(music.hush.trade(false));
        music.run(false, 5);
        assert_eq!(music.commands, [false]);
        // The call ends during the voice, which plays it afterward.
        assert!(!music.hush.trade(true), "Nobody is talking");
        music.run(true, 5);
        assert!(music.hush.trade(true));
        music.run(false, 5);
        assert_eq!(music.commands, [false, true]);
        assert!(music.shown);
    }

    #[test]
    fn a_missing_spotify_is_forgotten() {
        let mut hush = Hush::default();
        let now = Instant::now();
        hush.set(true);
        hush.step(Some(true), now, |_| true);
        hush.set(false);
        hush.step(None, now + SETTLE, |_| false);
        assert!(!hush.active());
    }
}
