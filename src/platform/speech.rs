//! Reads text aloud on this PC, with a Windows voice or a downloaded one.
pub mod download;
mod kokoro;
mod player;

use super::sound::Apartment;
use player::Player;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    time::Duration,
};
use tokio::sync::oneshot;
use windows::Win32::Media::Speech::{
    IEnumSpObjectTokens, ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SPF_ASYNC,
    SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPRS_DONE, SPVOICESTATUS, SpObjectToken,
    SpObjectTokenCategory, SpVoice,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::{HSTRING, PCWSTR, PWSTR};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    /// Kept in settings. Empty for the Windows default.
    pub id: String,
    pub name: String,
    pub detail: String,
}

/// Voices that need the download, by the name of their file in it.
pub const NATURAL: [(&str, &str, &str); 6] = [
    ("af_heart", "Heart", "American woman"),
    ("af_bella", "Bella", "American woman"),
    ("am_michael", "Michael", "American man"),
    ("am_puck", "Puck", "American man"),
    ("bf_emma", "Emma", "British woman"),
    ("bm_george", "George", "British man"),
];

pub fn natural(id: &str) -> Option<&'static str> {
    NATURAL.iter().find(|v| v.0 == id).map(|v| v.1)
}

const CLASSIC: &str = r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices";
const MODERN: &str = r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech_OneCore\Voices";

/// The voices installed in Windows.
pub fn installed() -> Vec<Voice> {
    // Its own thread, so the caller's COM setup doesn't matter.
    std::thread::spawn(|| {
        let Some(_apartment) = Apartment::init() else {
            return Vec::new();
        };
        let mut found: Vec<Voice> = Vec::new();
        for list in [MODERN, CLASSIC] {
            for voice in voices_in(list).unwrap_or_default() {
                // The same voice is often in both lists.
                if !found.iter().any(|v| v.name == voice.name) {
                    found.push(voice)
                }
            }
        }
        found
    })
    .join()
    .unwrap_or_default()
}

fn owned(text: PWSTR) -> Option<String> {
    // SAFETY: SAPI hands over a terminated string that the caller frees.
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

fn voices_in(category: &str) -> windows::core::Result<Vec<Voice>> {
    let mut found = Vec::new();
    // SAFETY: COM is initialized on this thread and every output is local.
    unsafe {
        let list: ISpObjectTokenCategory =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
        list.SetId(&HSTRING::from(category), false)?;
        let tokens: IEnumSpObjectTokens = list.EnumTokens(PCWSTR::null(), PCWSTR::null())?;
        let mut count = 0;
        tokens.GetCount(&mut count)?;
        for i in 0..count {
            let token = tokens.Item(i)?;
            let (Some(id), Some(title)) = (
                token.GetId().ok().and_then(owned),
                token.GetStringValue(PCWSTR::null()).ok().and_then(owned),
            ) else {
                continue;
            };
            let (name, detail) = describe(&title);
            found.push(Voice { id, name, detail })
        }
    }
    Ok(found)
}

/// "Microsoft Zira Desktop - English (United States)" is Zira.
fn describe(title: &str) -> (String, String) {
    let (name, detail) = title.split_once(" - ").unwrap_or((title, ""));
    let name = name.strip_prefix("Microsoft ").unwrap_or(name);
    let name = name.strip_suffix(" Desktop").unwrap_or(name);
    (name.to_owned(), detail.to_owned())
}

/// How something is read.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// An unknown voice means the Windows default.
    pub voice: String,
    /// Times the voice's own speed.
    pub rate: f32,
}

/// Windows counts from -10 to 10, where ten is three times as fast.
fn windows_rate(rate: f32) -> i32 {
    (10.0 * rate.ln() / 3f32.ln()).round().clamp(-10.0, 10.0) as i32
}

enum Order {
    /// The last part is dropped once it has been read or cut off.
    Say(u64, String, Reading, oneshot::Sender<()>),
    Stop,
    Warm,
    /// From the natural voice, for the request with this number.
    Audio(u64, Vec<i16>),
    /// That was all the audio.
    Made(u64),
    /// It couldn't read this much, so a Windows voice does.
    Failed(u64, String, f32),
    Quit,
}

/// Dropping this stops the voice.
#[derive(Debug)]
pub struct Speaker {
    orders: Sender<Order>,
    /// Audio for anything but the newest request is dropped.
    turn: Arc<AtomicU64>,
}

impl Speaker {
    /// `files` is where the natural voices are kept.
    pub fn new(files: PathBuf) -> Self {
        let (orders, inbox) = mpsc::channel();
        let turn = Arc::new(AtomicU64::new(0));
        let (back, now) = (orders.clone(), turn.clone());
        let _ = std::thread::Builder::new()
            .name("Perch voice".into())
            .spawn(move || {
                let Some(_apartment) = Apartment::init() else {
                    return;
                };
                let windows = WindowsVoice::new();
                let mut engine: Option<Sender<kokoro::Job>> = None;
                let mut player: Option<Player> = None;
                let mut reading_out: Option<oneshot::Sender<()>> = None;
                // The natural voice is still making audio.
                let mut making = false;
                loop {
                    let order = if player.is_some() || reading_out.is_some() {
                        match inbox.recv_timeout(Duration::from_millis(250)) {
                            Err(RecvTimeoutError::Timeout) => {
                                // Let go of the output once it has gone quiet.
                                player = player.filter(|p| !p.finished());
                                if player.is_none() && !making && !windows.speaking() {
                                    reading_out = None
                                }
                                continue;
                            }
                            other => other.unwrap_or(Order::Quit),
                        }
                    } else {
                        inbox.recv().unwrap_or(Order::Quit)
                    };
                    let mut ask = |job| {
                        let engine = engine.get_or_insert_with(|| {
                            kokoro::start(files.clone(), back.clone(), now.clone())
                        });
                        engine.send(job).is_ok()
                    };
                    match order {
                        Order::Say(turn, text, reading, done) => {
                            player = None;
                            windows.stop();
                            reading_out = Some(done);
                            making = natural(&reading.voice).is_some();
                            let rate = reading.rate;
                            if natural(&reading.voice).is_none() {
                                windows.say(&text, &reading.voice, rate)
                            } else if !ask(kokoro::Job::Say(turn, text.clone(), reading)) {
                                engine = None;
                                making = false;
                                windows.say(&text, "", rate)
                            }
                        }
                        Order::Stop => {
                            player = None;
                            windows.stop();
                            reading_out = None
                        }
                        Order::Warm => {
                            ask(kokoro::Job::Warm);
                        }
                        Order::Audio(turn, samples) if turn == now.load(Ordering::Acquire) => {
                            if player.is_none() {
                                player = Player::open();
                            }
                            if let Some(player) = &mut player {
                                player.play(samples)
                            }
                        }
                        Order::Failed(turn, text, rate) if turn == now.load(Ordering::Acquire) => {
                            making = false;
                            windows.say(&text, "", rate)
                        }
                        Order::Made(turn) if turn == now.load(Ordering::Acquire) => making = false,
                        Order::Audio(..) | Order::Failed(..) | Order::Made(_) => {}
                        Order::Quit => break,
                    }
                }
                windows.stop()
            });
        Self { orders, turn }
    }
    fn next(&self) -> u64 {
        self.turn.fetch_add(1, Ordering::AcqRel) + 1
    }
    /// Replaces anything being said. The result resolves once this has been
    /// read, cut off or lost.
    pub fn say(&self, text: &str, reading: Reading) -> oneshot::Receiver<()> {
        let (done, wait) = oneshot::channel();
        let order = Order::Say(self.next(), text.into(), reading, done);
        let _ = self.orders.send(order);
        wait
    }
    pub fn stop(&self) {
        self.next();
        let _ = self.orders.send(Order::Stop);
    }
    /// Loads the natural voice before it's needed.
    pub fn warm(&self) {
        let _ = self.orders.send(Order::Warm);
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.next();
        let _ = self.orders.send(Order::Quit);
    }
}

struct WindowsVoice(Option<ISpVoice>);

impl WindowsVoice {
    const FLAGS: u32 = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0 | SPF_PURGEBEFORESPEAK.0) as u32;

    fn new() -> Self {
        // SAFETY: COM is initialized on this thread for as long as the voice lives.
        Self(unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }.ok())
    }
    fn choose(voice: &ISpVoice, id: &str) -> windows::core::Result<()> {
        // SAFETY: as above.
        unsafe {
            if id.is_empty() {
                return voice.SetVoice(None);
            }
            let token: ISpObjectToken = CoCreateInstance(&SpObjectToken, None, CLSCTX_ALL)?;
            token.SetId(PCWSTR::null(), &HSTRING::from(id), false)?;
            voice.SetVoice(&token)
        }
    }
    fn say(&self, text: &str, id: &str, rate: f32) {
        let Some(voice) = &self.0 else { return };
        if Self::choose(voice, id).is_err() {
            let _ = Self::choose(voice, "");
        }
        // SAFETY: the voice copies the text before returning.
        let _ = unsafe {
            let _ = voice.SetRate(windows_rate(rate));
            voice.Speak(&HSTRING::from(text), Self::FLAGS, None)
        };
    }
    fn speaking(&self) -> bool {
        let Some(voice) = &self.0 else { return false };
        let mut status = SPVOICESTATUS::default();
        // SAFETY: the status outlives the call, and no bookmark is wanted.
        let known = unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) };
        known.is_ok() && status.dwRunningState != SPRS_DONE.0 as u32
    }
    fn stop(&self) {
        if let Some(voice) = &self.0 {
            // SAFETY: no text only purges what is queued.
            let _ = unsafe { voice.Speak(PCWSTR::null(), Self::FLAGS, None) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_names_are_short() {
        let us = "English (United States)";
        for title in ["Microsoft Zira Desktop - ", "Microsoft Zira - "] {
            let got = describe(&format!("{title}{us}"));
            assert_eq!(got, ("Zira".into(), us.into()));
        }
        assert_eq!(describe("Custom"), ("Custom".into(), String::new()));
    }

    #[test]
    fn windows_voices_read_at_the_chosen_speed() {
        assert_eq!(windows_rate(1.0), 0);
        assert_eq!(windows_rate(3.0), 10);
        assert!(windows_rate(0.85) < 0 && windows_rate(1.4) > windows_rate(1.2));
    }

    #[test]
    #[ignore = "reads with the default Windows voice at no volume"]
    fn windows_speech_reports_its_end() {
        let _apartment = Apartment::init().unwrap();
        let voice = WindowsVoice::new();
        // SAFETY: COM is initialized on this thread.
        unsafe { voice.0.as_ref().unwrap().SetVolume(0) }.unwrap();
        let start = std::time::Instant::now();
        assert!(!voice.speaking());
        voice.say("One, two, three.", "", 1.0);
        assert!(voice.speaking());
        while voice.speaking() {
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(start.elapsed() > Duration::from_millis(500));
        voice.say(&"One, two, three. ".repeat(20), "", 1.0);
        voice.stop();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!voice.speaking());
    }

    #[test]
    #[ignore = "selects each installed Windows voice without speaking"]
    fn windows_voices_can_be_chosen() {
        let voices = installed();
        assert!(!voices.is_empty());
        let _apartment = Apartment::init().unwrap();
        let WindowsVoice(Some(voice)) = WindowsVoice::new() else {
            panic!("No Windows voice")
        };
        for v in &voices {
            WindowsVoice::choose(&voice, &v.id).unwrap();
        }
        assert!(WindowsVoice::choose(&voice, "missing").is_err());
        WindowsVoice::choose(&voice, "").unwrap();
    }
}
