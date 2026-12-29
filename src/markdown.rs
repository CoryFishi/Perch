//! Turns message text into blocks the chat can draw. The T3 worker parses each
//! message once, which keeps this off the UI thread.
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, TextMergeStream};

mod highlight;
pub use highlight::Token;

/// Deeper nesting is flattened to text. A long run of `>` could otherwise
/// exhaust the stack.
const MAX_DEPTH: usize = 12;

pub type Document = Vec<Block>;

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    List(Option<u64>, Vec<Document>),
    Quote(Document),
    Code(Code),
    /// The first row is the header.
    Table(Vec<Vec<Vec<Inline>>>),
    Rule,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Code {
    pub language: String,
    pub text: String,
    pub tokens: Vec<(Token, String)>,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<Link>,
    /// Drawn before the text.
    pub icon: Option<Icon>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Folder,
    File,
    Globe,
    Image,
    GitHub,
    Microsoft,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// An http or https address.
    Web(String),
    /// A path without its line number. It can be relative to the thread folder.
    File(String),
}

impl Link {
    pub fn parse(target: &str) -> Option<Self> {
        let target = target.trim();
        if target.is_empty() || target.chars().any(char::is_control) {
            return None;
        }
        let scheme = target
            .split_once("://")
            .map(|(s, _)| s.to_ascii_lowercase());
        match scheme.as_deref() {
            Some("http" | "https") => {
                return (!target.contains(char::is_whitespace) && !host(target).is_empty())
                    .then(|| Self::Web(target.into()));
            }
            Some("file") | None => {}
            Some(_) => return None,
        }
        let path = target
            .get(7..)
            .filter(|_| scheme.is_some())
            .unwrap_or(target);
        let mut path = decode(path.split('#').next().unwrap_or_default());
        // file:///C:/a and /C:/a both name C:/a.
        if path.starts_with('/') && drive(&path[1..]) {
            path.remove(0);
        }
        for _ in 0..2 {
            if let Some((rest, n)) = path.rsplit_once(':')
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit() || b == b'-')
            {
                path.truncate(rest.len());
            }
        }
        let name = if drive(&path) { &path[2..] } else { &path[..] };
        // A remaining colon is another scheme or an alternate data stream.
        (!name.is_empty() && !name.contains([':', '"', '<', '>', '|', '?', '*']))
            .then_some(Self::File(path))
    }
    pub fn icon(&self) -> Icon {
        match self {
            Self::Web(url) => {
                let host = host(url);
                let within = |site: &str| {
                    host.strip_suffix(site)
                        .is_some_and(|s| s.is_empty() || s.ends_with('.'))
                };
                if within("github.com") {
                    Icon::GitHub
                } else if ["azure.com", "visualstudio.com", "microsoft.com"]
                    .into_iter()
                    .any(within)
                {
                    Icon::Microsoft
                } else {
                    Icon::Globe
                }
            }
            Self::File(path) => match path.rsplit(['/', '\\']).next() {
                Some(name) if name.contains('.') => Icon::File,
                _ => Icon::Folder,
            },
        }
    }
}
fn drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    host.split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}
fn decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |n: usize| bytes.get(i + n).and_then(|b| (*b as char).to_digit(16));
        if bytes[i] == b'%'
            && let (Some(high), Some(low)) = (hex(1), hex(2))
            && high * 16 + low >= 32
        {
            out.push((high * 16 + low) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| path.into())
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// Everything an agent writes is markdown.
pub fn parse(text: &str) -> Document {
    let mut events = TextMergeStream::new(Parser::new_ext(text, options()));
    blocks(&mut events, 0)
}

/// People paste logs, paths and names such as `__init__` that markdown would
/// alter. Keep their text as typed, apart from code, links and images.
pub fn parse_prompt(text: &str) -> Document {
    let mut out = vec![];
    let mut line = Line::default();
    let mut done = 0;
    let mut events = Parser::new_ext(text, options()).into_offset_iter();
    while let Some((event, range)) = events.next() {
        if range.start < done {
            continue;
        }
        let before = &text[done..range.start];
        match event {
            Event::Code(code) => {
                line.text(before);
                line.code(&code);
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                line.text(before);
                line.flush(&mut out);
                let mut body = String::new();
                for (event, _) in events.by_ref() {
                    match event {
                        Event::Text(s) => body.push_str(&s),
                        Event::End(_) => break,
                        _ => {}
                    }
                }
                out.push(code_block(&info, body));
            }
            Event::Start(Tag::Link { dest_url, .. }) if Link::parse(&dest_url).is_some() => {
                line.text(before);
                line.open(&dest_url, false);
                line.text(&label(&mut events.by_ref().map(|(event, _)| event)));
                line.close();
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                line.text(before);
                line.open(&dest_url, true);
                line.text(&label(&mut events.by_ref().map(|(event, _)| event)));
                line.close();
            }
            _ => continue,
        }
        done = range.end;
    }
    line.text(&text[done..]);
    line.flush(&mut out);
    out
}

/// Reads up to the end of the current element and keeps only its text.
fn label<'a>(events: &mut impl Iterator<Item = Event<'a>>) -> String {
    let mut depth = 1;
    let mut out = String::new();
    for event in events {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Text(s) | Event::Code(s) | Event::Html(s) | Event::InlineHtml(s) => {
                out.push_str(&s)
            }
            Event::SoftBreak | Event::HardBreak => out.push(' '),
            _ => {}
        }
    }
    out
}

fn code_block(info: &str, mut text: String) -> Block {
    text.truncate(text.trim_end().len());
    let language: String = info
        .split([' ', ',', '{'])
        .next()
        .unwrap_or_default()
        .chars()
        .take(24)
        .collect();
    Block::Code(Code {
        tokens: highlight::highlight(&language.to_ascii_lowercase(), &text),
        language,
        text,
    })
}

/// The inline content collected for one block.
#[derive(Default)]
struct Line {
    spans: Vec<Inline>,
    bold: usize,
    italic: usize,
    strike: usize,
    link: Option<Link>,
    /// Waits for the first text of the link.
    icon: Option<Icon>,
    linked: bool,
}
impl Line {
    fn push(&mut self, text: &str, code: bool, link: Option<Link>, icon: Option<Icon>) {
        if text.is_empty() {
            return;
        }
        let next = Inline {
            text: text.into(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link,
            icon,
        };
        if !code
            && icon.is_none()
            && let Some(last) = self.spans.last_mut()
            && (last.bold, last.italic, last.strike, last.code)
                == (next.bold, next.italic, next.strike, false)
            && last.link == next.link
            // An image without a target must not absorb the text after it.
            && (last.icon.is_none() || self.linked)
        {
            last.text.push_str(text);
        } else {
            self.spans.push(next);
        }
    }
    fn text(&mut self, mut text: &str) {
        if self.linked {
            let icon = self.icon.take();
            return self.push(text, false, self.link.clone(), icon);
        }
        while let Some((start, end)) = address(text) {
            self.push(&text[..start], false, None, None);
            let url = &text[start..end];
            let link = Link::parse(url);
            let icon = link.as_ref().map(Link::icon);
            self.push(url, false, link, icon);
            text = &text[end..];
        }
        self.push(text, false, None, None);
    }
    fn code(&mut self, text: &str) {
        let icon = self.icon.take();
        self.push(text, true, self.link.clone(), icon);
    }
    fn open(&mut self, target: &str, image: bool) {
        // An image inside a link keeps the link's own target.
        if !self.linked {
            self.link = Link::parse(target);
        }
        self.linked = true;
        self.icon = if image {
            Some(Icon::Image)
        } else {
            self.link.as_ref().map(Link::icon)
        };
    }
    fn close(&mut self) {
        // An image without a description still needs a mark.
        if self.icon == Some(Icon::Image) {
            self.text("Image");
        }
        self.link = None;
        self.icon = None;
        self.linked = false;
    }
    fn flush(&mut self, out: &mut Document) {
        let mut spans = std::mem::take(&mut self.spans);
        if let Some(first) = spans.first_mut() {
            let kept = first.text.trim_start_matches(['\n', '\r']).len();
            first.text.drain(..first.text.len() - kept);
        }
        if let Some(last) = spans.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        spans.retain(|s| !s.text.is_empty());
        if !spans.is_empty() {
            out.push(Block::Text(spans));
        }
    }
}

/// Finds a bare web address, without the punctuation that ends a sentence.
fn address(text: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(at) = text[from..].find("http") {
        let start = from + at;
        let rest = &text[start..];
        from = start + 4;
        let Some(prefix) = ["https://", "http://"]
            .into_iter()
            .find(|p| rest.starts_with(p))
        else {
            continue;
        };
        if text[..start].ends_with(char::is_alphanumeric) {
            continue;
        }
        let mut url = &rest[..rest
            .find(|c: char| c.is_whitespace() || c.is_control() || "<>\"`|".contains(c))
            .unwrap_or(rest.len())];
        loop {
            let unmatched =
                url.ends_with(')') && url.matches(')').count() > url.matches('(').count();
            if unmatched
                || url.ends_with(['.', ',', ';', ':', '!', '?', '\'', '*', '_', ']', '’', '”'])
            {
                url = &url[..url.len() - url.chars().next_back().map_or(0, char::len_utf8)];
            } else {
                break;
            }
        }
        if url.len() > prefix.len() {
            return Some((start, start + url.len()));
        }
    }
    None
}

/// Reads blocks up to the end of the element that contains them.
fn blocks<'a>(events: &mut impl Iterator<Item = Event<'a>>, depth: usize) -> Document {
    let mut out = vec![];
    let mut line = Line::default();
    while let Some(event) = events.next() {
        match event {
            Event::Text(s) => line.text(&s),
            Event::Code(s) => line.code(&s),
            Event::SoftBreak => line.text(" "),
            Event::HardBreak => line.text("\n"),
            Event::TaskListMarker(done) => line.text(if done { "☑ " } else { "☐ " }),
            Event::Html(s) | Event::InlineHtml(s) => {
                let tag = s.trim();
                if ["<br>", "<br/>", "<br />"].contains(&tag) {
                    line.text("\n")
                } else if !tag.starts_with("<!--") {
                    line.text(&s)
                }
            }
            Event::Rule => {
                line.flush(&mut out);
                out.push(Block::Rule)
            }
            Event::Start(Tag::Strong) => line.bold += 1,
            Event::End(TagEnd::Strong) => line.bold -= 1,
            Event::Start(Tag::Emphasis) => line.italic += 1,
            Event::End(TagEnd::Emphasis) => line.italic -= 1,
            Event::Start(Tag::Strikethrough) => line.strike += 1,
            Event::End(TagEnd::Strikethrough) => line.strike -= 1,
            Event::Start(Tag::Link { dest_url, .. }) => line.open(&dest_url, false),
            Event::Start(Tag::Image { dest_url, .. }) => {
                let inside = line.linked;
                line.open(&dest_url, true);
                line.text(&label(events));
                if !inside {
                    line.close();
                }
            }
            Event::End(TagEnd::Link) => line.close(),
            Event::End(_) => break,
            Event::Start(tag) => {
                line.flush(&mut out);
                if depth >= MAX_DEPTH {
                    line.text(&label(events));
                    line.flush(&mut out);
                    continue;
                }
                match tag {
                    Tag::Heading { level, .. } => {
                        out.push(Block::Heading(level as u8, inlines(events, depth)))
                    }
                    Tag::BlockQuote(_) => out.push(Block::Quote(blocks(events, depth + 1))),
                    Tag::CodeBlock(kind) => {
                        let info = match kind {
                            CodeBlockKind::Fenced(info) => info,
                            CodeBlockKind::Indented => "".into(),
                        };
                        out.push(code_block(&info, label(events)))
                    }
                    Tag::List(start) => {
                        let mut items = vec![];
                        while let Some(Event::Start(_)) = events.next() {
                            items.push(blocks(events, depth + 1));
                        }
                        out.push(Block::List(start, items))
                    }
                    Tag::Table(_) => {
                        let mut rows = vec![];
                        while let Some(Event::Start(_)) = events.next() {
                            let mut row = vec![];
                            while let Some(Event::Start(_)) = events.next() {
                                row.push(inlines(events, depth));
                            }
                            rows.push(row)
                        }
                        out.push(Block::Table(rows))
                    }
                    _ => out.append(&mut blocks(events, depth + 1)),
                }
            }
            _ => {}
        }
    }
    line.flush(&mut out);
    out
}
fn inlines<'a>(events: &mut impl Iterator<Item = Event<'a>>, depth: usize) -> Vec<Inline> {
    match blocks(events, depth + 1).pop() {
        Some(Block::Text(spans)) => spans,
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Vec<Inline> {
        match &parse(text)[..] {
            [Block::Text(spans)] => spans.clone(),
            other => panic!("{other:?}"),
        }
    }
    fn plain(spans: &[Inline]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }
    fn web(url: &str) -> Option<Link> {
        Some(Link::Web(url.into()))
    }
    fn file(path: &str) -> Option<Link> {
        Some(Link::File(path.into()))
    }

    #[test]
    fn a_reply_keeps_its_links_code_lists_and_tables() {
        let doc = parse(
            "[PR #48](https://github.com/a/b/pull/48) is **ready**.\n\n\
             - **Fix:** the `*ngIf` change\n- [x] Done\n\n\
             ```powershell\ncmd /c \"rmdir\"\n```\n\n\
             | File | State |\n| --- | --- |\n| a.rs | ok |\n",
        );
        let [
            Block::Text(first),
            Block::List(None, items),
            Block::Code(code),
            Block::Table(rows),
        ] = &doc[..]
        else {
            panic!("{doc:?}")
        };
        assert_eq!(first[0].link, web("https://github.com/a/b/pull/48"));
        assert_eq!(first[0].icon, Some(Icon::GitHub));
        assert!(first[2].bold && first[2].text == "ready");
        let Block::Text(item) = &items[0][0] else {
            panic!()
        };
        assert!(item[2].code && item[2].text == "*ngIf");
        assert_eq!(items[1], [Block::Text(line("☑ Done"))]);
        assert_eq!(code.language, "powershell");
        assert_eq!(code.text, "cmd /c \"rmdir\"");
        assert_eq!(rows.len(), 2);
        assert_eq!(plain(&rows[1][0]), "a.rs");
    }
    #[test]
    fn link_targets_are_limited_to_the_web_and_plain_paths() {
        for (target, expected) in [
            ("https://dev.azure.com/x", web("https://dev.azure.com/x")),
            ("C:/a/b.rs:42", file("C:/a/b.rs")),
            ("/C:/a/b.rs:42:7", file("C:/a/b.rs")),
            ("file:///C:/a%20b/c.rs#L4", file("C:/a b/c.rs")),
            ("src/lib.rs:3", file("src/lib.rs")),
            ("C:/a.txt:stream", None),
            ("javascript:alert(1)", None),
            ("ms-settings:sound", None),
            ("t3-thread://a/b", None),
            ("https://", None),
            ("#heading", None),
        ] {
            assert_eq!(Link::parse(target), expected, "{target}");
        }
        let icon = |s| Link::parse(s).unwrap().icon();
        assert_eq!(icon("https://dev.azure.com/x"), Icon::Microsoft);
        assert_eq!(icon("https://notgithub.com/"), Icon::Globe);
        assert_eq!(icon("https://github.com@evil.example/"), Icon::Globe);
        assert_eq!(icon("C:/cia-v"), Icon::Folder);
        assert_eq!(icon("C:/a.b/c.rs"), Icon::File);
        // Unsupported targets stay readable.
        let spans = line("See [this thread](t3-thread://a/b).");
        assert_eq!(plain(&spans), "See this thread.");
        assert!(spans.iter().all(|s| s.link.is_none()));
    }
    #[test]
    fn bare_addresses_become_links_without_trailing_punctuation() {
        let spans = line("Open (https://a.example/x_(y)_z), then xhttps://b or http://.");
        assert_eq!(spans[1].text, "https://a.example/x_(y)_z");
        assert_eq!(spans[1].link, web("https://a.example/x_(y)_z"));
        assert_eq!(spans.len(), 3);
    }
    #[test]
    fn prompts_keep_text_that_markdown_would_change() {
        let raw = "# not a title\n  __init__ <b> a*b*c\n1. one";
        assert!(matches!(&parse_prompt(raw)[..], [Block::Text(s)] if plain(s) == raw));
        let doc = parse_prompt(
            "Fix `x` ![shot.png](t3-context://v1/image/1) now\n\n```rs\nfn a() {}\n```\nThanks",
        );
        let [Block::Text(first), Block::Code(code), Block::Text(last)] = &doc[..] else {
            panic!("{doc:?}")
        };
        assert_eq!(plain(first), "Fix x shot.png now");
        assert_eq!(first[3].icon, Some(Icon::Image));
        assert_eq!(first[4].text, " now");
        assert_eq!(code.text, "fn a() {}");
        assert_eq!(plain(last), "Thanks");
    }
    #[test]
    fn unfinished_and_deeply_nested_text_is_safe() {
        assert!(
            matches!(&parse("Hi\n```rust\nlet a")[..], [_, Block::Code(c)] if c.text == "let a")
        );
        let deep = format!("{} end", ">".repeat(20_000));
        assert!(format!("{:?}", parse(&deep)).contains("end"));
        let deep = format!("{}x{}", "[".repeat(5_000), "](a)".repeat(5_000));
        assert!(!parse(&deep).is_empty());
    }
}
