//! Kokoro, a small speech model that runs on the processor.
use super::{Order, Reading, download};
use loqui_g2p::{Dialect, G2p, OovFallback};
use ort::{
    environment::Environment,
    session::{Session, builder::GraphOptimizationLevel},
    value::Tensor,
};
use std::{
    collections::{HashMap, hash_map::Entry},
    io::{Read, Seek, SeekFrom},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    time::Duration,
};

/// Mono samples per second.
pub const RATE: u32 = 24_000;
/// The model takes 510 at a time. It reads long stretches less evenly.
const LONGEST: usize = 400;
/// Characters to read together. The first sentence goes alone, to start sooner.
const TOGETHER: usize = 200;
/// The model takes a few hundred megabytes while loaded.
const IDLE: Duration = Duration::from_secs(300);
const STYLE: usize = 256;

pub enum Job {
    Warm,
    Say(u64, String, Reading),
}

pub fn start(files: PathBuf, out: Sender<Order>, now: Arc<AtomicU64>) -> Sender<Job> {
    let (jobs, inbox) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("Perch natural voice".into())
        .spawn(move || {
            let mut engine = Engine::new(files);
            loop {
                match inbox.recv_timeout(IDLE) {
                    Ok(Job::Warm) => {
                        let _ = guard(|| engine.load());
                    }
                    Ok(Job::Say(turn, text, reading)) => {
                        let mut rest = text.as_str();
                        let mut first = true;
                        while !rest.is_empty() && turn == now.load(Ordering::Acquire) {
                            let (part, after) = chunk(rest, first);
                            match guard(|| engine.speak(part, &reading)) {
                                Ok(audio) => {
                                    let _ = out.send(Order::Audio(turn, audio));
                                }
                                Err(error) => {
                                    eprintln!("Natural voice: {error:#}");
                                    let _ =
                                        out.send(Order::Failed(turn, rest.into(), reading.rate));
                                    break;
                                }
                            }
                            rest = after;
                            first = false;
                        }
                        if rest.is_empty() {
                            let _ = out.send(Order::Made(turn));
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => engine.session = None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    jobs
}

/// A bad file or an odd word shouldn't silence Perch for good.
fn guard<T>(work: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(anyhow::anyhow!("It crashed.")))
}

struct Engine {
    files: PathBuf,
    runtime: Option<Environment>,
    session: Option<Session>,
    /// One for each kind of English.
    speech: HashMap<Dialect, G2p>,
    styles: HashMap<String, Vec<f32>>,
}

impl Engine {
    fn new(files: PathBuf) -> Self {
        Self {
            files,
            runtime: None,
            session: None,
            speech: HashMap::new(),
            styles: HashMap::new(),
        }
    }
    fn load(&mut self) -> anyhow::Result<()> {
        if self.session.is_some() {
            return Ok(());
        }
        anyhow::ensure!(
            download::ready(&self.files),
            "The voices aren't downloaded."
        );
        if self.runtime.is_none() {
            let library = ort::init_from(self.files.join(download::LIBRARY))?;
            self.runtime = Some(library.with_telemetry(false).build()?);
        }
        let runtime = self.runtime.as_ref().expect("just set");
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2));
        let open = || -> ort::Result<Session> {
            Session::builder(runtime)?
                .with_optimization_level(GraphOptimizationLevel::Level3)?
                .with_intra_threads(threads.min(4))?
                .with_intra_op_spinning(false)?
                .commit_from_file(self.files.join(download::MODEL))
        };
        self.session = Some(open()?);
        Ok(())
    }
    fn speak(&mut self, text: &str, reading: &Reading) -> anyhow::Result<Vec<i16>> {
        let voice = reading.voice.as_str();
        self.load()?;
        let dialect = Dialect::for_kokoro_voice(voice).unwrap_or(Dialect::American);
        let speech = match self.speech.entry(dialect) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(G2p::new(dialect, OovFallback::Neural)?),
        };
        let sounds = speech.phonemize(&readable(text));
        if !self.styles.contains_key(voice) {
            let style = style(&self.files.join(download::VOICES), voice)?;
            self.styles.insert(voice.into(), style);
        }
        let style = &self.styles[voice];
        let session = self.session.as_mut().expect("loaded above");
        let mut audio = Vec::new();
        for ids in tokens(&sounds) {
            // There is a style for each length.
            let row = (ids.len() - 3).min(style.len() / STYLE - 1) * STYLE;
            let shape = [1, ids.len()];
            let made = session.run(ort::inputs![
                "tokens" => Tensor::from_array((shape, ids))?,
                "style" => Tensor::from_array(([1, STYLE], style[row..row + STYLE].to_vec()))?,
                "speed" => Tensor::from_array(([1], vec![reading.rate]))?,
            ])?;
            let (_, samples) = made["audio"].try_extract_tensor::<f32>()?;
            audio.extend(
                trim(samples)
                    .iter()
                    .map(|s| (s.clamp(-1., 1.) * 32767.) as i16),
            );
        }
        Ok(audio)
    }
}

/// The next stretch to read and what follows it.
fn chunk(text: &str, first: bool) -> (&str, &str) {
    let ends = text
        .match_indices(['.', '!', '?'])
        .map(|(i, mark)| i + mark.len())
        .filter(|&i| text[i..].starts_with(char::is_whitespace));
    let fits = |end: &usize| text[..*end].chars().count() <= TOGETHER;
    let end = if first {
        ends.take(1).find(fits)
    } else {
        ends.take_while(fits).last()
    };
    match end {
        Some(end) => (&text[..end], text[end..].trim_start()),
        None => crate::spoken::split(text, TOGETHER),
    }
}

/// Names in capitals, like README, are words. Short ones are usually initials.
fn readable(text: &str) -> String {
    text.split_inclusive(|c: char| !c.is_alphanumeric())
        .map(|word| {
            let letters = word.trim_end_matches(|c: char| !c.is_alphanumeric());
            if letters.len() > 4 && letters.chars().all(|c| c.is_ascii_uppercase()) {
                word.to_ascii_lowercase()
            } else {
                word.into()
            }
        })
        .collect()
}

/// Token lists the model can take, each with its silent start and end.
fn tokens(sounds: &str) -> Vec<Vec<i64>> {
    let mut lists = Vec::new();
    let mut list = vec![0];
    for word in sounds.split_inclusive(' ') {
        let ids: Vec<i64> = word.chars().filter_map(token).collect();
        for part in ids.chunks(LONGEST) {
            if list.len() > 1 && list.len() + part.len() > LONGEST {
                list.push(0);
                lists.push(std::mem::replace(&mut list, vec![0]));
            }
            list.extend(part)
        }
    }
    // Spaces alone have nothing to say.
    if list.iter().any(|&id| id != 0 && id != 16) {
        list.push(0);
        lists.push(list)
    }
    lists
}

/// The model's own numbering.
fn token(sound: char) -> Option<i64> {
    const KNOWN: &[(&str, i64)] = &[
        (";:,.!?", 1),
        ("—…\"()“” \u{303}ʣʥʦʨᵝꭧAI", 9),
        ("O", 31),
        ("Q", 33),
        ("ST", 35),
        ("W", 39),
        ("Yᵊabcdef", 41),
        ("hijklmnopqrstuvwxyzɑɐɒæ", 50),
        ("βɔɕç", 75),
        ("ɖðʤə", 80),
        ("ɚɛɜ", 85),
        ("ɟ", 90),
        ("ɡ", 92),
        ("ɥ", 99),
        ("ɨɪʝ", 101),
        ("ɯɰŋɳɲɴø", 110),
        ("ɸθœ", 118),
        ("ɹ", 123),
        ("ɾɻ", 125),
        ("ʁɽʂʃʈʧ", 128),
        ("ʊʋ", 135),
        ("ʌɣɤ", 138),
        ("χʎ", 142),
        ("ʒʔ", 147),
        ("ˈˌː", 156),
        ("ʰ", 162),
        ("ʲ", 164),
        ("↓", 169),
        ("→↗↘", 171),
        ("ᵻ", 177),
    ];
    KNOWN.iter().find_map(|(run, start)| {
        let at = run.chars().position(|c| c == sound)?;
        Some(start + at as i64)
    })
}

/// The model pads its audio. Keep enough for a pause between sentences.
fn trim(audio: &[f32]) -> &[f32] {
    let loud = |s: &f32| s.abs() > 0.01;
    let (Some(start), Some(end)) = (audio.iter().position(loud), audio.iter().rposition(loud))
    else {
        return &[];
    };
    let pad = |seconds: f32| (RATE as f32 * seconds) as usize;
    &audio[start.saturating_sub(pad(0.04))..(end + pad(0.28)).min(audio.len())]
}

/// Reads one voice from the archive, which stores its files as they are.
fn style(archive: &Path, voice: &str) -> anyhow::Result<Vec<f32>> {
    let mut file = std::fs::File::open(archive)?;
    let wanted = format!("{voice}.npy");
    let size = file.metadata()?.len();
    let mut at = 0;
    while at + 30 < size {
        let mut header = [0; 30];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut header)?;
        anyhow::ensure!(header.starts_with(b"PK\x03\x04"), "No voice {voice}.");
        let short = |i: usize| u64::from(u16::from_le_bytes([header[i], header[i + 1]]));
        let stored = short(8) == 0;
        let mut name = vec![0; short(26) as usize];
        file.read_exact(&mut name)?;
        let mut extra = vec![0; short(28) as usize];
        file.read_exact(&mut extra)?;
        let length = match u32::from_le_bytes([header[18], header[19], header[20], header[21]]) {
            // Its real size is in a longer field after the name.
            u32::MAX => match extra.first_chunk::<20>() {
                Some([1, 0, 16, 0, _, _, _, _, _, _, _, _, long @ ..]) => u64::from_le_bytes(*long),
                _ => anyhow::bail!("Unreadable voice {voice}."),
            },
            short => short.into(),
        };
        let data = at + 30 + short(26) + short(28);
        if name == wanted.as_bytes() {
            anyhow::ensure!(
                stored && length <= size.saturating_sub(data),
                "Unreadable voice {voice}."
            );
            file.seek(SeekFrom::Start(data))?;
            let mut body = vec![0; length as usize];
            file.read_exact(&mut body)?;
            // A text header describes the numbers that follow.
            anyhow::ensure!(
                body.starts_with(b"\x93NUMPY\x01"),
                "Unreadable voice {voice}."
            );
            let start = 10 + usize::from(u16::from_le_bytes([body[8], body[9]]));
            let style: Vec<f32> = body
                .get(start..)
                .unwrap_or_default()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            anyhow::ensure!(
                !style.is_empty() && style.len().is_multiple_of(STYLE),
                "Unreadable voice {voice}."
            );
            return Ok(style);
        }
        at = data.saturating_add(length);
    }
    anyhow::bail!("No voice {voice}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_sentence_is_read_alone() {
        let text = "One. Two is here. Version 1.5 is out! Last";
        assert_eq!(
            chunk(text, true),
            ("One.", "Two is here. Version 1.5 is out! Last")
        );
        assert_eq!(
            chunk(text, false),
            ("One. Two is here. Version 1.5 is out!", "Last")
        );
        assert_eq!(chunk("Last", false), ("Last", ""));
        // Every word is read once, however long the text is.
        let long = "word, ".repeat(300) + "end.";
        let (mut rest, mut read, mut first) = (long.as_str(), Vec::new(), true);
        while !rest.is_empty() {
            let (part, after) = chunk(rest, first);
            assert!(!part.is_empty() && part.chars().count() <= TOGETHER);
            read.extend(part.split_whitespace());
            (rest, first) = (after, false);
        }
        assert_eq!(read, long.split_whitespace().collect::<Vec<_>>());
    }

    fn reading(voice: &str) -> Reading {
        Reading {
            voice: voice.into(),
            rate: 1.0,
        }
    }

    #[test]
    fn names_in_capitals_are_words() {
        assert_eq!(readable("See README, the API."), "See readme, the API.");
    }

    #[test]
    fn sounds_are_numbered_and_split_for_the_model() {
        assert_eq!(token(';'), Some(1));
        assert_eq!(token(' '), Some(16));
        assert_eq!(token('A'), Some(24));
        assert_eq!(token('f'), Some(48));
        assert_eq!(token('æ'), Some(72));
        assert_eq!(token('ˈ'), Some(156));
        assert_eq!(token('❓'), None);
        assert_eq!(tokens("hˈI."), [vec![0, 50, 156, 25, 4, 0]]);
        assert!(tokens(" ❓ ").is_empty());
        let lists = tokens(&"kwˈɛsʧᵊn ".repeat(120));
        assert!(lists.len() > 1 && lists.iter().all(|l| l.len() <= LONGEST + 1));
        assert_eq!(lists.iter().map(|l| l.len() - 2).sum::<usize>(), 120 * 9);
    }

    #[test]
    fn text_that_cant_be_read_is_handed_back_unless_interrupted() {
        let (out, orders) = mpsc::channel();
        let now = Arc::new(AtomicU64::new(2));
        let jobs = start(PathBuf::from("missing"), out, now);
        jobs.send(Job::Warm).unwrap();
        for turn in [1, 2] {
            let job = Job::Say(turn, "One. Two.".into(), reading("af_heart"));
            jobs.send(job).unwrap();
        }
        // The first request was already replaced, so only the second answers.
        let order = orders.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(order, Order::Failed(2, text, _) if text == "One. Two."));
        drop(jobs);
        assert!(orders.recv_timeout(Duration::from_secs(10)).is_err());
    }

    #[test]
    fn voices_are_found_in_either_kind_of_archive() {
        let mut data = Vec::new();
        for (name, long, value) in [("one.npy", false, 1f32), ("two.npy", true, 2.)] {
            let mut body = b"\x93NUMPY\x01\x00\x02\x00{}".to_vec();
            body.extend(value.to_le_bytes().repeat(STYLE));
            let size = body.len() as u64;
            data.extend(b"PK\x03\x04");
            data.extend([0; 14]);
            let short = if long { u32::MAX } else { size as u32 };
            data.extend(short.to_le_bytes().repeat(2));
            data.extend((name.len() as u16).to_le_bytes());
            data.extend((if long { 20u16 } else { 0 }).to_le_bytes());
            data.extend(name.as_bytes());
            if long {
                data.extend([1, 0, 16, 0]);
                data.extend(size.to_le_bytes().repeat(2));
            }
            data.extend(body);
        }
        let file = std::env::temp_dir().join(format!("perch-voices-{}", uuid::Uuid::new_v4()));
        std::fs::write(&file, &data).unwrap();
        assert_eq!(style(&file, "one").unwrap(), [1.; STYLE]);
        assert_eq!(style(&file, "two").unwrap(), [2.; STYLE]);
        assert!(style(&file, "three").is_err());
        std::fs::write(&file, &data[..data.len() - 9]).unwrap();
        assert!(style(&file, "two").is_err());
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn silence_is_trimmed() {
        assert!(trim(&[0.; 100]).is_empty());
        let mut audio = vec![0.; RATE as usize * 3];
        audio[RATE as usize] = 0.5;
        assert!(trim(&audio).len() < RATE as usize / 2);
    }

    #[test]
    #[ignore = "uses the natural voices if they are downloaded, without playing them"]
    fn natural_voices_speak() {
        let home = std::env::var_os("LOCALAPPDATA").unwrap();
        let files = Path::new(&home).join("Perch").join(download::FOLDER);
        if !download::ready(&files) {
            eprintln!("Skipped. Download the natural voices in Settings first.");
            return;
        }
        let mut engine = Engine::new(files);
        for (id, ..) in super::super::NATURAL {
            let audio = engine
                .speak("Two threads are waiting for you.", &reading(id))
                .unwrap();
            let seconds = audio.len() as f32 / RATE as f32;
            let fast = Reading {
                rate: 1.4,
                ..reading(id)
            };
            let sooner = engine.speak("Two threads are waiting for you.", &fast);
            assert!(sooner.unwrap().len() < audio.len(), "{id}");
            assert!((1.0..4.0).contains(&seconds), "{id}: {seconds}");
            let loudest = audio.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!(loudest > 3_000, "{id}: {loudest}");
        }
        assert!(engine.speak("Hello.", &reading("missing")).is_err());
        assert!(engine.speak("❓", &reading("af_heart")).unwrap().is_empty());
    }
}
