//! Tells when Teams or Discord is on a call, and quiets Spotify until it ends.
//! An app counts while it has a running microphone session in Windows. Listing
//! the sessions opens no microphone.
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::core::Owned;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

/// A short microphone check is not a call.
const START: Duration = Duration::from_secs(1);
/// Changing headsets can release the microphone for a moment.
const END: Duration = Duration::from_secs(3);
/// Percent of the volume Spotify had before a Discord call.
const LOWERED: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallApp {
    Teams,
    Discord,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Calls {
    pub teams: bool,
    pub discord: bool,
}

impl Calls {
    /// From the processes that are recording, by ID and path.
    pub(super) fn from_recorders(recorders: &[(u32, String)]) -> Self {
        let mut calls = Self::default();
        let mut tree = None;
        for (id, path) in recorders {
            match call_app(path) {
                Some(CallApp::Teams) => calls.teams = true,
                Some(CallApp::Discord) => calls.discord = true,
                // Teams can record through a web view it started.
                None if file_name(path) == "msedgewebview2.exe" => {
                    calls.teams |= inside_teams(*id, tree.get_or_insert_with(processes));
                }
                None => {}
            }
        }
        calls
    }
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn call_app(path: &str) -> Option<CallApp> {
    match file_name(path).as_str() {
        "teams.exe" | "ms-teams.exe" => Some(CallApp::Teams),
        "discord.exe" | "discordptb.exe" | "discordcanary.exe" => Some(CallApp::Discord),
        _ => None,
    }
}

struct Process {
    id: u32,
    parent: u32,
    name: String,
}

fn inside_teams(mut id: u32, tree: &[Process]) -> bool {
    // Bounded, since a reused process ID can form a loop.
    for _ in 0..8 {
        let Some(process) = tree.iter().find(|p| p.id == id) else {
            return false;
        };
        if call_app(&process.name) == Some(CallApp::Teams) {
            return true;
        }
        id = process.parent;
    }
    false
}

fn processes() -> Vec<Process> {
    let mut found = Vec::new();
    // SAFETY: the entry carries its own size, and the snapshot closes on drop.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let _close = Owned::new(HANDLE(snapshot));
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let len = entry.szExeFile.iter().position(|&c| c == 0);
            found.push(Process {
                id: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&entry.szExeFile[..len.unwrap_or(0)]),
            });
            more = Process32NextW(snapshot, &mut entry);
        }
    }
    found
}

/// Ignores changes that don't last.
#[derive(Default)]
struct Steady {
    on: bool,
    changing: Option<Instant>,
}

impl Steady {
    /// True when the state just changed.
    fn update(&mut self, seen: bool, now: Instant) -> bool {
        if seen == self.on {
            self.changing = None;
            return false;
        }
        let since = *self.changing.get_or_insert(now);
        if now.duration_since(since) < if seen { START } else { END } {
            return false;
        }
        self.on = seen;
        self.changing = None;
        true
    }
}

/// Spotify's volume belongs to an output, so it is restored on the same one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Level {
    pub output: String,
    pub app: String,
    pub level: u8,
}

pub(super) trait Player {
    fn playing(&self) -> Option<bool>;
    /// True once Spotify accepts the change.
    fn set_playing(&mut self, on: bool) -> bool;
    /// Spotify on the current output.
    fn level(&mut self) -> Option<Level>;
    fn level_on(&mut self, place: &Level) -> Option<u8>;
    fn set_level(&mut self, place: &Level, level: u8);
}

#[derive(Default, PartialEq, Eq)]
enum Paused {
    #[default]
    No,
    /// Spotify can report that it is still playing for a moment.
    Asked,
    Held,
}

#[derive(Default)]
pub(super) struct Quiet {
    teams: Steady,
    discord: Steady,
    paused: Paused,
    /// The original level and the one set for the call.
    lowered: Vec<(Level, u8)>,
}

impl Quiet {
    pub(super) fn step(&mut self, calls: Calls, now: Instant, player: &mut impl Player) {
        let changed = self.teams.update(calls.teams, now);
        if changed && self.teams.on {
            // Music started later in the call is the user's choice.
            if player.playing() == Some(true) && player.set_playing(false) {
                self.paused = Paused::Asked;
            }
        } else {
            match (&self.paused, player.playing()) {
                (Paused::Asked, Some(false)) => self.paused = Paused::Held,
                (Paused::Held, Some(true)) => self.paused = Paused::No,
                _ => {}
            }
        }
        if changed && !self.teams.on {
            let held = std::mem::take(&mut self.paused) == Paused::Held;
            if held && player.playing() == Some(false) {
                player.set_playing(true);
            }
        }

        self.discord.update(calls.discord, now);
        if !self.discord.on {
            self.restore(player);
        } else if let Some(before) = player.level()
            && !self
                .lowered
                .iter()
                .any(|(old, _)| old.output == before.output && old.app == before.app)
        {
            let low = (u32::from(before.level) * LOWERED / 100).max(1) as u8;
            if low < before.level {
                player.set_level(&before, low);
                self.lowered.push((before, low));
            }
        }
    }

    /// Windows remembers the level, so an output or Spotify that is gone
    /// for now stays on the list until it returns.
    pub(super) fn restore(&mut self, player: &mut impl Player) {
        self.lowered.retain(|(before, low)| {
            let Some(level) = player.level_on(before) else {
                return true;
            };
            // Any other level was chosen during the call.
            if level == *low {
                player.set_level(before, before.level);
            }
            false
        });
    }

    /// Leaves paused music alone, since the call may still be running.
    pub(super) fn stop(&mut self, player: &mut impl Player) {
        self.restore(player);
        self.teams = Steady::default();
        self.discord = Steady::default();
        self.paused = Paused::No;
    }

    pub(super) fn reason(&self) -> Option<CallApp> {
        if self.paused != Paused::No {
            Some(CallApp::Teams)
        } else if self.discord.on && !self.lowered.is_empty() {
            Some(CallApp::Discord)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAMS: Calls = Calls {
        teams: true,
        discord: false,
    };
    const DISCORD: Calls = Calls {
        teams: false,
        discord: true,
    };
    const NONE: Calls = Calls {
        teams: false,
        discord: false,
    };

    struct Fake {
        playing: Option<bool>,
        output: &'static str,
        levels: Vec<(&'static str, u8)>,
        commands: Vec<bool>,
    }
    impl Fake {
        fn new(playing: bool, level: u8) -> Self {
            Self {
                playing: Some(playing),
                output: "desk",
                levels: vec![("desk", level)],
                commands: vec![],
            }
        }
        fn at(&self, output: &str) -> Option<u8> {
            self.levels
                .iter()
                .find(|(o, _)| *o == output)
                .map(|(_, l)| *l)
        }
        fn set(&mut self, output: &str, level: u8) {
            self.levels
                .iter_mut()
                .filter(|(o, _)| *o == output)
                .for_each(|(_, l)| *l = level);
        }
    }
    impl Player for Fake {
        fn playing(&self) -> Option<bool> {
            self.playing
        }
        fn set_playing(&mut self, on: bool) -> bool {
            self.commands.push(on);
            self.playing = Some(on);
            true
        }
        fn level(&mut self) -> Option<Level> {
            Some(Level {
                output: self.output.into(),
                app: "spotify".into(),
                level: self.at(self.output)?,
            })
        }
        fn level_on(&mut self, place: &Level) -> Option<u8> {
            self.at(&place.output)
        }
        fn set_level(&mut self, place: &Level, level: u8) {
            self.set(&place.output, level)
        }
    }

    /// Runs one step a second, as the worker does.
    struct Clock(Quiet, Instant);
    impl Clock {
        fn new() -> Self {
            Self(Quiet::default(), Instant::now())
        }
        fn run(&mut self, calls: Calls, seconds: u32, player: &mut Fake) {
            for _ in 0..seconds {
                self.0.step(calls, self.1, player);
                self.1 += Duration::from_secs(1);
            }
        }
    }

    #[test]
    fn teams_pauses_and_resumes_only_music_it_paused() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        clock.run(TEAMS, 5, &mut music);
        assert_eq!(music.playing, Some(false));
        assert_eq!(clock.0.reason(), Some(CallApp::Teams));
        clock.run(NONE, 5, &mut music);
        assert_eq!(music.commands, [false, true]);
        assert_eq!(music.at("desk"), Some(50));
        assert_eq!(clock.0.reason(), None);

        let (mut clock, mut music) = (Clock::new(), Fake::new(false, 50));
        clock.run(TEAMS, 5, &mut music);
        clock.run(NONE, 5, &mut music);
        assert!(music.commands.is_empty());
    }

    #[test]
    fn music_the_user_controls_during_a_teams_call_is_left_alone() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        clock.run(TEAMS, 5, &mut music);
        music.playing = Some(true);
        clock.run(TEAMS, 2, &mut music);
        assert_eq!(clock.0.reason(), None);
        music.playing = Some(false);
        clock.run(TEAMS, 2, &mut music);
        clock.run(NONE, 5, &mut music);
        assert_eq!(music.commands, [false]);
    }

    #[test]
    fn a_late_pause_report_does_not_cancel_the_resume() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        clock.run(TEAMS, 2, &mut music);
        assert_eq!(music.commands, [false]);
        music.playing = Some(true);
        clock.run(TEAMS, 1, &mut music);
        music.playing = Some(false);
        clock.run(TEAMS, 1, &mut music);
        clock.run(NONE, 5, &mut music);
        assert_eq!(music.commands, [false, true]);
    }

    #[test]
    fn brief_microphone_use_and_gaps_change_nothing() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        clock.run(TEAMS, 1, &mut music);
        clock.run(NONE, 1, &mut music);
        assert!(music.commands.is_empty());
        clock.run(TEAMS, 3, &mut music);
        clock.run(NONE, 2, &mut music);
        clock.run(TEAMS, 3, &mut music);
        assert_eq!(music.commands, [false]);
    }

    #[test]
    fn discord_lowers_each_output_once_and_restores_it() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        music.levels.push(("headset", 80));
        clock.run(DISCORD, 5, &mut music);
        assert_eq!(music.at("desk"), Some(15));
        assert_eq!(music.at("headset"), Some(80));
        assert_eq!(clock.0.reason(), Some(CallApp::Discord));
        music.output = "headset";
        clock.run(DISCORD, 3, &mut music);
        assert_eq!(music.at("headset"), Some(24));
        clock.run(NONE, 5, &mut music);
        assert_eq!(
            (music.at("desk"), music.at("headset")),
            (Some(50), Some(80))
        );
        assert!(music.commands.is_empty());
    }

    #[test]
    fn a_volume_chosen_during_a_discord_call_is_kept() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        clock.run(DISCORD, 3, &mut music);
        music.set("desk", 35);
        clock.run(DISCORD, 3, &mut music);
        assert_eq!(music.at("desk"), Some(35));
        clock.run(NONE, 5, &mut music);
        assert_eq!(music.at("desk"), Some(35));
    }

    #[test]
    fn a_missing_output_is_restored_when_it_returns() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        clock.run(DISCORD, 3, &mut music);
        let unplugged = std::mem::take(&mut music.levels);
        clock.run(NONE, 6, &mut music);
        music.levels = unplugged;
        clock.run(NONE, 1, &mut music);
        assert_eq!(music.at("desk"), Some(50));
    }

    #[test]
    fn stopping_restores_the_volume_without_starting_music() {
        let (mut clock, mut music) = (Clock::new(), Fake::new(true, 50));
        let both = Calls {
            teams: true,
            discord: true,
        };
        clock.run(both, 4, &mut music);
        assert_eq!((music.playing, music.at("desk")), (Some(false), Some(15)));
        clock.0.stop(&mut music);
        assert_eq!((music.playing, music.at("desk")), (Some(false), Some(50)));
    }

    #[test]
    fn only_call_apps_that_are_recording_count() {
        let calls = |paths: &[&str]| {
            let rows: Vec<_> = paths.iter().map(|p| (0, (*p).to_owned())).collect();
            Calls::from_recorders(&rows)
        };
        assert_eq!(calls(&[r"C:\Apps\Discord\app-1.0.9\Discord.exe"]), DISCORD);
        assert_eq!(calls(&[r"C:\Apps\MSTeams_1\ms-teams.exe"]), TEAMS);
        assert_eq!(
            calls(&[r"C:\Steam\steam.exe", r"C:\Discord\Other.exe"]),
            NONE
        );
        assert_eq!(calls(&[]), NONE);
    }

    #[test]
    fn a_web_view_counts_only_when_teams_started_it() {
        let process = |id, parent, name: &str| Process {
            id,
            parent,
            name: name.into(),
        };
        let tree = [
            process(1, 0, "ms-teams.exe"),
            process(2, 1, "msedgewebview2.exe"),
            process(3, 2, "msedgewebview2.exe"),
            process(4, 5, "msedgewebview2.exe"),
            process(5, 4, "Widgets.exe"),
        ];
        assert!(inside_teams(3, &tree));
        assert!(!inside_teams(4, &tree));
        assert!(!inside_teams(9, &tree));
    }

    #[test]
    fn running_processes_include_this_test() {
        let own = std::process::id();
        assert!(processes().iter().any(|p| p.id == own && p.parent != 0));
    }
}
