//! Only inspect metadata or send commands after a Spotify source ID match.
use super::{Art, Command, Repeat, Timeline, Track};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackControls as Controls,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode as RepeatMode;
use windows::Storage::Streams::DataReader;
use windows_core::{Interface, RuntimeType};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

/// Media sessions count time in 100 ns ticks.
const TICKS: i64 = 10_000;
/// From the Windows epoch, 1601, to the Unix epoch in milliseconds.
const EPOCH: i64 = 11_644_473_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Toggle,
    Play,
    Pause,
    Next,
    Previous,
}

fn action(command: &Command, playing: bool, available: impl Fn(Action) -> bool) -> Option<Action> {
    let choices: &[Action] = match (command, playing) {
        (Command::Next, _) => &[Action::Next],
        (Command::Previous, _) => &[Action::Previous],
        (Command::PlayPause, true) => &[Action::Toggle, Action::Pause],
        (Command::PlayPause, false) => &[Action::Toggle, Action::Play],
        _ => &[],
    };
    choices.iter().copied().find(|&choice| available(choice))
}

#[derive(Default)]
pub(super) struct Spotify {
    manager: Option<Manager>,
    retry: Option<Instant>,
    cover: Cover,
}

impl Spotify {
    fn session(&mut self) -> Option<(Session, bool)> {
        if self.manager.is_none() {
            if self.retry.is_some_and(|retry| Instant::now() < retry) {
                return None;
            }
            self.retry = Some(Instant::now() + Duration::from_secs(10));
            self.manager = wait_for(Manager::RequestAsync().ok()?, Duration::from_secs(1));
        }
        let sessions = match self.manager.as_ref()?.GetSessions() {
            Ok(sessions) => sessions,
            Err(_) => {
                self.manager = None;
                return None;
            }
        };
        let candidates = (0..sessions.Size().ok()?).filter_map(|i| {
            let session = sessions.GetAt(i).ok()?;
            Some((session.SourceAppUserModelId().ok()?.to_string(), session))
        });
        choose_spotify(candidates, |session| {
            match session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? {
                Status::Playing => Some(true),
                Status::Paused | Status::Stopped => Some(false),
                _ => None,
            }
        })
    }

    pub(super) fn playing(&mut self) -> Option<bool> {
        self.session().map(|(_, playing)| playing)
    }

    pub(super) fn read(&mut self) -> Option<Track> {
        let (session, playing) = self.session()?;
        let properties = properties(&session)?;
        let mut track = describe(&session, &properties, playing)?;
        track.art = self.cover.update(track.key(), Instant::now(), || {
            thumbnail(&properties, Duration::from_millis(250))
        });
        Some(track)
    }

    pub(super) fn control(&mut self, command: &Command) -> Option<()> {
        let (session, playing) = self.session()?;
        send(&session, playing, command)
    }

    /// Never a toggle, so a late command cannot do the opposite.
    pub(super) fn set_playing(&mut self, on: bool) -> Option<()> {
        let (session, playing) = self.session()?;
        let controls = session.GetPlaybackInfo().ok()?.Controls().ok()?;
        let operation = match (playing, on) {
            (true, false) if controls.IsPauseEnabled().ok()? => session.TryPauseAsync(),
            (false, true) if controls.IsPlayEnabled().ok()? => session.TryPlayAsync(),
            _ => return None,
        };
        wait_for(operation.ok()?, Duration::from_millis(750))?.then_some(())
    }
}

fn properties(session: &Session) -> Option<Properties> {
    wait_for(
        session.TryGetMediaPropertiesAsync().ok()?,
        Duration::from_millis(350),
    )
}

fn describe(session: &Session, properties: &Properties, playing: bool) -> Option<Track> {
    let mut track = named(properties, playing)?;
    let info = session.GetPlaybackInfo().ok()?;
    let controls = info.Controls().ok()?;
    track.previous = controls.IsPreviousEnabled().unwrap_or(false);
    track.next = controls.IsNextEnabled().unwrap_or(false);
    track.timeline = timeline(session, &controls, playing);
    if controls.IsShuffleEnabled().unwrap_or(false) {
        track.shuffle = info.IsShuffleActive().and_then(|v| v.Value()).ok();
    }
    if controls.IsRepeatEnabled().unwrap_or(false) {
        track.repeat = info
            .AutoRepeatMode()
            .and_then(|v| v.Value())
            .ok()
            .map(|mode| match mode {
                RepeatMode::Track => Repeat::One,
                RepeatMode::List => Repeat::All,
                _ => Repeat::Off,
            });
    }
    Some(track)
}

fn timeline(session: &Session, controls: &Controls, playing: bool) -> Option<Timeline> {
    let line = session.GetTimelineProperties().ok()?;
    let ms = |ticks: i64| u32::try_from(ticks / TICKS).ok();
    let start = line.StartTime().ok()?.Duration;
    let duration = ms(line.EndTime().ok()?.Duration - start).filter(|&length| length > 0)?;
    Some(Timeline {
        position: ms(line.Position().ok()?.Duration - start)?.min(duration),
        duration,
        updated: if playing {
            line.LastUpdatedTime().ok()?.UniversalTime / TICKS - EPOCH
        } else {
            0
        },
        seekable: controls.IsPlaybackPositionEnabled().unwrap_or(false),
    })
}

fn send(session: &Session, playing: bool, command: &Command) -> Option<()> {
    let controls = session.GetPlaybackInfo().ok()?.Controls().ok()?;
    let operation = match *command {
        Command::Seek { track, position } => {
            // The song can change during a drag. Never move the next one.
            if !controls.IsPlaybackPositionEnabled().ok()?
                || named(&properties(session)?, playing)?.key() != track
            {
                return None;
            }
            let start = session.GetTimelineProperties().ok()?.StartTime().ok()?;
            session.TryChangePlaybackPositionAsync(start.Duration + i64::from(position) * TICKS)
        }
        Command::Shuffle(on) if controls.IsShuffleEnabled().ok()? => {
            session.TryChangeShuffleActiveAsync(on)
        }
        Command::Repeat(mode) if controls.IsRepeatEnabled().ok()? => session
            .TryChangeAutoRepeatModeAsync(match mode {
                Repeat::Off => RepeatMode::None,
                Repeat::All => RepeatMode::List,
                Repeat::One => RepeatMode::Track,
            }),
        _ => match action(command, playing, |candidate| {
            match candidate {
                Action::Next => controls.IsNextEnabled(),
                Action::Previous => controls.IsPreviousEnabled(),
                Action::Toggle => controls.IsPlayPauseToggleEnabled(),
                Action::Play => controls.IsPlayEnabled(),
                Action::Pause => controls.IsPauseEnabled(),
            }
            .unwrap_or(false)
        })? {
            Action::Next => session.TrySkipNextAsync(),
            Action::Previous => session.TrySkipPreviousAsync(),
            Action::Toggle => session.TryTogglePlayPauseAsync(),
            Action::Play => session.TryPlayAsync(),
            Action::Pause => session.TryPauseAsync(),
        },
    };
    wait_for(operation.ok()?, Duration::from_millis(750))?.then_some(())
}

/// Spotify can publish a new title before its cover. Keep looking for a while
/// after each song change, then leave the picture alone.
#[derive(Default)]
struct Cover {
    song: Option<u64>,
    until: Option<Instant>,
    source: u64,
    art: Option<Arc<Art>>,
}

impl Cover {
    fn update(
        &mut self,
        song: u64,
        now: Instant,
        fetch: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<Arc<Art>> {
        let changed = self.song != Some(song);
        if changed {
            self.song = Some(song);
            self.until = Some(now + Duration::from_secs(8));
        }
        if self.until.is_some_and(|until| now < until) {
            if let Some(bytes) = fetch() {
                let mut hash = DefaultHasher::new();
                bytes.hash(&mut hash);
                let source = hash.finish();
                if self.source != source {
                    self.source = source;
                    self.art = Art::decode(&bytes).map(Arc::new);
                }
            } else if changed {
                self.source = 0;
                self.art = None;
            }
        }
        self.art.clone()
    }
}

fn thumbnail(properties: &Properties, limit: Duration) -> Option<Vec<u8>> {
    let stream = wait_for(properties.Thumbnail().ok()?.OpenReadAsync().ok()?, limit)?;
    let size = u32::try_from(stream.Size().ok()?)
        .ok()
        .filter(|size| (1..=8 * 1024 * 1024).contains(size))?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let load: IAsyncOperation<u32> = reader.LoadAsync(size).ok()?.cast().ok()?;
    let mut bytes = vec![0; wait_for(load, limit)? as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

// An unresponsive media app must never indefinitely block the mic control.
// A timed out command has an unknown outcome. Never dispatch it a second time.
fn wait_for<T: RuntimeType + 'static>(operation: IAsyncOperation<T>, limit: Duration) -> Option<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    // Collect the result here. A media stream may not change threads.
    operation
        .SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
            let _ = tx.send(());
            Ok(())
        }))
        .ok()?;
    match rx.recv_timeout(limit) {
        Ok(()) => operation.GetResults().ok(),
        Err(_) => {
            let _ = operation.Cancel();
            None
        }
    }
}

fn named(properties: &Properties, playing: bool) -> Option<Track> {
    track(
        &properties.Title().ok()?.to_string(),
        &properties.Artist().unwrap_or_default().to_string(),
        &properties.AlbumTitle().unwrap_or_default().to_string(),
        playing,
    )
}

fn track(title: &str, artist: &str, album: &str, playing: bool) -> Option<Track> {
    let title = title.trim();
    (!title.is_empty()).then(|| Track {
        title: title.into(),
        artist: artist.trim().into(),
        album: album.trim().into(),
        playing,
        ..Track::default()
    })
}

fn is_spotify(id: &str) -> bool {
    id.eq_ignore_ascii_case("Spotify")
        || id.eq_ignore_ascii_case("Spotify.exe")
        || id.eq_ignore_ascii_case("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")
        || (std::path::Path::new(id).is_absolute()
            && id
                .rsplit(['\\', '/'])
                .next()
                .is_some_and(|part| part.eq_ignore_ascii_case("Spotify.exe")))
}

fn choose_spotify<T>(
    sessions: impl Iterator<Item = (String, T)>,
    status: impl Fn(&T) -> Option<bool>,
) -> Option<(T, bool)> {
    let mut paused = None;
    for (id, session) in sessions {
        if is_spotify(&id)
            && let Some(playing) = status(&session)
        {
            if playing {
                return Some((session, true));
            }
            paused.get_or_insert(session);
        }
    }
    paused.map(|session| (session, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_playing_spotify_even_when_another_player_is_current() {
        let sessions = [
            ("Chrome.exe", true),
            ("Spotify.exe", false),
            ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", true),
            ("player.exe", true),
        ];
        let chosen = choose_spotify(
            sessions
                .into_iter()
                .enumerate()
                .map(|(i, (id, _))| (id.into(), i)),
            |i| Some(sessions[*i].1),
        );
        assert_eq!(chosen, Some((2, true)));
    }

    #[test]
    fn paused_spotify_is_still_controllable() {
        for id in ["Spotify", "SPOTIFY.EXE", r"C:\Apps\Spotify\Spotify.exe"] {
            assert_eq!(
                choose_spotify(std::iter::once((id.into(), 7)), |_| Some(false)),
                Some((7, false))
            );
        }
    }

    #[test]
    fn absent_spotify_never_falls_back_to_browser_or_similarly_named_player() {
        for id in [
            "",
            "Chrome.exe",
            "SpotifyHelper.exe",
            "open.spotify.com",
            "NotSpotify.exe",
            "SpotifyAB.SpotifyMusic_fake!Spotify",
        ] {
            assert_eq!(
                choose_spotify(std::iter::once((id.into(), 7)), |_| panic!(
                    "inspected another player"
                )),
                None
            );
        }
    }

    #[test]
    fn control_requires_the_corresponding_session_capability() {
        use Action::*;
        let next = &Command::Next;
        let play = &Command::PlayPause;
        assert_eq!(action(next, true, |_| true), Some(Next));
        assert_eq!(action(next, false, |a| a == Play), None);
        assert_eq!(action(&Command::Previous, true, |_| true), Some(Previous));
        assert_eq!(action(&Command::Previous, true, |a| a == Next), None);
        assert_eq!(action(play, true, |_| true), Some(Toggle));
        assert_eq!(action(play, true, |a| a == Pause), Some(Pause));
        assert_eq!(action(play, false, |a| a == Play), Some(Play));
        assert_eq!(action(play, false, |a| a == Pause), None);
        assert_eq!(action(play, true, |a| a == Play), None);
        assert_eq!(action(play, true, |_| false), None);
        assert_eq!(action(&Command::Chime, true, |_| true), None);
    }

    #[test]
    fn covers_follow_late_artwork_and_then_stop_fetching() {
        let png = |shade| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(8, 8, image::Rgba([shade, 0, 0, 255]))
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            Some(out.into_inner())
        };
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut cover = Cover::default();
        let first = cover.update(1, at(0), || png(10)).unwrap();
        assert!(Arc::ptr_eq(
            &first,
            &cover.update(1, at(1), || png(10)).unwrap()
        ));
        assert!(cover.update(1, at(2), || None).is_some());
        assert_eq!(
            cover.update(1, at(9), || panic!("still fetching")),
            Some(first.clone())
        );
        // The old cover arrives with the new title, then the right one.
        assert_eq!(cover.update(2, at(10), || png(10)), Some(first.clone()));
        assert_ne!(cover.update(2, at(11), || png(90)), Some(first));
        assert_eq!(cover.update(3, at(12), || None), None);
        assert!(cover.update(3, at(13), || png(90)).is_some());
    }

    /// Publishes a silent player from this test process and drives it through
    /// Windows, so no real player is touched.
    #[test]
    #[ignore = "publishes a short-lived silent media session"]
    fn own_media_session_round_trip() -> windows_core::Result<()> {
        use super::super::Apartment;
        use windows::Foundation::{TimeSpan, TypedEventHandler};
        use windows::Media::Playback::MediaPlayer;
        use windows::Media::{
            MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControlsButton as Button,
            SystemMediaTransportControlsTimelineProperties,
        };
        use windows::Storage::Streams::{
            DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
        };
        let _apartment = Apartment::init().unwrap();
        let title = format!("Perch test {}", uuid::Uuid::new_v4());
        let player = MediaPlayer::new()?;
        player.CommandManager()?.SetIsEnabled(false)?;
        let smtc = player.SystemMediaTransportControls()?;
        smtc.SetIsEnabled(true)?;
        smtc.SetIsPlayEnabled(true)?;
        smtc.SetIsPauseEnabled(true)?;
        smtc.SetIsNextEnabled(true)?;
        smtc.SetIsPreviousEnabled(true)?;
        smtc.SetShuffleEnabled(false)?;
        smtc.SetAutoRepeatMode(RepeatMode::List)?;

        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(40, 40, image::Rgba([10, 200, 90, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(png.get_ref())?;
        let store: IAsyncOperation<u32> = writer.StoreAsync()?.cast()?;
        wait_for(store, Duration::from_secs(2)).expect("store artwork");
        writer.DetachStream()?;
        stream.Seek(0)?;
        let display = smtc.DisplayUpdater()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&title.as_str().into())?;
        music.SetArtist(&"Artist".into())?;
        music.SetAlbumTitle(&"Album".into())?;
        display.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
        display.Update()?;

        let line = SystemMediaTransportControlsTimelineProperties::new()?;
        let span = |ms: i64| TimeSpan {
            Duration: ms * TICKS,
        };
        line.SetStartTime(span(0))?;
        line.SetMinSeekTime(span(0))?;
        line.SetPosition(span(5_000))?;
        line.SetMaxSeekTime(span(60_000))?;
        line.SetEndTime(span(60_000))?;
        smtc.UpdateTimelineProperties(&line)?;
        smtc.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;

        let (tx, events) = mpsc::channel();
        let sender = tx.clone();
        smtc.ButtonPressed(&TypedEventHandler::new(
            move |_,
                  args: windows_core::Ref<
                '_,
                windows::Media::SystemMediaTransportControlsButtonPressedEventArgs,
            >| {
                let name = match args.ok()?.Button()? {
                    Button::Next => "next",
                    Button::Previous => "previous",
                    Button::Pause => "pause",
                    _ => "other",
                };
                let _ = sender.send(name.to_owned());
                Ok(())
            },
        ))?;
        let sender = tx.clone();
        smtc.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_,
                  args: windows_core::Ref<
                '_,
                windows::Media::PlaybackPositionChangeRequestedEventArgs,
            >| {
                let at = args.ok()?.RequestedPlaybackPosition()?.Duration / TICKS;
                let _ = sender.send(format!("seek {at}"));
                Ok(())
            },
        ))?;
        let sender = tx.clone();
        smtc.ShuffleEnabledChangeRequested(&TypedEventHandler::new(
            move |_,
                  args: windows_core::Ref<
                '_,
                windows::Media::ShuffleEnabledChangeRequestedEventArgs,
            >| {
                let _ = sender.send(format!("shuffle {}", args.ok()?.RequestedShuffleEnabled()?));
                Ok(())
            },
        ))?;
        smtc.AutoRepeatModeChangeRequested(&TypedEventHandler::new(
            move |_,
                  args: windows_core::Ref<
                '_,
                windows::Media::AutoRepeatModeChangeRequestedEventArgs,
            >| {
                let _ = tx.send(format!(
                    "repeat {}",
                    args.ok()?.RequestedAutoRepeatMode()?.0
                ));
                Ok(())
            },
        ))?;

        let manager = wait_for(Manager::RequestAsync()?, Duration::from_secs(3)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let (session, details, track) = loop {
            assert!(Instant::now() < deadline, "session was not published");
            std::thread::sleep(Duration::from_millis(100));
            let sessions = manager.GetSessions()?;
            let found = (0..sessions.Size()?).find_map(|i| {
                let session = sessions.GetAt(i).ok()?;
                let details = properties(&session)?;
                let track = describe(&session, &details, true)?;
                (track.title == title && track.timeline.is_some())
                    .then_some((session, details, track))
            });
            if let Some(found) = found {
                break found;
            }
        };
        assert_eq!(track.album, "Album");
        assert!(track.previous && track.next);
        assert_eq!(track.shuffle, Some(false));
        assert_eq!(track.repeat, Some(Repeat::All));
        let line = track.timeline.unwrap();
        assert_eq!(
            (line.position, line.duration, line.seekable),
            (5_000, 60_000, true)
        );
        let age = chrono::Utc::now().timestamp_millis() - line.updated;
        assert!((-1_000..10_000).contains(&age), "timeline age {age} ms");
        let art = thumbnail(&details, Duration::from_secs(2)).expect("artwork");
        assert!(Art::decode(&art).is_some());

        let song = track.key();
        for (command, expected) in [
            (Command::Next, "next"),
            (Command::Previous, "previous"),
            (Command::PlayPause, "pause"),
            (
                Command::Seek {
                    track: song,
                    position: 42_000,
                },
                "seek 42000",
            ),
            (Command::Shuffle(true), "shuffle true"),
            (Command::Repeat(Repeat::One), "repeat 1"),
        ] {
            assert_eq!(send(&session, true, &command), Some(()), "{command:?}");
            assert_eq!(
                events.recv_timeout(Duration::from_secs(3)).as_deref(),
                Ok(expected)
            );
        }
        let stale = Command::Seek {
            track: song.wrapping_add(1),
            position: 1_000,
        };
        assert_eq!(send(&session, true, &stale), None);
        assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
        smtc.SetIsEnabled(false)?;
        player.Close()
    }

    #[test]
    #[ignore = "read-only SMTC discovery"]
    fn live_media_discovery_reports_only_counts() {
        use super::super::Apartment;
        let _apartment = Apartment::init().unwrap();
        let manager = wait_for(Manager::RequestAsync().unwrap(), Duration::from_secs(3)).unwrap();
        let sessions = manager.GetSessions().unwrap();
        let n = sessions.Size().unwrap();
        let matches = (0..n)
            .filter_map(|i| sessions.GetAt(i).ok()?.SourceAppUserModelId().ok())
            .filter(|id| is_spotify(&id.to_string()))
            .count();
        eprintln!("media_sessions={n} spotify_sessions={matches}");
    }

    #[test]
    fn media_without_a_title_is_unavailable() {
        assert_eq!(track("  \n", "Artist", "", true), None);
        let row = track("  Title  ", " Artist ", " Album ", true).unwrap();
        assert_eq!(
            (row.title.as_str(), row.artist.as_str(), row.album.as_str()),
            ("Title", "Artist", "Album")
        );
        assert_eq!(track("Title", "", "", false).unwrap().artist, "");
    }

    #[test]
    fn accepted_refused_and_stalled_requests_remain_distinct() {
        use std::sync::mpsc;
        let ready = |value| wait_for(IAsyncOperation::ready(Ok(value)), Duration::from_secs(1));
        assert_eq!(ready(true), Some(true));
        assert_eq!(ready(false), Some(false));
        let (release, wait) = mpsc::channel();
        let slow = IAsyncOperation::spawn(move || {
            let _ = wait.recv_timeout(Duration::from_secs(2));
            Ok(true)
        });
        assert!(wait_for(slow, Duration::from_millis(5)).is_none());
        let _ = release.send(());
    }
}
