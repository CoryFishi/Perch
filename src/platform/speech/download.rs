//! Fetches the natural voices. Each file is pinned, so a changed one is refused.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Beside the settings.
pub const FOLDER: &str = "voices";
pub const MODEL: &str = "kokoro-v1.0.int8.onnx";
pub const VOICES: &str = "voices-v1.0.bin";
pub const LIBRARY: &str = "onnxruntime.dll";
/// As shown before downloading.
pub const SIZE: &str = "137 MB";

const LIBRARY_SIZE: u64 = 22_668_600;
const LIBRARY_PATH: &str = "onnxruntime/capi/onnxruntime.dll";

struct Item {
    name: &'static str,
    url: &'static str,
    size: u64,
    hash: &'static str,
}

const ITEMS: [Item; 3] = [
    // Microsoft's own build. This package is a zip and much smaller than the others.
    Item {
        name: "onnxruntime.zip",
        url: "https://files.pythonhosted.org/packages/6f/ee/a776ccc71ba54de3739c20c7c815d9695c55db1d08e2b3c621452676c23f/onnxruntime-1.32.0-cp313-cp313-win_amd64.whl",
        size: 16_697_937,
        hash: "c7f9aa98036ba2a47aa041a4a8c6d0a1f7bfe1bde44c131dcd15ce334f2f148d",
    },
    Item {
        name: VOICES,
        url: "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin",
        size: 28_214_398,
        hash: "bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d",
    },
    Item {
        name: MODEL,
        url: "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.int8.onnx",
        size: 92_361_271,
        hash: "6e742170d309016e5891a994e1ce1559c702a2ccd0075e67ef7157974f6406cb",
    },
];

fn whole(path: &Path, size: u64) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == size)
}

pub fn ready(folder: &Path) -> bool {
    whole(&folder.join(LIBRARY), LIBRARY_SIZE)
        && ITEMS[1..]
            .iter()
            .all(|i| whole(&folder.join(i.name), i.size))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Percent(u8),
    Done(Result<(), String>),
}

/// Dropping this cancels the download.
#[derive(Debug)]
pub struct Download(Arc<AtomicBool>);

impl Download {
    /// A download with nothing behind it.
    pub fn simulated() -> Self {
        Self(Arc::default())
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release)
    }
}

pub fn start(folder: PathBuf, tell: impl Fn(Update) + Send + 'static) -> Download {
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    let _ = std::thread::Builder::new()
        .name("Perch voice download".into())
        .spawn(move || {
            let result = fetch_all(&folder, &stop, &tell).map_err(|e| {
                eprintln!("Voice download: {e:#}");
                let known = e.downcast_ref::<Refused>().map(|r| r.0);
                known
                    .unwrap_or("The download stopped. Check your connection and try again.")
                    .into()
            });
            if !stop.load(Ordering::Acquire) {
                tell(Update::Done(result))
            }
        });
    Download(cancelled)
}

/// A reason worth showing.
#[derive(Debug)]
struct Refused(&'static str);
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Refused {}

fn agent(secure: bool) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(secure)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(60 * 60)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

fn fetch_all(folder: &Path, stop: &AtomicBool, tell: &impl Fn(Update)) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    let http = agent(true);
    let total: u64 = ITEMS.iter().map(|i| i.size).sum();
    let mut before = 0;
    let mut shown = None;
    for item in &ITEMS {
        let have = if item.name == ITEMS[0].name {
            whole(&folder.join(LIBRARY), LIBRARY_SIZE)
        } else {
            whole(&folder.join(item.name), item.size)
        };
        if !have {
            fetch(&http, item, folder, stop, &mut |got| {
                let percent = ((before + got) * 100 / total) as u8;
                if shown.replace(percent) != Some(percent) {
                    tell(Update::Percent(percent))
                }
            })?;
            if item.name == ITEMS[0].name {
                unpack(folder, item.name)?
            }
        }
        before += item.size;
    }
    anyhow::ensure!(ready(folder), "Files are missing after the download.");
    Ok(())
}

fn fetch(
    http: &ureq::Agent,
    item: &Item,
    folder: &Path,
    stop: &AtomicBool,
    progress: &mut impl FnMut(u64),
) -> anyhow::Result<()> {
    let part = folder.join(format!("{}.part", item.name));
    let result = (|| {
        let mut body = http.get(item.url).call()?.into_body().into_reader();
        let mut file = File::create(&part)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 128 * 1024];
        let mut got = 0;
        loop {
            anyhow::ensure!(!stop.load(Ordering::Acquire), "Cancelled.");
            let n = body.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            got += n as u64;
            anyhow::ensure!(got <= item.size, Refused(CHANGED));
            hash.update(&buffer[..n]);
            file.write_all(&buffer[..n])
                .map_err(|e| anyhow::Error::from(e).context(Refused(NO_ROOM)))?;
            progress(got)
        }
        // A short file is a dropped connection, not a different file.
        anyhow::ensure!(got == item.size, "Only {got} of {} arrived.", item.size);
        let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        anyhow::ensure!(hash == item.hash, Refused(CHANGED));
        file.sync_all()?;
        drop(file);
        fs::rename(&part, folder.join(item.name))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

const CHANGED: &str = "The download wasn’t the file Perch expects, so it wasn’t kept.";
const NO_ROOM: &str = "Windows couldn’t save the download. Check the free space.";

/// Windows comes with a tool that opens zip files.
fn unpack(folder: &Path, name: &str) -> anyhow::Result<()> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let done = std::process::Command::new(Path::new(&root).join(r"System32\tar.exe"))
        .arg("-xf")
        .arg(name)
        .arg(LIBRARY_PATH)
        .current_dir(folder)
        .creation_flags(NO_WINDOW)
        .status()?;
    anyhow::ensure!(done.success(), "Couldn't unpack {name}.");
    fs::rename(folder.join(LIBRARY_PATH), folder.join(LIBRARY))?;
    let _ = fs::remove_dir(folder.join("onnxruntime/capi"));
    let _ = fs::remove_dir(folder.join("onnxruntime"));
    let _ = fs::remove_file(folder.join(name));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn serve(body: &'static [u8], claimed: usize) -> String {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            let _ = client.read(&mut [0; 2048]);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {claimed}\r\nConnection: close\r\n\r\n"
            );
            let _ = client.write_all(head.as_bytes());
            let _ = client.write_all(body);
        });
        url
    }

    #[test]
    fn only_the_expected_file_is_kept() {
        const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let folder = std::env::temp_dir().join(format!("perch-voice-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        let http = agent(false);
        let run = |body: &'static [u8], claimed: usize, stop: bool| {
            let item = Item {
                name: "file",
                url: serve(body, claimed).leak(),
                size: 5,
                hash: HELLO,
            };
            let result = fetch(&http, &item, &folder, &AtomicBool::new(stop), &mut |_| {});
            assert!(!folder.join("file.part").exists());
            result
        };
        let refused = |r: anyhow::Result<()>| r.unwrap_err().downcast_ref::<Refused>().is_some();
        assert!(refused(run(b"jello", 5, false)));
        assert!(refused(run(b"hello and more", 14, false)));
        assert!(!refused(run(b"hel", 5, false)));
        assert!(run(b"hello", 5, true).is_err());
        assert!(!folder.join("file").exists());
        run(b"hello", 5, false).unwrap();
        assert_eq!(fs::read(folder.join("file")).unwrap(), b"hello");
        assert!(!ready(&folder));
        fs::remove_file(folder.join("file")).unwrap();
        fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn downloads_are_secure_and_add_up() {
        assert!(
            ITEMS
                .iter()
                .all(|i| i.url.starts_with("https://") && i.hash.len() == 64)
        );
        let total: u64 = ITEMS.iter().map(|i| i.size).sum();
        assert_eq!(format!("{} MB", total / 1_000_000), SIZE);
    }
}
