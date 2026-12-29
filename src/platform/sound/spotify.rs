//! Only inspect metadata or send commands after a Spotify source ID match.
use super::Track;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows_core::RuntimeType;
use windows_future::IAsyncOperation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Toggle,
    Play,
    Pause,
    Next,
}

fn action(next: bool, playing: bool, available: impl Fn(Action) -> bool) -> Option<Action> {
    if next {
        return available(Action::Next).then_some(Action::Next);
    }
    if available(Action::Toggle) {
        return Some(Action::Toggle);
    }
    let explicit = if playing { Action::Pause } else { Action::Play };
    available(explicit).then_some(explicit)
}

#[derive(Default)]
pub(super) struct Spotify {
    manager: Option<Manager>,
    retry: Option<Instant>,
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

    pub(super) fn read(&mut self) -> Option<Track> {
        let (session, playing) = self.session()?;
        let properties = wait_for(
            session.TryGetMediaPropertiesAsync().ok()?,
            Duration::from_millis(350),
        )?;
        let title = properties.Title().ok()?.to_string();
        let artist = properties.Artist().unwrap_or_default().to_string();
        track(&title, &artist, playing)
    }

    pub(super) fn control(&mut self, next: bool) -> Option<()> {
        let (session, playing) = self.session()?;
        let controls = session.GetPlaybackInfo().ok()?.Controls().ok()?;
        let selected = action(next, playing, |candidate| {
            match candidate {
                Action::Next => controls.IsNextEnabled(),
                Action::Toggle => controls.IsPlayPauseToggleEnabled(),
                Action::Play => controls.IsPlayEnabled(),
                Action::Pause => controls.IsPauseEnabled(),
            }
            .unwrap_or(false)
        })?;
        let operation = match selected {
            Action::Next => session.TrySkipNextAsync(),
            Action::Toggle => session.TryTogglePlayPauseAsync(),
            Action::Play => session.TryPlayAsync(),
            Action::Pause => session.TryPauseAsync(),
        };
        wait_for(operation.ok()?, Duration::from_millis(750))?.then_some(())
    }
}

// An unresponsive media app must never indefinitely block the mic control.
// A timed out command has an unknown outcome. Never dispatch it a second time.
fn wait_for<T: RuntimeType + Send + 'static>(
    operation: IAsyncOperation<T>,
    limit: Duration,
) -> Option<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    operation
        .when(move |result| {
            let _ = tx.send(result);
        })
        .ok()?;
    match rx.recv_timeout(limit) {
        Ok(result) => result.ok(),
        Err(_) => {
            let _ = operation.Cancel();
            None
        }
    }
}

fn track(title: &str, artist: &str, playing: bool) -> Option<Track> {
    let title = title.trim();
    (!title.is_empty()).then(|| Track {
        title: title.into(),
        artist: artist.trim().into(),
        playing,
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
        assert_eq!(action(true, true, |_| true), Some(Next));
        assert_eq!(action(true, false, |a| a == Play), None);
        assert_eq!(action(false, true, |_| true), Some(Toggle));
        assert_eq!(action(false, true, |a| a == Pause), Some(Pause));
        assert_eq!(action(false, false, |a| a == Play), Some(Play));
        assert_eq!(action(false, false, |a| a == Pause), None);
        assert_eq!(action(false, true, |a| a == Play), None);
        assert_eq!(action(false, true, |_| false), None);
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
        assert_eq!(track("  \n", "Artist", true), None);
        let row = track("  Title  ", " Artist ", true).unwrap();
        assert_eq!(
            (row.title.as_str(), row.artist.as_str(), row.playing),
            ("Title", "Artist", true)
        );
        assert_eq!(track("Title", "", false).unwrap().artist, "");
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
