//! Records speech while the user dictates. Nothing is written to disk.
use super::sound::Apartment;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, Endpoints::IAudioEndpointVolume,
    IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    WAVE_FORMAT_PCM, WAVEFORMATEX, eCapture, eConsole,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, STGM_READ};

/// Mono samples per second, as T3 expects.
pub const RATE: u32 = 16_000;
const LONGEST: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_millis(80);
const FAILED: &str = "Windows couldn’t start the microphone.";

const RUNNING: u8 = 0;
const FINISH: u8 = 1;
const DISCARD: u8 = 2;

#[derive(Debug, Clone)]
pub enum Update {
    /// Loudness since the last update, from 0 to 1.
    Level(f32),
    /// Little-endian 16-bit samples, or why there are none.
    Done(Result<Arc<Vec<u8>>, &'static str>),
}

/// Dropping this discards the recording.
#[derive(Debug)]
pub struct Recording(Arc<AtomicU8>);
impl Recording {
    /// Ends the recording. `Update::Done` follows.
    pub fn finish(&self) {
        let _ = self
            .0
            .compare_exchange(RUNNING, FINISH, Ordering::AcqRel, Ordering::Acquire);
    }
    /// A recording with no microphone behind it.
    pub fn simulated() -> Self {
        Self(Arc::default())
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        // Once finished, the audio is already on its way.
        let _ = self
            .0
            .compare_exchange(RUNNING, DISCARD, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// Tries microphones in the order of `wanted`. An empty name stands for the
/// Windows default, which is also the last resort.
pub fn record(
    wanted: impl FnOnce() -> Vec<String> + Send + 'static,
    updates: impl Fn(Update) + Send + 'static,
) -> Recording {
    let state = Arc::new(AtomicU8::new(RUNNING));
    let shared = state.clone();
    let _ = std::thread::Builder::new()
        .name("Perch microphone".into())
        .spawn(move || {
            let result = match Apartment::init() {
                Some(_apartment) => capture(&wanted(), &shared, &updates),
                None => Err(FAILED),
            };
            if shared.load(Ordering::Acquire) != DISCARD {
                updates(Update::Done(result.map(Arc::new)));
            }
        });
    Recording(state)
}

fn choose(wanted: &[String]) -> Option<IMMDevice> {
    // SAFETY: COM calls on an initialized thread. The wrappers own every result.
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let default = || devices.GetDefaultAudioEndpoint(eCapture, eConsole).ok();
        let list = devices
            .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
            .ok()?;
        let named: Vec<(String, IMMDevice)> = (0..list.GetCount().ok()?)
            .filter_map(|i| {
                let device = list.Item(i).ok()?;
                let name = device
                    .OpenPropertyStore(STGM_READ)
                    .ok()?
                    .GetValue(&PKEY_Device_FriendlyName)
                    .ok()?
                    .to_string();
                Some((name, device))
            })
            .collect();
        wanted
            .iter()
            .find_map(|label| {
                if label.is_empty() {
                    return default();
                }
                named
                    .iter()
                    .find(|(name, _)| matches(label, name))
                    .map(|(_, device)| device.clone())
            })
            .or_else(default)
    }
}

/// Browsers add the USB identifier after the name Windows shows.
fn matches(label: &str, name: &str) -> bool {
    !name.is_empty()
        && label
            .strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(" ("))
}

fn capture(
    wanted: &[String],
    state: &AtomicU8,
    updates: &impl Fn(Update),
) -> Result<Vec<u8>, &'static str> {
    let device = choose(wanted).ok_or("Connect a microphone to dictate.")?;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // SAFETY: the format outlives Initialize. Each captured buffer is copied
    // before it is released, and the sizes follow the format above.
    unsafe {
        let muted = device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .and_then(|v| v.GetMute())
            .is_ok_and(|m| m.as_bool());
        if muted {
            return Err("Your microphone is muted. Unmute it in Sound to dictate.");
        }
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|_| FAILED)?;
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                10_000_000,
                0,
                &format,
                None,
            )
            .map_err(|e| {
                if e.code() == E_ACCESSDENIED {
                    "Windows is blocking the microphone. Allow desktop apps in its privacy settings."
                } else {
                    FAILED
                }
            })?;
        let input: IAudioCaptureClient = client.GetService().map_err(|_| FAILED)?;
        client.Start().map_err(|_| FAILED)?;
        let started = Instant::now();
        let mut audio = Vec::new();
        let mut heard = false;
        let lost = loop {
            // Read once more after a finish so the last word is kept.
            let ending = state.load(Ordering::Acquire) != RUNNING;
            let from = audio.len();
            let ok = drain(&input, &mut audio).is_ok();
            let peak = audio[from..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b).unsigned_abs())
                .max()
                .unwrap_or(0);
            heard |= peak > 40;
            if ending || !ok || started.elapsed() >= LONGEST {
                break !ok;
            }
            updates(Update::Level(loudness(peak)));
            std::thread::sleep(POLL);
        };
        let _ = client.Stop();
        if audio.len() < RATE as usize / 5 {
            return Err(if lost {
                "The microphone was disconnected."
            } else {
                "That was too short to transcribe."
            });
        }
        if !heard {
            return Err("The microphone picked up no sound. Check its switch or level.");
        }
        Ok(audio)
    }
}

unsafe fn drain(input: &IAudioCaptureClient, audio: &mut Vec<u8>) -> windows::core::Result<()> {
    unsafe {
        while input.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            input.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let bytes = frames as usize * 2;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                audio.resize(audio.len() + bytes, 0);
            } else {
                audio.extend_from_slice(std::slice::from_raw_parts(data, bytes));
            }
            input.ReleaseBuffer(frames)?;
        }
    }
    Ok(())
}

/// Quiet speech should still move the meter, so follow decibels.
fn loudness(peak: u16) -> f32 {
    let decibels = 20. * (f32::from(peak).max(1.) / 32768.).log10();
    ((decibels + 52.) / 46.).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn microphone_choices_match_the_labels_t3_saves() {
        let name = "Microphone (Shure MV7)";
        assert!(matches("Microphone (Shure MV7) (14ed:1012)", name));
        assert!(matches(name, name));
        assert!(!matches("Microphone (Shure MV7+) (14ed:1019)", name));
        assert!(!matches("Microphone", name));
        assert!(!matches("Microphone (Shure MV7)", ""));
    }
    #[test]
    fn loudness_covers_whispers_and_clipping() {
        assert_eq!(loudness(0), 0.);
        assert!(loudness(700) > 0.3);
        assert_eq!(loudness(32768), 1.);
    }
    #[test]
    fn dropping_a_recording_discards_it_unless_it_was_finished() {
        let recording = Recording::simulated();
        let state = recording.0.clone();
        drop(recording);
        assert_eq!(state.load(Ordering::Acquire), DISCARD);
        let recording = Recording::simulated();
        let state = recording.0.clone();
        recording.finish();
        drop(recording);
        assert_eq!(state.load(Ordering::Acquire), FINISH);
    }
}
