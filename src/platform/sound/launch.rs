//! Shell extensions can take seconds and may require a single-threaded apartment.
//! Allow one launch at a time, with no idle launcher or queued extra launches.
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
use windows_sys::core::w;

pub(super) enum Target {
    Spotify,
    SoundSettings,
}

#[derive(Default)]
pub(super) struct Launcher {
    pending: Option<Pending>,
}

type LaunchResult = Result<(), &'static str>;

struct Pending {
    reply: Receiver<LaunchResult>,
    warn_at: Option<Instant>,
}

impl Launcher {
    pub(super) fn open(&mut self, target: Target) -> LaunchResult {
        self.start(move || execute(target))
    }

    fn start(&mut self, action: impl FnOnce() -> LaunchResult + Send + 'static) -> LaunchResult {
        if self.pending.is_some() {
            return Err("Windows is still handling the previous launch.");
        }
        let (send, reply) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("Perch shell".into())
            .spawn(move || {
                let result = in_sta(action);
                let _ = send.send(result);
            })
            .map_err(|_| "Couldn’t start the Windows launcher.")?;
        self.pending = Some(Pending {
            reply,
            warn_at: Some(Instant::now() + Duration::from_secs(5)),
        });
        Ok(())
    }

    pub(super) fn poll(&mut self, now: Instant) -> Option<&'static str> {
        let pending = self.pending.as_mut()?;
        let error = match pending.reply.try_recv() {
            Ok(result) => result.err(),
            Err(TryRecvError::Disconnected) => Some("The Windows launcher stopped unexpectedly."),
            Err(TryRecvError::Empty) => {
                if pending.warn_at.is_some_and(|deadline| now >= deadline) {
                    pending.warn_at = None;
                    return Some("Windows hasn’t confirmed the launch yet.");
                }
                return None;
            }
        };
        self.pending = None;
        error
    }
}

fn in_sta(action: impl FnOnce() -> LaunchResult) -> LaunchResult {
    struct Sta;
    impl Drop for Sta {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
        .ok()
        .map_err(|_| "Couldn’t initialize the Windows launcher.")?;
    let _sta = Sta;
    action()
}

fn execute(target: Target) -> LaunchResult {
    let (uri, error) = match target {
        Target::Spotify => (w!("spotify:"), "Couldn’t open Spotify."),
        Target::SoundSettings => (w!("ms-settings:sound"), "Couldn’t open Sound settings."),
    };
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w!("open"),
            uri,
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    ((result as isize) > 32).then_some(()).ok_or(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::Win32::System::Com::{
        APTTYPE, APTTYPE_MAINSTA, APTTYPE_STA, APTTYPEQUALIFIER, CoGetApartmentType,
    };

    fn completion(launcher: &mut Launcher) -> Option<&'static str> {
        let deadline = Instant::now() + Duration::from_secs(3);
        while launcher.pending.is_some() {
            let now = Instant::now();
            assert!(now < deadline, "STA did not return a launch result");
            if let Some(error) = launcher.poll(now) {
                return Some(error);
            }
            std::thread::yield_now();
        }
        None
    }

    #[test]
    fn slow_shell_handler_runs_on_a_separate_sta_and_reports_its_error() {
        let mut launcher = Launcher::default();
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        launcher
            .start(move || {
                let mut kind = APTTYPE::default();
                let mut qualifier = APTTYPEQUALIFIER::default();
                unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }
                    .map_err(|_| "no apartment")?;
                started.send((std::thread::current().id(), kind)).unwrap();
                wait.recv_timeout(Duration::from_secs(3))
                    .map_err(|_| "caller blocked")?;
                Err("simulated launch failure")
            })
            .unwrap();
        let (thread_id, kind) = ready.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_ne!(thread_id, std::thread::current().id());
        assert!(matches!(kind, APTTYPE_STA | APTTYPE_MAINSTA));
        assert!(launcher.poll(Instant::now()).is_none());
        assert!(
            launcher
                .start(|| panic!("unexpected second launch"))
                .is_err()
        );
        let later = Instant::now() + Duration::from_secs(10);
        assert!(
            launcher.poll(later).is_some(),
            "slow handler should be reported"
        );
        assert!(launcher.poll(later).is_none(), "report a slow handler once");
        assert!(
            launcher
                .start(|| panic!("do not accumulate stalled launchers"))
                .is_err()
        );
        release.send(()).unwrap();
        assert_eq!(completion(&mut launcher), Some("simulated launch failure"));
        assert!(launcher.pending.is_none());
        launcher.start(|| Ok(())).unwrap();
        assert_eq!(completion(&mut launcher), None);
    }
}
