//! What a person can ask for out loud, and how text sounds when read back.
//! Everything is matched here, so a request costs nothing and stays on this PC.
use crate::markdown::{Block, Document, Inline};
use crate::t3::{Sidebar, Thread};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Which threads are waiting for an answer.
    Waiting,
    Running,
    Finished,
    /// A thread by name, or the one being discussed when empty.
    Open(String),
    Read(String),
    /// More of a long reply.
    More,
    Repeat,
    Reply(String),
    Send,
    Cancel,
    Stop,
    Close,
    NextSong,
    PreviousSong,
    PauseMusic,
    PlayMusic,
    /// Permissions always need a click.
    Permission,
    Unknown,
}

const FILLER: &[&str] = &[
    "a",
    "an",
    "the",
    "my",
    "me",
    "up",
    "thread",
    "threads",
    "chat",
    "conversation",
    "one",
    "about",
    "called",
    "named",
    "please",
    "for",
    "on",
    "in",
    "to",
    "of",
    "from",
    "last",
    "latest",
    "newest",
    "reply",
    "response",
    "message",
    "answer",
    "it",
    "that",
    "this",
    "out",
    "loud",
    "aloud",
];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn topic(words: &[String]) -> String {
    let kept: Vec<_> = words
        .iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .cloned()
        .collect();
    kept.join(" ")
}

/// The rest of the sentence as it was spoken, after its first words.
fn after(text: &str, skip: usize) -> String {
    let mut rest = text;
    for _ in 0..skip {
        rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
        rest = rest.trim_start_matches(|c: char| c.is_alphanumeric() || "'’".contains(c));
    }
    rest.trim_start_matches(|c: char| c.is_whitespace() || ",.:;-–—".contains(c))
        .trim_end()
        .to_owned()
}

pub fn parse(text: &str) -> Request {
    let mut all = words(text);
    let mut skipped = 0;
    let polite = [
        "hey", "ok", "okay", "perch", "please", "um", "uh", "can", "could", "you", "yes", "and",
        "now",
    ];
    while all.len() > 1 && polite.contains(&all[0].as_str()) {
        all.remove(0);
        skipped += 1;
    }
    while all.len() > 1 && all.last().is_some_and(|w| w == "please" || w == "now") {
        // Only for matching. A reply keeps its own words.
        if ["reply", "respond", "answer", "say", "tell"].contains(&all[0].as_str()) {
            break;
        }
        all.pop();
    }
    let line = all.join(" ");
    let first = all.first().map_or("", String::as_str);
    let has = |w: &str| all.iter().any(|x| x == w);
    match line.as_str() {
        "send" | "send it" | "send that" | "send the reply" | "send the message" | "yes" => {
            return Request::Send;
        }
        "cancel" | "cancel it" | "cancel that" | "never mind" | "nevermind" | "dont send"
        | "dont send it" | "dont send that" | "do not send it" | "do not send" | "no" => {
            return Request::Cancel;
        }
        "stop" | "stop reading" | "stop talking" | "be quiet" | "quiet" => return Request::Stop,
        "close" | "close it" | "close that" | "hide" | "go away" => return Request::Close,
        "continue" | "keep going" | "go on" | "more" | "read more" | "keep reading"
        | "read the rest" => return Request::More,
        "repeat" | "repeat that" | "say that again" | "again" | "what was that" => {
            return Request::Repeat;
        }
        _ => {}
    }
    if ["approve", "allow", "accept", "deny", "decline", "reject"].contains(&first) {
        return Request::Permission;
    }
    // Checked before anything that looks for words anywhere in the sentence.
    if first == "reply" || first == "respond" {
        let lead = usize::from(
            all.get(1)
                .is_some_and(|w| ["with", "saying", "that", "and"].contains(&w.as_str())),
        );
        let more = usize::from(lead == 1 && all.get(2).is_some_and(|w| w == "say"));
        return Request::Reply(after(text, skipped + 1 + lead + more));
    }
    if first == "tell" && all.get(1).is_some_and(|w| w == "it" || w == "them") {
        let lead = usize::from(all.get(2).is_some_and(|w| w == "to" || w == "that"));
        return Request::Reply(after(text, skipped + 2 + lead));
    }
    if has("song") || has("track") || has("music") || has("spotify") {
        if ["skip", "next"].contains(&first) {
            return Request::NextSong;
        }
        if ["previous", "back"].contains(&first) || line.starts_with("go back") {
            return Request::PreviousSong;
        }
        if ["pause", "stop"].contains(&first) {
            return Request::PauseMusic;
        }
        if ["play", "resume"].contains(&first) {
            return Request::PlayMusic;
        }
    }
    if ["open", "show", "read", "go", "switch"].contains(&first) {
        let rest = topic(&all[1..]);
        return if first == "read" {
            Request::Read(rest)
        } else {
            Request::Open(rest)
        };
    }
    if first.starts_with("what") || first == "who" || first == "anything" || first == "which" {
        if has("need") || has("needs") || has("waiting") || has("attention") {
            return Request::Waiting;
        }
        if has("running") || has("working") {
            return Request::Running;
        }
        if has("finished") || has("done") || has("completed") {
            return Request::Finished;
        }
        if has("say") || has("said") {
            let rest: Vec<_> = all[1..]
                .iter()
                .filter(|w| !["did", "say", "said"].contains(&w.as_str()))
                .cloned()
                .collect();
            return Request::Read(topic(&rest));
        }
    }
    Request::Unknown
}

/// The thread whose title best fits, preferring recent and unsettled ones.
pub fn find<'a>(list: &'a Sidebar, query: &str) -> Option<&'a Thread> {
    let wanted = words(query);
    list.threads
        .values()
        .map(|thread| &**thread)
        .filter(|t| !t.child && t.parent.is_empty() && !t.detached)
        .filter_map(|thread| {
            let title = words(&thread.title);
            let project = list
                .project(&thread.project)
                .map(|p| words(&p.title))
                .unwrap_or_default();
            let fits = |want: &String, have: &[String]| {
                have.iter().any(|w| {
                    w == want
                        || want.len() > 3 && w.starts_with(want.as_str())
                        || w.len() > 3 && want.starts_with(w.as_str())
                })
            };
            // A project name helps, but its title decides.
            let score: usize = wanted
                .iter()
                .map(|w| {
                    if fits(w, &title) {
                        2
                    } else {
                        usize::from(fits(w, &project))
                    }
                })
                .sum();
            // Speech gets names slightly wrong, so allow a miss in longer requests.
            (score >= wanted.len() && (wanted.is_empty() || score > 0)).then_some((
                score,
                !thread.settled,
                thread.updated,
                thread,
            ))
        })
        .max_by_key(|(score, open, updated, _)| (*score, *open, *updated))
        .map(|(.., thread)| thread)
}

/// Prose for a voice. Code and tables are described.
pub fn prose(body: &Document) -> String {
    let mut out = String::new();
    speak(body, &mut out);
    out.trim().to_owned()
}

fn sentence(out: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(text);
    if !text.ends_with(['.', '!', '?', ':', ';', ',']) {
        out.push('.');
    }
}

fn inline(parts: &[Inline]) -> String {
    let mut text = String::new();
    for part in parts {
        if part.text.contains("://") {
            text.push_str("a link");
        } else {
            text.push_str(&part.text);
        }
    }
    text
}

fn speak(body: &Document, out: &mut String) {
    for block in body {
        match block {
            Block::Text(parts) | Block::Heading(_, parts) => sentence(out, &inline(parts)),
            Block::List(start, items) => {
                for (i, item) in items.iter().enumerate() {
                    if let Some(first) = start {
                        sentence(out, &format!("{}:", first + i as u64));
                    }
                    speak(item, out);
                }
            }
            Block::Quote(inner) => speak(inner, out),
            Block::Code(code) => {
                let lines = code.text.trim().lines().count();
                let lines = match lines {
                    1 => "one line".to_owned(),
                    n => format!("{n} lines"),
                };
                sentence(out, &format!("There's a code block of {lines}"));
            }
            Block::Table(rows) => sentence(
                out,
                &format!("There's a table with {} rows", rows.len().saturating_sub(1)),
            ),
            Block::Rule => {}
        }
    }
}

/// Splits after a sentence, so a long reply can be read in parts.
pub fn split(text: &str, limit: usize) -> (&str, &str) {
    let Some((end, _)) = text.char_indices().nth(limit) else {
        return (text, "");
    };
    let part = &text[..end];
    let cut = part
        .rmatch_indices(['.', '!', '?'])
        .map(|(i, mark)| i + mark.len())
        .find(|&i| text[i..].starts_with(char::is_whitespace))
        .or_else(|| part.rfind(' '))
        .unwrap_or(end);
    (text[..cut].trim_end(), text[cut..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn everyday_phrases_are_understood() {
        use Request::*;
        let open = |s: &str| Open(s.into());
        let read = |s: &str| Read(s.into());
        for (said, want) in [
            ("What needs me?", Waiting),
            ("Hey Perch, what's waiting for me?", Waiting),
            ("What's running?", Running),
            ("What finished?", Finished),
            ("Open the README thread.", open("readme")),
            ("Can you open up the mixer thread, please?", open("mixer")),
            ("Open it.", open("")),
            ("Read me the last response.", read("")),
            ("Read the search filter thread", read("search filter")),
            ("What did it say?", read("")),
            ("Keep going.", More),
            ("Say that again.", Repeat),
            ("Send it.", Send),
            ("Yes, send it.", Send),
            ("Don't send it.", Cancel),
            ("Never mind.", Cancel),
            ("Stop.", Stop),
            ("Skip this song.", NextSong),
            ("Pause the music.", PauseMusic),
            ("Approve it.", Permission),
            ("Yes, allow that.", Permission),
            ("The weather is nice.", Unknown),
            ("", Unknown),
        ] {
            assert_eq!(parse(said), want, "{said}");
        }
    }

    #[test]
    fn a_reply_keeps_the_words_as_spoken() {
        for (said, want) in [
            ("Reply: use the second option.", "use the second option."),
            (
                "Okay, reply with Yes, send it to Sam's branch now.",
                "Yes, send it to Sam's branch now.",
            ),
            ("Tell it to stop the music test.", "stop the music test."),
            ("Reply and say don't open the port.", "don't open the port."),
            ("Respond, looks good, please.", "looks good, please."),
            ("Reply.", ""),
        ] {
            assert_eq!(parse(said), Request::Reply(want.into()), "{said}");
        }
    }

    #[test]
    fn threads_are_found_by_title_then_recency() {
        let thread = |id: &str, title: &str, updated, settled| {
            (
                id.to_owned(),
                Arc::new(Thread {
                    id: id.into(),
                    title: title.into(),
                    updated,
                    settled,
                    ..Default::default()
                }),
            )
        };
        let list = Sidebar {
            threads: [
                thread("a", "Fix the search filter", 10, false),
                thread("b", "Refresh the README", 20, false),
                thread("c", "Search index cleanup", 30, true),
                thread("d", "Tune the mixer", 5, false),
            ]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        let found = |q: &str| find(&list, q).map(|t| t.id.as_str());
        assert_eq!(found("search filter"), Some("a"));
        assert_eq!(found("readme"), Some("b"));
        assert_eq!(found("mixers"), Some("d"));
        // Both match, so the one still open wins.
        assert_eq!(found("search"), Some("a"));
        assert_eq!(found("billing"), None);
    }

    #[test]
    fn replies_are_read_as_prose() {
        let body = crate::markdown::parse(
            "## Done\n\nI fixed `sync.rs`, see https://example.com/x\n\n```rust\nlet a = 1;\nlet b = 2;\n```\n\n- First\n- Second\n\n| A | B |\n|---|---|\n| 1 | 2 |",
        );
        let text = prose(&body);
        assert!(
            text.starts_with("Done. I fixed sync.rs, see a link."),
            "{text}"
        );
        assert!(text.contains("There's a code block of 2 lines. First. Second."));
        assert!(text.ends_with("There's a table with 1 rows."));
        assert!(!text.contains("let a"));
    }

    #[test]
    fn long_text_splits_between_sentences() {
        let text = "One is short. Version 1.5 is next. Then the end.";
        assert_eq!(
            split(text, 30),
            ("One is short.", "Version 1.5 is next. Then the end.")
        );
        assert_eq!(split(text, 500), (text, ""));
        assert_eq!(split("ééé ééé", 5), ("ééé", "ééé"));
    }
}
