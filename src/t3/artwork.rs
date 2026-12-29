//! T3 resolves workspace icons. Perch never opens project paths itself.
use super::{Event, Favicon, Project, text};
use image::RgbaImage;
use resvg::{tiny_skia, usvg};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    time::{Duration, Instant},
};

const SIDE: u32 = 64;
const MAX_BYTES: u64 = 2 * 1024 * 1024;
type Key = Arc<Favicon>;

impl Favicon {
    pub(super) fn request(&self) -> Value {
        let mut resource = json!({"_tag":"project-favicon","cwd":self.root});
        if !self.path.is_empty() {
            resource["path"] = json!(self.path);
        }
        json!({"resource":resource})
    }
}

pub(super) struct Artwork {
    known: HashSet<Key>,
    queue: VecDeque<Key>,
    pending: HashMap<String, (Key, Instant)>,
    download: Sender<(Key, String)>,
    refresh: Instant,
}

impl Artwork {
    pub fn start(port: u16, events: Sender<Event>) -> Option<Self> {
        let (download, jobs) = mpsc::channel::<(Key, String)>();
        std::thread::Builder::new()
            .name("Perch artwork".into())
            .spawn(move || {
                let http: ureq::Agent = ureq::Agent::config_builder()
                    .proxy(None)
                    .max_redirects(0)
                    .timeout_global(Some(Duration::from_secs(3)))
                    .build()
                    .into();
                for (key, path) in jobs {
                    // Only the signed asset path goes to the download worker. No session bearer.
                    let pixels = fetch(&http, port, &path).map(Arc::new);
                    if events.send(Event::Artwork(key, pixels)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            known: HashSet::new(),
            queue: VecDeque::new(),
            pending: HashMap::new(),
            download,
            refresh: Instant::now(),
        })
    }

    pub fn invalidate(&mut self) {
        self.known.clear();
        self.queue.clear();
        self.pending.clear();
        self.refresh = Instant::now();
    }
    pub fn sync(&mut self, projects: &[Project]) {
        let current: HashSet<_> = projects.iter().filter_map(|p| p.favicon.clone()).collect();
        if self.refresh.elapsed() >= Duration::from_secs(30 * 60) {
            self.invalidate();
        }
        self.known.retain(|k| current.contains(k));
        self.queue.retain(|k| current.contains(k));
        for key in projects.iter().filter_map(|p| p.favicon.as_ref()) {
            if self.known.insert(key.clone()) {
                self.queue.push_back(key.clone());
            }
        }
    }

    pub fn next(&mut self) -> Option<Key> {
        if self.queue.is_empty() {
            return None;
        }
        self.pending
            .retain(|_, (_, since)| since.elapsed() < Duration::from_secs(10));
        if self.pending.len() >= 3 {
            return None;
        }
        self.queue.pop_front()
    }

    pub fn sent(&mut self, id: String, key: Key) {
        self.pending.insert(id, (key, Instant::now()));
    }

    pub fn receive(&mut self, packet: &Value) -> bool {
        let Some((key, _)) = self.pending.remove(text(&packet["requestId"])) else {
            return false;
        };
        if self.known.contains(&key) && packet["exit"]["_tag"] == "Success" {
            let path = text(&packet["exit"]["value"]["relativeUrl"]);
            let _ = self.download.send((key, path.to_owned()));
        }
        true
    }
}

fn asset_path(path: &str) -> bool {
    let Some((token, file)) = path
        .strip_prefix("/api/assets/")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    path.len() <= 16_384
        && !matches!(token, "" | "." | "..")
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !matches!(file, "" | "." | ".." | "project-favicon-missing")
        && !file.to_ascii_lowercase().contains("%2e%2e")
        && !file
            .bytes()
            .any(|b| b.is_ascii_control() || matches!(b, b'/' | b'\\' | b'#' | b'?' | b' '))
}

fn fetch(http: &ureq::Agent, port: u16, path: &str) -> Option<RgbaImage> {
    if !asset_path(path) {
        return None;
    }
    let mut response = http
        .get(format!("http://127.0.0.1:{port}{path}"))
        .call()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let svg = response.body().mime_type() == Some("image/svg+xml");
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .ok()?;
    decode(&bytes, svg)
}

fn decode(bytes: &[u8], svg: bool) -> Option<RgbaImage> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    if svg {
        return vector(std::str::from_utf8(bytes).ok()?);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(24 * 1024 * 1024);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let image = reader.decode().ok()?;
    Some(image.thumbnail(SIDE, SIDE).to_rgba8())
}

fn vector(xml: &str) -> Option<RgbaImage> {
    // Repository artwork can be untrusted. Use a small, fixed canvas, no external
    // references, no embedded images and no expensive filter or pattern chains.
    let doc = usvg::roxmltree::Document::parse_with_options(
        xml,
        usvg::roxmltree::ParsingOptions {
            nodes_limit: 2048,
            ..Default::default()
        },
    )
    .ok()?;
    if doc.descendants().any(|node| {
        matches!(
            node.tag_name().name(),
            "image" | "filter" | "pattern" | "script" | "foreignObject"
        ) || node.ancestors().take(48).count() >= 48
    }) {
        return None;
    }
    let opts = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &opts).ok()?;
    let size = tree.size();
    let scale = SIDE as f32 / size.width().max(size.height());
    let dx = (SIDE as f32 - scale * size.width()) / 2.;
    let dy = (SIDE as f32 - scale * size.height()) / 2.;
    let mut pixmap = tiny_skia::Pixmap::new(SIDE, SIDE)?;
    let transform = tiny_skia::Transform::from_row(scale, 0., 0., scale, dx, dy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    if pixmap.pixels().iter().all(|p| p.alpha() == 0) {
        return None;
    }
    Some(RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        let c = pixmap.pixels()[(y * SIDE + x) as usize].demultiply();
        image::Rgba([c.red(), c.green(), c.blue(), c.alpha()])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_local_t3_asset_paths_and_missing_icons_need_no_fetch() {
        assert!(asset_path("/api/assets/a_0-b.cd/a%20b.ico"));
        for url in [
            "//example.org/favicon.png",
            "http://localhost/api/assets/x/a.png",
            "/api/assets/x/project-favicon-missing",
            "/api/assets/x/../config",
            "/api/assets/../a",
            "/api/assets/x/%2e%2e",
            "/api/assets/x/a#x",
            "/api/assets/x/a?via=a",
        ] {
            assert!(!asset_path(url));
        }
    }

    #[test]
    fn draws_small_vectors_and_bounded_rasters_without_file_or_network_access() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="red" opacity="0.5"/></svg>"#;
        let pixels = decode(svg, true).unwrap();
        assert_eq!(pixels.dimensions(), (SIDE, SIDE));
        assert_eq!(pixels.get_pixel(5, 5).0, [255, 0, 0, 128]);
        for format in [image::ImageFormat::Png, image::ImageFormat::Ico] {
            let mut data = std::io::Cursor::new(Vec::new());
            pixels.write_to(&mut data, format).unwrap();
            assert_eq!(
                decode(data.get_ref(), false).unwrap().dimensions(),
                (SIDE, SIDE)
            );
        }
        assert!(decode(br#"<svg xmlns="http://www.w3.org/2000/svg"><image href="file:///x" width="1" height="1"/></svg>"#,true).is_none());
        assert!(decode(b"invalid", false).is_none());
        assert!(decode(&vec![0; MAX_BYTES as usize + 1], true).is_none());
    }
    #[test]
    fn uses_workspace_and_override_for_deduplication_and_ignores_stale_replies() {
        let (tx, rx) = mpsc::channel();
        let mut art = Artwork::start(0, tx).unwrap();
        let p = Project::parse(&json!({"id":"a","workspaceRoot":"a","title":"Work"}));
        art.sync(&[p.clone(), p.clone()]);
        let a = art.next().unwrap();
        assert_eq!(
            a.request(),
            json!({"resource":{"_tag":"project-favicon","cwd":"a"}})
        );
        art.sent("1".into(), a);
        art.sync(&[p]);
        assert!(art.next().is_none());
        art.sync(&[Project::parse(
            &json!({"id":"a","workspaceRoot":"a","title":"Work","faviconPath":"new.ico"}),
        )]);
        assert_eq!(art.next().unwrap().request()["resource"]["path"], "new.ico");
        assert!(!art.receive(&json!({"requestId":"other"})));
        assert!(art.receive(&json!({"requestId":"1","exit":{"_tag":"Success"}})));
        drop(art);
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_err());
    }
}
