//! Windows audio and Spotify. Only data and commands cross the worker boundary.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::{
    PlaySoundA, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_NOSTOP, SND_SYSTEM,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::PCSTR;

mod art;
mod audio;
mod calls;
mod hush;
mod launch;
mod policy;
mod spotify;
pub use art::{Art, Picture};
pub use calls::{CallApp, Calls};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Default recording endpoint only. None means unavailable.
    pub mic_id: Option<String>,
    pub mic_muted: Option<bool>,
    pub output_id: Option<String>,
    pub outputs: Vec<Output>,
    pub master: Option<u8>,
    pub apps: Vec<AppVolume>,
    pub track: Option<Track>,
    /// The call Spotify is paused or turned down for.
    pub call: Option<CallApp>,
    /// Paused for the voice, so it plays again afterward.
    pub hushed: bool,
    pub error: Option<String>,
}

impl Snapshot {
    /// Build at render time so a queued click carries the exact state the user saw.
    pub fn toggle_mic(&self) -> Option<Command> {
        let expected_muted = self.mic_muted?;
        Some(Command::SetMic {
            id: self.mic_id.clone()?,
            expected_muted,
            muted: !expected_muted,
        })
    }

    /// Use the rendered output ID throughout a slider drag.
    pub fn set_master(&self, level: u8) -> Option<Command> {
        self.master?;
        Some(Command::SetMaster {
            id: self.output_id.clone()?,
            level,
        })
    }

    /// Spotify's own level in the Windows mixer, when it has an audio session.
    pub fn spotify_volume(&self) -> Option<&AppVolume> {
        self.apps.iter().find(|app| app.is_spotify())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppVolume {
    pub id: String,
    pub name: String,
    pub level: u8,
}

impl AppVolume {
    fn is_spotify(&self) -> bool {
        self.name.eq_ignore_ascii_case("Spotify")
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub previous: bool,
    pub next: bool,
    pub timeline: Option<Timeline>,
    /// None when Spotify does not allow a change, as during an ad.
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub art: Option<Arc<Art>>,
}

impl Track {
    /// Ties a seek to the song it was made on.
    pub fn key(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        (&self.title, &self.artist, &self.album).hash(&mut hash);
        hash.finish()
    }

    /// Spotify reports its position every few seconds. Estimate the time since.
    pub fn position(&self, now: i64) -> u32 {
        let Some(line) = self.timeline else { return 0 };
        let since = if self.playing {
            now.saturating_sub(line.updated).max(0)
        } else {
            0
        };
        (i64::from(line.position).saturating_add(since)).min(line.duration.into()) as u32
    }

    pub fn moved_to(&mut self, position: u32, now: i64) {
        if let Some(line) = &mut self.timeline {
            line.position = position.min(line.duration);
            line.updated = if self.playing { now } else { 0 };
        }
    }
}

/// Milliseconds. `updated` is Unix time, or zero while paused so that an
/// unchanged position does not count as news.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    pub position: u32,
    pub duration: u32,
    pub updated: i64,
    pub seekable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    MixerVisible(bool),
    /// Read each app's level once, for a request that may be about it.
    Look,
    /// Quiet Spotify during calls. Off until asked.
    QuietCalls(bool),
    /// Pause Spotify while the voice is in use.
    Hush(bool),
    /// Leave music paused after the voice.
    StayPaused,
    SetMaster {
        id: String,
        level: u8,
    },
    SetApp(String, u8),
    SelectOutput(String),
    SetMic {
        id: String,
        expected_muted: bool,
        muted: bool,
    },
    PlayPause,
    Next,
    Previous,
    Seek {
        track: u64,
        position: u32,
    },
    Shuffle(bool),
    Repeat(Repeat),
    OpenSpotify,
    OpenSoundSettings,
    Chime,
}

/// The first snapshot includes mixer details. Subsequent scans of individual
/// sessions run while the mixer is visible, or when the default output changes.
/// Drop all command senders to stop the worker.
pub fn spawn() -> (Sender<Command>, Receiver<Snapshot>) {
    let (commands, requests) = mpsc::channel();
    let (updates, snapshots) = mpsc::channel();
    let worker = updates.clone();
    let (running, stopped) = mpsc::channel();
    *STOPPED.lock().unwrap() = Some(stopped);
    if std::thread::Builder::new()
        .name("Perch audio".into())
        .spawn(move || {
            let _running: Sender<()> = running;
            if let Some(_apartment) = Apartment::init() {
                run(requests, worker);
            } else {
                unavailable(worker);
            }
        })
        .is_err()
    {
        unavailable(updates);
    }
    (commands, snapshots)
}

/// One read-only look, for diagnostics.
pub fn detect_calls() -> Option<Calls> {
    let _apartment = Apartment::init()?;
    let mut audio = audio::Audio::default();
    audio.refresh(&mut Snapshot::default(), false);
    audio.calls()
}

static STOPPED: Mutex<Option<Receiver<()>>> = Mutex::new(None);

/// Call before exit, after dropping the command sender. Gives the worker a
/// moment to put back what it changed for a call or the voice.
pub fn finish() {
    let stopped = STOPPED.lock().unwrap().take();
    if let Some(stopped) = stopped {
        let _ = stopped.recv_timeout(Duration::from_secs(2));
    }
}

/// How often to look at Spotify while the voice is in use.
const HUSH: Duration = Duration::from_millis(200);

/// Lets `calls` act on Spotify through this worker's connections.
struct Controls<'a> {
    audio: &'a audio::Audio,
    spotify: &'a mut spotify::Spotify,
    hush: &'a mut hush::Hush,
    playing: Option<bool>,
    changed: bool,
}

impl calls::Player for Controls<'_> {
    fn playing(&self) -> Option<bool> {
        // A pause for the voice is over before the call is.
        self.playing.map(|on| on || self.hush.holding())
    }
    fn set_playing(&mut self, on: bool) -> bool {
        if self.hush.trade(on) {
            return true;
        }
        self.changed = true;
        self.spotify.set_playing(on).is_some()
    }
    fn level(&mut self) -> Option<calls::Level> {
        self.audio.spotify_level()
    }
    fn level_on(&mut self, place: &calls::Level) -> Option<u8> {
        self.audio.level_on(place)
    }
    fn set_level(&mut self, place: &calls::Level, level: u8) {
        self.changed = true;
        self.audio.set_level_on(place, level)
    }
}

// Apartment teardown must happen on the initializing thread.
pub(super) struct Apartment(std::marker::PhantomData<*const ()>);

impl Apartment {
    pub(super) fn init() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        Some(Self(std::marker::PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // Paired with successful RoInitialize on the same thread, after run
        // releases all of the worker's COM and WinRT references.
        unsafe { RoUninitialize() };
    }
}

fn unavailable(updates: Sender<Snapshot>) {
    let _ = updates.send(Snapshot {
        error: Some("Windows audio is unavailable.".into()),
        ..Snapshot::default()
    });
}

fn run(requests: Receiver<Command>, updates: Sender<Snapshot>) {
    let mut audio = audio::Audio::default();
    let mut launcher = launch::Launcher::default();
    let mut spotify = spotify::Spotify::default();
    let mut snapshot = Snapshot::default();
    let mut sent = None;
    let mut visible = false;
    let mut queued = None;
    let mut next_audio = Instant::now();
    let mut next_mixer = Some(next_audio);
    let mut next_media = next_audio;
    let mut clear_error = next_audio;
    let mut quiet = calls::Quiet::default();
    let mut next_calls = None;
    let mut hush = hush::Hush::default();
    let mut next_hush = None;
    loop {
        let now = Instant::now();
        if let Some(error) = launcher.poll(now) {
            snapshot.error = Some(error.into());
            clear_error = now + Duration::from_secs(5);
        } else if now >= clear_error {
            snapshot.error = None;
        }
        if now >= next_audio {
            let details = next_mixer.is_some_and(|due| now >= due);
            audio.refresh(&mut snapshot, details);
            if details {
                next_mixer = visible.then_some(now + Duration::from_millis(850));
            }
            next_audio = Instant::now() + Duration::from_millis(500);
        }
        if next_hush.is_some_and(|due| now >= due) {
            let playing = spotify.playing();
            hush.step(playing, now, |on| {
                next_media = now;
                spotify.set_playing(on).is_some()
            });
            next_hush = hush.active().then(|| Instant::now() + HUSH);
        }
        snapshot.hushed = hush.holding();
        if now >= next_media {
            snapshot.track = spotify.read();
            next_media = Instant::now() + Duration::from_millis(1000);
        }
        if next_calls.is_some_and(|due| now >= due) {
            let mut player = Controls {
                audio: &audio,
                spotify: &mut spotify,
                hush: &mut hush,
                playing: snapshot.track.as_ref().map(|track| track.playing),
                changed: false,
            };
            if let Some(calls) = audio.calls() {
                quiet.step(calls, now, &mut player);
            }
            if player.changed {
                next_audio = now;
                next_mixer = Some(now);
                next_media = now;
            }
            snapshot.call = quiet.reason();
            snapshot.hushed = hush.holding();
            next_calls = Some(Instant::now() + Duration::from_secs(1));
        }
        if sent.as_ref() != Some(&snapshot) {
            if updates.send(snapshot.clone()).is_err() {
                break;
            }
            sent = Some(snapshot.clone());
        }
        let first = if let Some(command) = queued.take() {
            command
        } else {
            let wait = next_audio
                .min(next_media)
                .min(next_calls.unwrap_or(next_media))
                .min(next_hush.unwrap_or(next_media))
                .saturating_duration_since(Instant::now());
            match requests.recv_timeout(wait) {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };
        let command = next_command(first, &requests, &mut queued);
        let now = Instant::now();
        let result = match command {
            Command::MixerVisible(show) => {
                visible = show;
                next_mixer = show.then_some(now);
                if show {
                    next_audio = now;
                }
                continue;
            }
            Command::Look => {
                next_audio = now;
                next_mixer = Some(now);
                continue;
            }
            Command::Hush(on) => {
                hush.set(on);
                next_hush = Some(now);
                continue;
            }
            Command::StayPaused => {
                hush.give();
                continue;
            }
            Command::QuietCalls(on) => {
                if !on {
                    quiet.stop(&mut Controls {
                        audio: &audio,
                        spotify: &mut spotify,
                        hush: &mut hush,
                        playing: None,
                        changed: false,
                    });
                    snapshot.call = None;
                    next_audio = now;
                    next_mixer = Some(now);
                }
                next_calls = on.then_some(now);
                continue;
            }
            Command::SetMaster { .. } => {
                next_audio = now;
                audio
                    .set_master(&command, &snapshot)
                    .ok_or("Couldn’t confirm the output volume.")
            }
            Command::SetApp(id, level) => {
                next_audio = now;
                next_mixer = Some(now);
                audio
                    .set_app(&id, level)
                    .ok_or("Couldn’t confirm the app volume.")
            }
            Command::SelectOutput(id) => {
                next_audio = now;
                next_mixer = Some(now);
                audio
                    .select(&id)
                    .ok_or("Couldn’t confirm the output. Choose it in Sound settings.")
            }
            Command::SetMic { .. } => {
                next_audio = now;
                audio
                    .set_mic(&command, &snapshot)
                    .ok_or("Check the default microphone and try again.")
            }
            Command::Seek { position, .. } => {
                let result = spotify.control(&command);
                if result.is_some()
                    && let Some(track) = &mut snapshot.track
                {
                    // Spotify can report the old position for a moment.
                    track.moved_to(position, chrono::Utc::now().timestamp_millis());
                    next_media = Instant::now() + Duration::from_millis(750);
                } else {
                    next_media = now;
                }
                result.ok_or("Spotify couldn’t move to that position.")
            }
            Command::PlayPause
            | Command::Next
            | Command::Previous
            | Command::Shuffle(_)
            | Command::Repeat(_) => {
                let result = spotify.control(&command);
                // The transport can acknowledge an action before the title changes.
                snapshot.track = spotify.read();
                next_media = Instant::now() + Duration::from_millis(250);
                result.ok_or("Spotify couldn’t confirm that action.")
            }
            Command::OpenSpotify => launcher.open(launch::Target::Spotify),
            Command::OpenSoundSettings => launcher.open(launch::Target::SoundSettings),
            Command::Chime => {
                chime();
                continue;
            }
        };
        snapshot.error = result.err().map(String::from);
        clear_error = Instant::now() + Duration::from_secs(5);
    }
    // Nobody is left to finish talking.
    if hush.holding() {
        spotify.set_playing(true);
    }
    quiet.stop(&mut Controls {
        audio: &audio,
        spotify: &mut spotify,
        hush: &mut hush,
        playing: None,
        changed: false,
    });
}

fn chime() {
    static WAVE: OnceLock<Vec<u8>> = OnceLock::new();
    let data = WAVE.get_or_init(cue_wave);
    let flags = SND_MEMORY | SND_ASYNC | SND_NODEFAULT | SND_NOSTOP | SND_SYSTEM;
    // The immutable static outlives asynchronous playback. SND_MEMORY takes
    // RIFF bytes in place of a filename.
    let _ = unsafe { PlaySoundA(PCSTR(data.as_ptr()), None, flags) };
}

// Skip intermediate drag positions only until another control is touched.
fn next_command(
    mut first: Command,
    requests: &Receiver<Command>,
    queued: &mut Option<Command>,
) -> Command {
    if matches!(first, Command::SetMaster { .. } | Command::SetApp(..)) {
        while let Ok(next) = requests.try_recv() {
            match (&first, &next) {
                (Command::SetMaster { id: a, .. }, Command::SetMaster { id: b, .. })
                | (Command::SetApp(a, _), Command::SetApp(b, _))
                    if a == b =>
                {
                    first = next
                }
                _ => {
                    *queued = Some(next);
                    break;
                }
            }
        }
    }
    first
}

// One damped tap, generated locally. Mono 16-bit PCM with a 5 ms soft attack.
fn cue_wave() -> Vec<u8> {
    const RATE: u32 = 24_000;
    const SAMPLES: u32 = RATE * 16 / 100;
    const BYTES: u32 = SAMPLES * 2;
    let mut wav = Vec::with_capacity(44 + BYTES as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + BYTES).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(RATE.to_le_bytes());
    wav.extend((2 * RATE).to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(BYTES.to_le_bytes());
    for i in 0..SAMPLES {
        let t = i as f32 / RATE as f32;
        let attack = (t / 0.005).min(1.);
        let decay = (1. - i as f32 / (SAMPLES - 1) as f32).powi(3);
        let sample = 3000. * attack * decay * (std::f32::consts::TAU * 730. * t).sin();
        wav.extend((sample as i16).to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn position_advances_only_while_playing_and_stops_at_the_end() {
        let mut track = Track {
            playing: true,
            timeline: Some(Timeline {
                position: 10_000,
                duration: 30_000,
                updated: 1_000_000,
                seekable: true,
            }),
            ..Track::default()
        };
        assert_eq!(track.position(1_002_500), 12_500);
        assert_eq!(track.position(999_000), 10_000);
        assert_eq!(track.position(9_000_000), 30_000);
        track.playing = false;
        assert_eq!(track.position(1_002_500), 10_000);
        track.moved_to(90_000, 1_002_500);
        assert_eq!(track.position(2_000_000), 30_000);
        track.timeline = None;
        assert_eq!(track.position(1_002_500), 0);
    }

    #[test]
    fn drag_coalescing_preserves_order_across_devices_and_actions() {
        let (tx, rx) = mpsc::channel();
        let master = |id: &str, level| Command::SetMaster {
            id: id.into(),
            level,
        };
        let mic = Command::SetMic {
            id: "mic".into(),
            expected_muted: true,
            muted: false,
        };
        for cmd in [
            master("a", 22),
            master("a", 33),
            master("b", 35),
            mic.clone(),
            master("a", 44),
            Command::SetApp("one".into(), 0),
            Command::SetApp("one".into(), 7),
            Command::SetApp("two".into(), 3),
        ] {
            tx.send(cmd).unwrap();
        }
        drop(tx);
        let mut queued = None;
        let mut result = Vec::new();
        while let Some(cmd) = queued.take().or_else(|| rx.try_recv().ok()) {
            result.push(next_command(cmd, &rx, &mut queued));
        }
        assert_eq!(
            result,
            [
                master("a", 33),
                master("b", 35),
                mic,
                master("a", 44),
                Command::SetApp("one".into(), 7),
                Command::SetApp("two".into(), 3)
            ]
        );
    }

    #[test]
    fn controls_bind_to_the_snapshot_the_user_saw() {
        let shown = Snapshot {
            mic_id: Some("usb".into()),
            mic_muted: Some(false),
            output_id: Some("speakers".into()),
            master: Some(15),
            ..Snapshot::default()
        };
        assert_eq!(
            shown.toggle_mic(),
            Some(Command::SetMic {
                id: "usb".into(),
                expected_muted: false,
                muted: true
            })
        );
        assert_eq!(
            shown.set_master(22),
            Some(Command::SetMaster {
                id: "speakers".into(),
                level: 22
            })
        );
        let unknown = Snapshot {
            mic_id: None,
            output_id: None,
            ..shown.clone()
        };
        assert!(unknown.toggle_mic().is_none() && unknown.set_master(50).is_none());
        let unavailable = Snapshot {
            mic_muted: None,
            master: None,
            ..shown
        };
        assert!(unavailable.toggle_mic().is_none() && unavailable.set_master(50).is_none());
    }

    #[test]
    fn soft_cue_is_short_mono_pcm_and_starts_and_ends_in_silence() {
        let bytes = cue_wave();
        assert!(bytes.starts_with(b"RIFF"));
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(&bytes[20..24], &[1, 0, 1, 0]);
        let read_u32 = |p| u32::from_le_bytes(bytes[p..p + 4].try_into().unwrap());
        assert_eq!(read_u32(4) as usize + 8, bytes.len());
        assert_eq!(read_u32(40) as usize + 44, bytes.len());
        let ms = 1000 * read_u32(40) / read_u32(28);
        assert!((50..=250).contains(&ms));
        let samples: Vec<_> = bytes[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| i16::from_le_bytes(*s).unsigned_abs())
            .collect();
        assert_eq!(samples.first(), Some(&0));
        assert_eq!(samples.last(), Some(&0));
        assert!((100..4096).contains(samples.iter().max().unwrap()));
    }

    #[test]
    #[ignore = "read-only live Core Audio and Windows media discovery"]
    fn live_discovery_reports_only_counts() {
        let (commands, snapshots) = spawn();
        commands.send(Command::MixerVisible(true)).unwrap();
        let s = snapshots
            .recv_timeout(Duration::from_secs(8))
            .expect("initial audio snapshot");
        assert!(s.error.is_none());
        let selected = s.outputs.iter().filter(|output| output.selected).count();
        eprintln!(
            "outputs={} selected={} master={} input={} apps={} spotify={}",
            s.outputs.len(),
            selected,
            usize::from(s.master.is_some()),
            usize::from(s.mic_muted.is_some()),
            s.apps.len(),
            usize::from(s.track.is_some())
        );
        assert!(selected <= 1);
        assert!(s.mic_muted.is_none() || s.mic_id.as_ref().is_some_and(|id| !id.is_empty()));
        assert!(s.master.is_none() || s.output_id.as_ref().is_some_and(|id| !id.is_empty()));
        assert!(
            s.outputs
                .iter()
                .all(|d| d.selected == (s.output_id.as_ref() == Some(&d.id)))
        );
        assert!(s.master.is_none_or(|volume| volume <= 100));
        assert!(
            s.outputs
                .iter()
                .all(|d| !d.id.is_empty() && !d.name.is_empty())
        );
        assert!(
            s.apps
                .iter()
                .all(|a| a.level <= 100 && !a.id.is_empty() && !a.name.is_empty())
        );
        assert!(s.track.as_ref().is_none_or(|t| !t.title.trim().is_empty()));
        let mut last = s;
        let mut changes = 0;
        for visible in [true, false] {
            if !visible {
                commands.send(Command::MixerVisible(false)).unwrap();
            }
            let until = Instant::now() + Duration::from_millis(1250);
            while let Ok(current) =
                snapshots.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                assert!(current != last, "worker sent a duplicate snapshot");
                changes += 1;
                last = current;
            }
        }
        eprintln!("snapshot_changes={changes}");
        drop(commands);
        while snapshots.recv_timeout(Duration::from_secs(5)).is_ok() {}
        assert!(matches!(
            snapshots.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }
}
