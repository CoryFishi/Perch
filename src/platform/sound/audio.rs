//! Core Audio is used only on the worker's MTA thread. `mic` opens the capture streams.
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::ptr;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, EDataFlow, ERole,
    Endpoints::IAudioEndpointVolume, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, Interface, Owned, PWSTR};

use super::{
    AppVolume, Command, Output, Snapshot,
    calls::{Calls, Level},
    policy,
};

#[derive(Default)]
pub(super) struct Audio {
    devices: Option<IMMDeviceEnumerator>,
    input: Option<Endpoint>,
    output: Option<Endpoint>,
}

struct Endpoint {
    id: String,
    device: IMMDevice,
    volume: Option<IAudioEndpointVolume>,
}

impl Endpoint {
    // Follow default changes even when the mixer is closed. Keep the existing
    // volume interface while the same device remains healthy.
    fn update(slot: &mut Option<Self>, devices: &IMMDeviceEnumerator, flow: EDataFlow) -> bool {
        let Some((device, id)) = default_device(devices, flow, eConsole) else {
            return slot.take().is_some();
        };
        if let Some(endpoint) = slot.as_ref()
            && endpoint.id == id
            && endpoint.volume.is_some()
        {
            return false;
        }
        let changed = slot.as_ref().is_none_or(|endpoint| endpoint.id != id);
        let volume = unsafe { device.Activate(CLSCTX_ALL, None) }.ok();
        *slot = Some(Self { id, device, volume });
        changed
    }

    fn read<T>(&mut self, get: impl FnOnce(&IAudioEndpointVolume) -> Option<T>) -> Option<T> {
        let value = get(self.volume.as_ref()?);
        if value.is_none() {
            // The audio service or a driver may have restarted without an ID change.
            self.volume = None;
        }
        value
    }

    fn sessions(&self) -> Option<Vec<(AppVolume, ISimpleAudioVolume)>> {
        // Release the enumeration and all session references between scans.
        let manager: IAudioSessionManager2 =
            unsafe { self.device.Activate(CLSCTX_ALL, None) }.ok()?;
        let sessions = unsafe { manager.GetSessionEnumerator() }.ok()?;
        let count = unsafe { sessions.GetCount() }.ok()?;
        Some(
            (0..count)
                .filter_map(|index| {
                    let base = unsafe { sessions.GetSession(index) }.ok()?;
                    if unsafe { base.GetState() }.ok()? == AudioSessionStateExpired {
                        return None;
                    }
                    let session: IAudioSessionControl2 = base.cast().ok()?;
                    let volume: ISimpleAudioVolume = base.cast().ok()?;
                    let level = percentage(unsafe { volume.GetMasterVolume() }.ok()?)?;
                    let (identity, name) = session_name(&session)?;
                    let id = app_key(&self.id, &identity);
                    Some((AppVolume { id, name, level }, volume))
                })
                .collect(),
        )
    }
}

impl Audio {
    pub(super) fn refresh(&mut self, snapshot: &mut Snapshot, details: bool) {
        if self.devices.is_none() {
            self.devices =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        let Some(devices) = self.devices.as_ref() else {
            snapshot.mic_id = None;
            snapshot.mic_muted = None;
            snapshot.output_id = None;
            snapshot.master = None;
            snapshot.outputs.clear();
            snapshot.apps.clear();
            return;
        };
        Endpoint::update(&mut self.input, devices, eCapture);
        let changed = Endpoint::update(&mut self.output, devices, eRender);
        snapshot.mic_id = self.input.as_ref().map(|input| input.id.clone());
        snapshot.output_id = self.output.as_ref().map(|output| output.id.clone());
        snapshot.mic_muted = self.input.as_mut().and_then(|input| {
            input.read(|v| unsafe { v.GetMute() }.ok().map(|value| value.as_bool()))
        });
        snapshot.master = self.output.as_mut().and_then(|output| {
            output.read(|v| percentage(unsafe { v.GetMasterVolumeLevelScalar() }.ok()?))
        });
        if details || changed {
            snapshot.outputs =
                render_devices(devices, snapshot.output_id.as_deref()).unwrap_or_default();
            snapshot.apps = self
                .output
                .as_ref()
                .and_then(Endpoint::sessions)
                .map(|apps| grouped(apps.into_iter().map(|(row, _)| row)))
                .unwrap_or_default();
        }
        if self.input.is_none() && self.output.is_none() {
            self.devices = None;
        }
    }

    fn current_output(&self) -> Option<&Endpoint> {
        let output = self.output.as_ref()?;
        let (_, current) = default_device(self.devices.as_ref()?, eRender, eConsole)?;
        (output.id == current).then_some(output)
    }

    pub(super) fn set_master(&self, command: &Command, worker: &Snapshot) -> Option<()> {
        let output = self.current_output()?;
        let volume = output.volume.as_ref()?;
        let level = master_target(command, worker, &output.id)?;
        unsafe { volume.SetMasterVolumeLevelScalar(f32::from(level) / 100., ptr::null()) }.ok()?;
        let actual = percentage(unsafe { volume.GetMasterVolumeLevelScalar() }.ok()?)?;
        self.current_output()?;
        // Hardware volume steps can quantize the requested scalar.
        (actual.abs_diff(level) <= 1).then_some(())
    }

    pub(super) fn set_app(&self, id: &str, level: u8) -> Option<()> {
        let sessions = self.current_output()?.sessions()?;
        write_group(
            sessions.into_iter().map(|(row, v)| (row.id, v)),
            id,
            level,
            || self.current_output().is_some(),
            |volume, scalar| {
                unsafe { volume.SetMasterVolume(scalar, ptr::null()) }.ok()?;
                unsafe { volume.GetMasterVolume() }.ok()
            },
        )
        .then_some(())
    }

    /// None when Windows cannot say. Call apps may use any microphone.
    pub(super) fn calls(&self) -> Option<Calls> {
        let devices = self.devices.as_ref()?;
        let inputs = unsafe { devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) }.ok()?;
        let mut recorders = Vec::new();
        for index in 0..unsafe { inputs.GetCount() }.ok()? {
            // A device can disappear during the scan.
            let _ = unsafe { inputs.Item(index) }
                .ok()
                .and_then(|device| recording(&device, &mut recorders));
        }
        Some(Calls::from_recorders(&recorders))
    }

    /// Spotify on the default output, read now rather than from the last scan.
    pub(super) fn spotify_level(&self) -> Option<Level> {
        let output = self.current_output()?;
        let apps = grouped(output.sessions()?.into_iter().map(|(row, _)| row));
        let app = apps.into_iter().find(AppVolume::is_spotify)?;
        Some(Level {
            output: output.id.clone(),
            app: app.id,
            level: app.level,
        })
    }

    // The default output may have changed since the level was read.
    fn sessions_on(&self, output: &str) -> Option<Vec<(AppVolume, ISimpleAudioVolume)>> {
        let device = unsafe { self.devices.as_ref()?.GetDevice(&HSTRING::from(output)) }.ok()?;
        Endpoint {
            id: output.into(),
            device,
            volume: None,
        }
        .sessions()
    }

    pub(super) fn level_on(&self, place: &Level) -> Option<u8> {
        let rows = self.sessions_on(&place.output)?;
        grouped(rows.into_iter().map(|(row, _)| row))
            .into_iter()
            .find(|app| app.id == place.app)
            .map(|app| app.level)
    }

    pub(super) fn set_level_on(&self, place: &Level, level: u8) {
        for (row, volume) in self.sessions_on(&place.output).unwrap_or_default() {
            if row.id == place.app {
                let scalar = f32::from(level.min(100)) / 100.;
                let _ = unsafe { volume.SetMasterVolume(scalar, ptr::null()) };
            }
        }
    }

    pub(super) fn set_mic(&self, command: &Command, worker: &Snapshot) -> Option<()> {
        let input = self.input.as_ref()?;
        let devices = self.devices.as_ref()?;
        let (_, id) = default_device(devices, eCapture, eConsole)?;
        if input.id != id {
            return None;
        }
        let volume = input.volume.as_ref()?;
        let actual = unsafe { volume.GetMute() }.ok()?.as_bool();
        let target = mic_target(command, worker, (&id, actual))?;
        unsafe { volume.SetMute(target, ptr::null()) }.ok()?;
        let verified = unsafe { volume.GetMute() }.ok()?.as_bool();
        let (_, current) = default_device(devices, eCapture, eConsole)?;
        (verified == target && current == id).then_some(())
    }

    pub(super) fn select(&self, id: &str) -> Option<()> {
        let devices = self.devices.as_ref()?;
        if !can_select(&render_devices(devices, None)?, id) {
            return None;
        }
        policy::select(id, |role| {
            default_device(devices, eRender, role).is_some_and(|(_, current)| current == id)
        })
    }
}

fn recording(device: &IMMDevice, found: &mut Vec<(u32, String)>) -> Option<()> {
    let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
    let sessions = unsafe { manager.GetSessionEnumerator() }.ok()?;
    for index in 0..unsafe { sessions.GetCount() }.ok()? {
        let Ok(session) = (unsafe { sessions.GetSession(index) }) else {
            continue;
        };
        if unsafe { session.GetState() }.ok() != Some(AudioSessionStateActive) {
            continue;
        }
        let id = session
            .cast::<IAudioSessionControl2>()
            .and_then(|session| unsafe { session.GetProcessId() });
        if let Ok(id) = id
            && let Some(path) = process_path(id)
        {
            found.push((id, path));
        }
    }
    Some(())
}

fn default_device(
    devices: &IMMDeviceEnumerator,
    flow: EDataFlow,
    role: ERole,
) -> Option<(IMMDevice, String)> {
    let device = unsafe { devices.GetDefaultAudioEndpoint(flow, role) }.ok()?;
    let id = unsafe { take_string(device.GetId().ok()?) }?;
    Some((device, id))
}

fn render_devices(devices: &IMMDeviceEnumerator, selected: Option<&str>) -> Option<Vec<Output>> {
    let active = unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }.ok()?;
    let count = unsafe { active.GetCount() }.ok()?;
    let mut rows: Vec<_> = (0..count)
        .filter_map(|i| {
            let device = unsafe { active.Item(i) }.ok()?;
            let id = unsafe { take_string(device.GetId().ok()?) }?;
            let selected = selected == Some(id.as_str());
            let name = friendly_name(&device).unwrap_or_else(|| format!("Output {}", i + 1));
            Some(Output { id, name, selected })
        })
        .collect();
    rows.sort_by_cached_key(|device| (device.name.to_lowercase(), device.id.clone()));
    Some(rows)
}

fn friendly_name(device: &IMMDevice) -> Option<String> {
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    let value = unsafe { store.GetValue(&PKEY_Device_FriendlyName) }.ok()?;
    // windows-rs implements Display and Drop for PROPVARIANT.
    let name = value.to_string();
    (!name.trim().is_empty()).then_some(name)
}

/// The argument must be a null-terminated string owned by the caller and
/// allocated with the COM task allocator, as returned by Core Audio.
unsafe fn take_string(value: PWSTR) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let text = unsafe { value.to_string() };
    unsafe { CoTaskMemFree(Some(value.as_ptr().cast())) };
    text.ok().filter(|text| !text.trim().is_empty())
}

fn session_name(session: &IAudioSessionControl2) -> Option<(String, String)> {
    if unsafe { session.IsSystemSoundsSession() } == S_OK {
        return Some(("system".into(), "System sounds".into()));
    }
    let pid = unsafe { session.GetProcessId() }.ok()?;
    if let Some(path) = process_path(pid) {
        let mut name = Path::new(&path).file_stem()?.to_string_lossy().into_owned();
        if let Some(first) = name.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        return Some((path, name));
    }
    // Elevated or sandboxed apps may deny even limited process queries.
    // Keep their sessions separate instead of merging arbitrary display names.
    let identity = unsafe { take_string(session.GetSessionIdentifier().ok()?) }?;
    let name = unsafe { session.GetDisplayName().ok().and_then(|s| take_string(s)) }
        .filter(|name| !name.starts_with('@'))
        .unwrap_or_else(|| format!("App {pid}"));
    Some((identity, name))
}

fn process_path(pid: u32) -> Option<String> {
    let mut path = [0; 1024];
    let mut len = path.len() as u32;
    unsafe {
        let handle = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        QueryFullProcessImageNameW(
            *handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
    }
    String::from_utf16(&path[..len as usize]).ok()
}

// Keep executable paths out of UI data. A stale slider handle must not target
// the same app running on a different device.
fn app_key(endpoint: &str, identity: &str) -> String {
    let mut hash = DefaultHasher::new();
    (endpoint, identity.to_lowercase()).hash(&mut hash);
    format!("{:016x}", hash.finish())
}

fn can_select(outputs: &[Output], id: &str) -> bool {
    !id.is_empty() && !id.contains('\0') && outputs.iter().any(|output| output.id == id)
}

fn write_group<T>(
    sessions: impl Iterator<Item = (String, T)>,
    id: &str,
    level: u8,
    output_is_current: impl Fn() -> bool,
    mut set: impl FnMut(T, f32) -> Option<f32>,
) -> bool {
    let level = level.min(100);
    let mut matched = false;
    let mut verified = true;
    for (key, volume) in sessions {
        if key == id {
            // Enumerating an app's sessions can outlast a default-device change.
            // Revalidate immediately before each write, including the first.
            if !output_is_current() {
                return false;
            }
            matched = true;
            let actual = set(volume, f32::from(level) / 100.);
            verified &= actual.and_then(percentage) == Some(level);
        }
    }
    matched && output_is_current() && verified
}

fn grouped(sessions: impl Iterator<Item = AppVolume>) -> Vec<AppVolume> {
    let mut apps = HashMap::<String, AppVolume>::new();
    for session in sessions {
        apps.entry(session.id.clone())
            .and_modify(|app| app.level = app.level.max(session.level))
            .or_insert(session);
    }
    let mut apps: Vec<_> = apps.into_values().collect();
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    apps
}

fn percentage(value: f32) -> Option<u8> {
    value
        .is_finite()
        .then(|| (value.clamp(0.0, 1.0) * 100.).round() as u8)
}

// Compare the user's original intent against both the worker's latest observation
// and a fresh read. Never derive the requested action from a newer mute state.
fn mic_target(cmd: &Command, worker: &Snapshot, current: (&str, bool)) -> Option<bool> {
    let Command::SetMic {
        id,
        expected_muted,
        muted,
    } = cmd
    else {
        return None;
    };
    let shown = (id.as_str(), *expected_muted);
    let latest = worker.mic_id.as_deref().zip(worker.mic_muted);
    (!id.is_empty() && latest == Some(shown) && current == shown).then_some(*muted)
}

fn master_target(cmd: &Command, worker: &Snapshot, current: &str) -> Option<u8> {
    let Command::SetMaster { id, level } = cmd else {
        return None;
    };
    worker.master?;
    (!id.is_empty() && worker.output_id.as_ref() == Some(id) && current == id)
        .then_some((*level).min(100))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "changes only a new, nonpersistent silent session for this test executable"]
    fn silent_local_app_volume_round_trip() -> anyhow::Result<()> {
        use windows::Win32::Media::Audio::{
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_NOPERSIST, IAudioClient,
        };
        let _apartment = super::super::Apartment::init().expect("Windows COM apartment");
        let mut audio = Audio::default();
        let mut state = Snapshot::default();
        audio.refresh(&mut state, true);
        let out = audio.current_output().expect("Default output");
        let path = process_path(std::process::id()).expect("Test process path");
        let id = app_key(&out.id, &path);
        assert!(
            !state.apps.iter().any(|a| a.id == id),
            "There is already a session from this test binary"
        );
        let guid = windows::core::GUID::from_u128(uuid::Uuid::new_v4().as_u128());
        // SAFETY: create a new GUID-scoped shared render session. It is never
        // started. GetMixFormat returns storage freed with the COM allocator.
        let (client, volume) = unsafe {
            let client: IAudioClient = out.device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let init = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_NOPERSIST,
                0,
                0,
                format,
                Some(&guid),
            );
            CoTaskMemFree(Some(format.cast()));
            init?;
            let volume: ISimpleAudioVolume = client.GetService()?;
            (client, volume)
        };
        audio.refresh(&mut state, true);
        let before = state
            .apps
            .iter()
            .find(|a| a.id == id)
            .expect("Test session missing")
            .level;
        let change = if before == 37 { 61 } else { 37 };
        assert_eq!(
            audio
                .current_output()
                .unwrap()
                .sessions()
                .unwrap()
                .into_iter()
                .filter(|(row, _)| row.id == id)
                .count(),
            1
        );
        for level in [change, before] {
            audio.set_app(&id, level).expect("Set silent test volume");
            // SAFETY: the volume interface is from our own client on this thread.
            assert_eq!(
                percentage(unsafe { volume.GetMasterVolume()? }),
                Some(level)
            );
            audio.refresh(&mut state, true);
            assert!(
                state
                    .apps
                    .iter()
                    .any(|app| app.id == id && app.level == level)
            );
        }
        // Calls restore a level by output, even one that is no longer the default.
        let place = Level {
            output: state.output_id.clone().expect("Default output"),
            app: id,
            level: before,
        };
        for level in [change, before] {
            audio.set_level_on(&place, level);
            assert_eq!(audio.level_on(&place), Some(level));
        }
        let gone = Level {
            output: "missing".into(),
            ..place
        };
        assert_eq!(audio.level_on(&gone), None);
        drop(volume);
        drop(client);
        Ok(())
    }

    #[test]
    fn mixer_groups_by_identity_uses_highest_level_and_sorts_stably() {
        let volume = |id: &str, name: &str, level| AppVolume {
            id: id.into(),
            name: name.into(),
            level,
        };
        let sessions = [
            volume("b", "Player", 15),
            volume("a", "Player", 0),
            volume("c", "browser", 10),
            volume("b", "Player", 32),
        ];
        let expected = vec![
            volume("c", "browser", 10),
            volume("a", "Player", 0),
            volume("b", "Player", 32),
        ];
        assert_eq!(grouped(sessions.iter().cloned()), expected);
        assert_eq!(grouped(sessions.into_iter().rev()), expected);
    }

    #[test]
    fn missing_devices_are_distinct_from_zero_volume_and_unmuted() {
        let empty = Snapshot::default();
        assert_eq!(
            (empty.mic_muted, empty.master, empty.track),
            (None, None, None)
        );
        assert_eq!(percentage(f32::NAN), None);
        assert_eq!(percentage(f32::INFINITY), None);
        assert_eq!(percentage(0.0), Some(0));
        assert_eq!(percentage(0.529), Some(53));
        assert_eq!(percentage(1.0001), Some(100));
    }

    #[test]
    fn queued_mic_click_cannot_unmute_after_a_worker_refresh_or_hardware_change() {
        let shown = Snapshot {
            mic_id: Some("usb".into()),
            mic_muted: Some(false),
            ..Snapshot::default()
        };
        let mute = shown.toggle_mic().unwrap();
        let mut worker = shown;
        assert_eq!(mic_target(&mute, &worker, ("usb", false)), Some(true));
        assert_eq!(mic_target(&mute, &worker, ("usb", true)), None);
        worker.mic_muted = Some(true);
        assert_eq!(mic_target(&mute, &worker, ("usb", true)), None);
        let unmute = worker.toggle_mic().unwrap();
        assert_eq!(mic_target(&unmute, &worker, ("usb", true)), Some(false));
        assert_eq!(mic_target(&unmute, &worker, ("jack", true)), None);
        worker.mic_id = Some("jack".into());
        assert_eq!(mic_target(&unmute, &worker, ("jack", true)), None);
        assert_eq!(mic_target(&unmute, &worker, ("usb", true)), None);
        assert_eq!(
            mic_target(&unmute, &Snapshot::default(), ("usb", true)),
            None
        );
    }

    #[test]
    fn queued_master_drag_keeps_the_original_output_identity() {
        let shown = Snapshot {
            output_id: Some("monitor".into()),
            master: Some(7),
            ..Snapshot::default()
        };
        let drag = shown.set_master(80).unwrap();
        let mut worker = shown;
        assert_eq!(master_target(&drag, &worker, "monitor"), Some(80));
        assert_eq!(master_target(&drag, &worker, "headphones"), None);
        worker.output_id = Some("headphones".into());
        assert_eq!(master_target(&drag, &worker, "headphones"), None);
        assert_eq!(master_target(&drag, &worker, "monitor"), None);
        assert_eq!(master_target(&drag, &Snapshot::default(), "monitor"), None);
    }

    #[test]
    fn group_ids_are_scoped_to_an_executable_and_endpoint() {
        let app = app_key("speakers", r"C:\tools\Player.exe");
        assert_eq!(app, app_key("speakers", r"c:\TOOLS\player.exe"));
        assert_ne!(app, app_key("headphones", r"C:\tools\Player.exe"));
        assert_ne!(app, app_key("speakers", r"D:\tools\Player.exe"));
        assert!(!app.contains("tools"));
    }

    #[test]
    fn output_must_still_be_an_active_render_endpoint() {
        let outputs = [Output {
            id: "active".into(),
            name: "speakers".into(),
            selected: false,
        }];
        assert!(!can_select(&outputs, "unplugged"));
        assert!(!can_select(&outputs, "active\0suffix"));
        assert!(!can_select(&outputs, "speakers"));
        assert!(can_select(&outputs, "active"));
    }

    #[test]
    fn app_drag_aborts_when_output_changed_during_session_scan() {
        let scanned = [("app".to_owned(), 1)];
        let mut writes = 0;
        let confirmed = write_group(
            scanned.into_iter(),
            "app",
            40,
            || false,
            |_, level| {
                writes += 1;
                Some(level)
            },
        );
        assert_eq!(writes, 0);
        assert!(!confirmed);
    }

    #[test]
    fn output_change_during_write_stops_remaining_sessions_and_invalidates_readback() {
        use std::cell::Cell;
        for count in [1, 2] {
            let current = Cell::new(true);
            let mut writes = 0;
            let sessions = (0..count).map(|n| ("app".to_owned(), n));
            let confirmed = write_group(
                sessions,
                "app",
                40,
                || current.get(),
                |_, level| {
                    writes += 1;
                    current.set(false);
                    Some(level)
                },
            );
            assert_eq!(writes, 1);
            assert!(!confirmed);
        }
    }

    #[test]
    fn writes_every_group_member_and_checks_actual_level() {
        let sessions = || [("one".to_owned(), 1), ("two".into(), 2), ("one".into(), 3)].into_iter();
        let mut writes = vec![];
        assert!(write_group(
            sessions(),
            "one",
            75,
            || true,
            |key, scalar| {
                writes.push((key, scalar));
                Some(scalar)
            }
        ));
        assert_eq!(writes, [(1, 0.75), (3, 0.75)]);
        assert!(!write_group(
            sessions(),
            "gone",
            50,
            || true,
            |_, _| panic!("unexpected write")
        ));
        assert!(!write_group(
            sessions(),
            "one",
            70,
            || true,
            |_, _| Some(0.0)
        ));
        assert!(!write_group(sessions(), "two", 0, || true, |_, _| None));
        assert!(write_group(
            sessions(),
            "two",
            255,
            || true,
            |_, value| (value == 1.0).then_some(value)
        ));
    }
}
