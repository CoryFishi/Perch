//! Files and pictures added to a message. T3 takes the bytes first and the
//! message then refers to them.
use iced::widget::image::Handle;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

// T3's own limits. Checking here keeps the draft editable.
const MAX_FILE: u64 = 50 * 1024 * 1024;
const MAX_IMAGE: u64 = 10 * 1024 * 1024;
const MAX_IMAGES: u64 = 80 * 1024 * 1024;
const MAX_COUNT: usize = 100;
/// Pixels along each side of the square preview.
const PREVIEW: u32 = 64;

#[derive(Clone, PartialEq, Eq)]
enum Source {
    File(PathBuf),
    Memory(Arc<[u8]>),
}

#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub preview: Option<Handle>,
    source: Source,
}

// Pixels and file contents would flood a log.
impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Attachment({}, {} bytes)", self.mime, self.size)
    }
}

pub type Attachments = Vec<Arc<Attachment>>;

/// What the user typed and attached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prompt {
    pub text: String,
    pub files: Attachments,
}
impl<T: Into<String>> From<T> for Prompt {
    fn from(text: T) -> Self {
        Self {
            text: text.into(),
            files: Vec::new(),
        }
    }
}
impl Prompt {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty()
    }
}

fn picture(start: &[u8]) -> Option<&'static str> {
    use image::ImageFormat::*;
    match image::guess_format(start).ok()? {
        Png => Some("image/png"),
        Jpeg => Some("image/jpeg"),
        Gif => Some("image/gif"),
        WebP => Some("image/webp"),
        _ => None,
    }
}

fn mime(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
    match extension.to_ascii_lowercase().as_str() {
        "txt" | "log" | "rs" | "py" | "toml" | "yaml" | "yml" | "sql" | "ps1" | "sh" => {
            "text/plain"
        }
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

fn preview(bytes: &[u8]) -> Option<Handle> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let side = picture.width().min(picture.height());
    let square = picture.crop_imm(
        (picture.width() - side) / 2,
        (picture.height() - side) / 2,
        side,
        side,
    );
    let small = square.thumbnail_exact(PREVIEW, PREVIEW).into_rgba8();
    Some(Handle::from_rgba(PREVIEW, PREVIEW, small.into_raw()))
}

fn check_size(name: &str, size: u64) -> Result<(), String> {
    match size {
        0 => Err(format!("{name} is empty.")),
        1..=MAX_FILE => Ok(()),
        _ => Err(format!("{name} is over T3’s 50 MB limit.")),
    }
}

impl Attachment {
    /// Reads pictures for a preview, so call it off the UI thread.
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or("Choose a file, not a drive.")?;
        let unreadable = |_| format!("Windows couldn’t read {name}.");
        if path.is_dir() {
            return Err(format!("{name} is a folder. Attach the files inside it."));
        }
        let mut file = File::open(path).map_err(unreadable)?;
        let size = file.metadata().map_err(unreadable)?.len();
        check_size(&name, size)?;
        let mut start = Vec::new();
        file.by_ref()
            .take(64)
            .read_to_end(&mut start)
            .map_err(unreadable)?;
        let picture = picture(&start);
        let preview = picture.filter(|_| size <= MAX_IMAGE).and_then(|_| {
            file.read_to_end(&mut start).ok()?;
            preview(&start)
        });
        Ok(Self {
            mime: picture.unwrap_or_else(|| mime(&name)).into(),
            name,
            size,
            preview,
            source: Source::File(path.to_path_buf()),
        })
    }

    pub fn from_bytes(name: &str, bytes: Vec<u8>) -> Result<Self, String> {
        check_size(name, bytes.len() as u64)?;
        Ok(Self {
            name: name.into(),
            mime: picture(&bytes).unwrap_or_else(|| mime(name)).into(),
            size: bytes.len() as u64,
            preview: picture(&bytes).and_then(|_| preview(&bytes)),
            source: Source::Memory(bytes.into()),
        })
    }

    pub fn size_label(&self) -> String {
        match self.size {
            0..1024 => format!("{} B", self.size),
            1024..1_048_576 => format!("{} KB", self.size / 1024),
            _ => format!("{:.1} MB", self.size as f64 / 1_048_576.),
        }
    }

    /// The current bytes. A file on disk can change after it is attached.
    pub(super) fn read(&self) -> Result<Vec<u8>, String> {
        let bytes = match &self.source {
            Source::Memory(bytes) => bytes.to_vec(),
            Source::File(path) => {
                let gone =
                    |_| format!("{} was moved or can’t be read. Attach it again.", self.name);
                let mut bytes = Vec::new();
                File::open(path)
                    .map_err(gone)?
                    .take(MAX_FILE + 1)
                    .read_to_end(&mut bytes)
                    .map_err(gone)?;
                bytes
            }
        };
        check_size(&self.name, bytes.len() as u64)?;
        Ok(bytes)
    }

    /// T3 shows small pictures to the model and hands over the rest as files.
    pub(super) fn describe(&self, bytes: &[u8]) -> Value {
        let picture = picture(bytes);
        let kind = if picture.is_some() && bytes.len() as u64 <= MAX_IMAGE {
            "image"
        } else {
            "file"
        };
        let mime = picture.unwrap_or_else(|| mime(&self.name));
        let name: String = self.name.chars().take(255).collect();
        json!({"type":kind,"name":name,"mimeType":mime,"sizeBytes":bytes.len()})
    }
}

pub fn check_attachments(files: &[Arc<Attachment>]) -> Result<(), String> {
    if files.len() > MAX_COUNT {
        return Err(format!(
            "T3 takes up to {MAX_COUNT} attachments in a message."
        ));
    }
    let pictures: u64 = files
        .iter()
        .filter(|f| f.mime.starts_with("image/"))
        .map(|f| f.size)
        .sum();
    if pictures > MAX_IMAGES {
        return Err("T3 takes up to 80 MB of pictures in a message.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample_png(side: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(side, side / 2, image::Rgba([90, 60, 200, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn attachments_go_by_content_and_report_problems_by_name() {
        let dir = std::env::temp_dir().join(format!("perch-attach-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = |name: &str| dir.join(name);
        // A picture with the wrong extension is still a picture.
        std::fs::write(path("shot.txt"), sample_png(300)).unwrap();
        let shot = Attachment::open(&path("shot.txt")).unwrap();
        assert_eq!(shot.mime, "image/png");
        assert!(shot.preview.is_some());
        let sent = shot.describe(&shot.read().unwrap());
        assert_eq!(
            (&sent["type"], &sent["sizeBytes"]),
            (&json!("image"), &json!(shot.size))
        );
        std::fs::write(path("fake.png"), "not a picture").unwrap();
        let fake = Arc::new(Attachment::open(&path("fake.png")).unwrap());
        assert!(fake.preview.is_none());
        assert_eq!(fake.describe(b"not a picture")["type"], "file");
        std::fs::write(path("notes.md"), "before").unwrap();
        let notes = Attachment::open(&path("notes.md")).unwrap();
        assert_eq!(
            (notes.mime.as_str(), notes.size_label().as_str()),
            ("text/markdown", "6 B")
        );
        // The size T3 is told must match what is uploaded.
        std::fs::write(path("notes.md"), "after an edit").unwrap();
        assert_eq!(notes.describe(&notes.read().unwrap())["sizeBytes"], 13);
        std::fs::write(path("empty.txt"), "").unwrap();
        assert!(
            Attachment::open(&path("empty.txt"))
                .unwrap_err()
                .contains("empty.txt")
        );
        assert!(Attachment::open(&dir).unwrap_err().contains("folder"));
        File::create(path("big.bin"))
            .unwrap()
            .set_len(MAX_FILE + 1)
            .unwrap();
        assert!(
            Attachment::open(&path("big.bin"))
                .unwrap_err()
                .contains("50 MB")
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(notes.read().unwrap_err().contains("notes.md"));
        assert_eq!(shot.describe(&[0x89])["type"], "file");
        assert!(check_attachments(&vec![fake; 101]).is_err());
        assert!(check_attachments(&[Arc::new(shot)]).is_ok());
    }
}
