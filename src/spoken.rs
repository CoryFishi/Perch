//! What a person can ask for out loud, and how text sounds when read back.
//! Match locally first. Only an unmatched question can use optional assistance.
use crate::markdown::{Block, Document, Inline};

pub mod assist;
mod names;
pub use names::{choose, destination, find, output};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Which threads are waiting for an answer.
    Waiting,
    Running,
    Finished,
    Failed,
    /// A thread by name, or the one being discussed when empty.
    Open(String),
    Read(String),
    /// What an agent wants to know, or which permission it needs.
    Asking(String),
    /// Marks an answer to its question. Sending it takes a click.
    Pick(String),
    Show(Place),
    /// More of a long reply.
    More,
    Repeat,
    Reply {
        /// The thread's name, or none for the one being discussed.
        to: Option<String>,
        text: String,
    },
    /// The words after "new thread". `direct` when a pause sets them apart.
    Start {
        rest: String,
        direct: bool,
    },
    Send,
    /// Agreement alone. It never sends anything.
    Yes,
    Cancel,
    Stop,
    Close,
    NextSong,
    PreviousSong,
    PauseMusic,
    PlayMusic,
    Song,
    Shuffle(bool),
    Volume {
        /// Spotify's own level rather than everything.
        music: bool,
        level: Level,
    },
    /// The microphone, or a question about it.
    Mute(Option<bool>),
    /// Where sound plays, or a question about it when empty.
    Output(String),
    Help,
    /// Permissions always need a click.
    Permission,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Threads,
    Scratch,
    Sound,
    Music,
    Settings,
    Spotify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ask,
    To(u8),
    By(i8),
}

const FILLER: &[&str] = &[
    "a",
    "an",
    "the",
    "my",
    "our",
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
    "with",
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
/// "Hey Perch" as speech models hear it.
const NAMES: &[&str] = &[
    "perch", "purge", "birch", "perk", "perks", "church", "porch", "parch",
];
const THREAD: &[&str] = &["thread", "chat", "conversation", "agent"];
const ASKS: &[&str] = &[
    "what", "whats", "who", "whos", "which", "how", "hows", "is", "are", "am", "do", "does", "did",
    "has", "have", "any", "anything", "if", "whether",
];
const TUNE: &[&str] = &[
    "song", "songs", "track", "music", "spotify", "tune", "album", "playlist",
];
const WORN: &[&str] = &[
    "headphones",
    "headphone",
    "headset",
    "earphones",
    "earbuds",
    "buds",
    "airpods",
];
const SPEAKERS: &[&str] = &["speakers", "speaker"];
/// Two words in speech that titles often need whole.
const PAIRED: &[&str] = &[
    "log", "sign", "clean", "set", "pop", "roll", "build", "start", "back", "mark", "hook",
    "check", "speed", "drop", "follow", "opt", "plug", "warm",
];

fn words(text: &str) -> Vec<String> {
    Heard::new(text).words
}

fn any(words: &[String], list: &[&str]) -> bool {
    words.iter().any(|w| list.contains(&w.as_str()))
}

/// What was said, as plain words that still know their place in the text.
struct Heard<'a> {
    text: &'a str,
    words: Vec<String>,
    /// Where each word starts and ends.
    spans: Vec<(usize, usize)>,
}

impl<'a> Heard<'a> {
    fn new(text: &'a str) -> Self {
        let part = |c: char| c.is_alphanumeric() || "'’".contains(c);
        let (mut words, mut spans) = (Vec::new(), Vec::new());
        let mut at = 0;
        while let Some(start) = text[at..].find(part).map(|i| at + i) {
            let end = text[start..]
                .find(|c| !part(c))
                .map_or(text.len(), |i| start + i);
            let word = text[start..end].to_lowercase().replace(['\'', '’'], "");
            if !word.is_empty() {
                words.push(word);
                spans.push((start, end));
            }
            at = end;
        }
        Self { text, words, spans }
    }
    fn word(&self, i: usize) -> &str {
        self.words.get(i).map_or("", String::as_str)
    }
    /// The sentence as it was spoken, from this word on.
    fn rest(&self, from: usize) -> String {
        let start = match from.checked_sub(1).and_then(|i| self.spans.get(i)) {
            Some((_, end)) => *end,
            None if from == 0 => 0,
            None => self.text.len(),
        };
        self.text[start..]
            .trim_start_matches(|c: char| c.is_whitespace() || ",.:;!?-–—".contains(c))
            .trim_end()
            .to_owned()
    }
    /// Punctuation before this word, as in "Reply: that works".
    fn pause(&self, i: usize) -> bool {
        let Some(before) = i.checked_sub(1).and_then(|i| self.spans.get(i)) else {
            return false;
        };
        let next = self.spans.get(i).map_or(self.text.len(), |s| s.0);
        let gap = &self.text[before.1..next];
        gap.contains([':', '–', '—'])
            || gap.contains(char::is_whitespace) && gap.contains([',', '.', ';', '!', '?', '-'])
    }
}

/// What is left of a request once the words that carry it are gone.
fn topic(words: &[String]) -> String {
    const ENDS: &[&str] = &[
        "a", "an", "the", "my", "our", "me", "up", "out", "from", "in", "on", "of", "to", "for",
        "about", "last", "latest", "newest", "that", "this", "it",
    ];
    // Everything between "the" and "thread" is its name, as in "the reply
    // button thread".
    let marker = words.iter().position(|w| THREAD.contains(&w.as_str()));
    let name = marker.map_or(0..0, |end| {
        let start = words[..end]
            .iter()
            .rposition(|w| ENDS.contains(&w.as_str()));
        start.map_or(0, |i| i + 1)..end
    });
    let mut kept = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = words[i].as_str();
        let next = words.get(i + 1).map_or("", String::as_str);
        if word == "read" && next == "me" {
            kept.push("readme");
            i += 2;
        } else if PAIRED.contains(&word) && ["in", "up", "on", "out", "off"].contains(&next) {
            kept.extend([word, next]);
            i += 2;
        } else {
            if name.contains(&i) || !FILLER.contains(&word) {
                kept.push(word)
            }
            i += 1;
        }
    }
    kept.join(" ")
}

/// Words that only lead up to the request.
fn lead(all: &[String]) -> usize {
    const WISHES: [&[&str]; 7] = [
        &["go", "ahead", "and"],
        &["i", "want", "you", "to"],
        &["i", "want", "to"],
        &["i", "need", "you", "to"],
        &["id", "like", "you", "to"],
        &["id", "like", "to"],
        &["lets"],
    ];
    let mut at = 0;
    loop {
        let rest = &all[at..];
        let next = rest.get(1).map_or("", String::as_str);
        let count = match rest.first().map_or("", String::as_str) {
            "hey" | "hi" | "hello" | "ok" | "okay" => 1 + usize::from(NAMES.contains(&next)),
            "perch" | "please" | "um" | "uh" | "er" | "so" | "well" | "just" | "now" | "and"
            | "then" | "can" | "could" | "would" | "will" | "you" | "yes" | "yeah" | "yep"
            | "actually" => 1,
            // "No, send it" isn't clear enough to act on.
            "no" | "wait"
                if ["dont", "do", "never", "cancel", "stop", "forget", "scratch"]
                    .contains(&next) =>
            {
                1
            }
            _ => WISHES
                .iter()
                .find(|wish| wish.len() <= rest.len() && wish.iter().zip(rest).all(|(a, b)| a == b))
                .map_or(0, |wish| wish.len()),
        };
        if count == 0 || at + count >= all.len() {
            return at;
        }
        at += count;
    }
}

fn agrees(all: &[String]) -> bool {
    const STARTS: [&str; 14] = [
        "yes",
        "yeah",
        "yep",
        "yup",
        "sure",
        "ok",
        "okay",
        "go",
        "do",
        "sounds",
        "correct",
        "perfect",
        "great",
        "absolutely",
    ];
    const MORE: [&str; 9] = [
        "ahead", "it", "that", "for", "good", "please", "thats", "right", "perch",
    ];
    STARTS.contains(&all[0].as_str())
        && all
            .iter()
            .all(|w| STARTS.contains(&w.as_str()) || MORE.contains(&w.as_str()))
}

fn fixed(line: &str) -> Option<Request> {
    Some(match line {
        "send" | "send it" | "send that" | "send this" | "send the reply" | "send the message" => {
            Request::Send
        }
        "cancel" | "cancel it" | "cancel that" | "never mind" | "nevermind" | "dont send"
        | "dont send it" | "dont send that" | "do not send it" | "do not send" | "no" | "nope"
        | "no thanks" | "no thank you" | "scratch that" | "forget it" | "forget that"
        | "discard it" | "discard that" | "delete it" | "delete that" => Request::Cancel,
        "stop" | "stop it" | "stop that" | "stop reading" | "stop talking" | "be quiet"
        | "quiet" | "shut up" | "hush" | "thanks" | "thank you" | "thats all" | "thats enough"
        | "not yet" | "wait" | "hold on" | "dont send it yet" | "dont send that yet" => {
            Request::Stop
        }
        "close" | "close it" | "close that" | "close the panel" | "close the window"
        | "close the thread" | "close perch" | "minimize" | "hide" | "hide it" | "go away" => {
            Request::Close
        }
        "continue" | "keep going" | "go on" | "more" | "read more" | "keep reading"
        | "read the rest" | "read on" | "carry on" | "tell me more" | "whats next" | "and then" => {
            Request::More
        }
        "repeat" | "repeat that" | "say that again" | "say it again" | "again"
        | "what was that" | "what did you say" | "come again" | "pardon" => Request::Repeat,
        "back" | "go back" => Request::Show(Place::Threads),
        "skip" | "skip it" | "skip this" | "skip that" | "skip this one" | "skip ahead"
        | "next" | "next one" | "play the next one" => Request::NextSong,
        "previous" | "previous one" => Request::PreviousSong,
        "pause" | "pause it" | "pause that" | "stop playing" => Request::PauseMusic,
        "play" | "play it" | "resume" | "unpause" => Request::PlayMusic,
        "whos this by" | "who is this by" | "who sings this" => Request::Song,
        "help"
        | "voice commands"
        | "list voice commands"
        | "what commands can i use"
        | "what voice commands can i use"
        | "what are the voice commands"
        | "what can i do"
        | "what can i do here"
        | "what can i do with you"
        | "what else can i do"
        | "what can i say"
        | "what else can i say"
        | "what can i ask"
        | "what can you do"
        | "what do i say" => Request::Help,
        _ => return None,
    })
}

pub fn parse(text: &str) -> Request {
    let heard = Heard::new(text);
    if heard.words.is_empty() {
        return Request::Unknown;
    }
    if agrees(&heard.words) {
        return Request::Yes;
    }
    let mut from = lead(&heard.words);
    let mut to = heard.words.len();
    // Only for matching. A message keeps its own words.
    while to > from + 1 {
        to -= match (heard.word(to - 2), heard.word(to - 1)) {
            ("thank", "you") | ("for", "me") if to > from + 2 => 2,
            (_, "please" | "now" | "thanks") => 1,
            _ => break,
        };
    }
    let line = heard.words[from..to].join(" ");
    // In "yes, can I do?" the lead swallowed "can" along with the misheard "what".
    if from > 0
        && heard.word(from - 1) == "can"
        && matches!(line.as_str(), "i do" | "i say" | "i ask")
    {
        return Request::Help;
    }
    if let Some(request) = fixed(&line) {
        return request;
    }
    // "Show me what's running" is a question.
    if ["tell", "show", "read"].contains(&heard.word(from)) {
        let next = from + 1 + usize::from(heard.word(from + 1) == "me");
        if next < to && ASKS.contains(&heard.word(next)) {
            from = next
        }
    }
    let said = &heard.words[from..to];
    let first = said[0].as_str();
    if ["approve", "allow", "accept", "deny", "decline", "reject"].contains(&first) {
        return Request::Permission;
    }
    if ["dont", "never", "not"].contains(&first) || said.starts_with(&["do".into(), "not".into()]) {
        return Request::Unknown;
    }
    // Checked before anything that looks for words anywhere in the sentence.
    message(&heard, from)
        .or_else(|| start(&heard, from))
        .or_else(|| go(said))
        .or_else(|| sound(said))
        .or_else(|| pick(said))
        .or_else(|| question(said))
        .unwrap_or(Request::Unknown)
}

/// A reply, and who it is for.
fn message(heard: &Heard, from: usize) -> Option<Request> {
    let word = |i: usize| heard.word(from + i);
    let tell = ["tell", "ask", "message"].contains(&word(0));
    let mut at = from
        + match word(0) {
            "reply" | "respond" | "tell" | "ask" | "message" => 1,
            "send" | "write" | "leave"
                if word(1) == "a" && ["reply", "message", "response"].contains(&word(2)) =>
            {
                3
            }
            _ => return None,
        };
    if tell && ["me", "us", ""].contains(&heard.word(at)) {
        return None;
    }
    let paused = heard.pause(at);
    let mut to = None;
    let addressed = tell || heard.word(at) == "to" && (!paused || names_thread(heard, at + 1));
    if addressed {
        (to, at) = recipient(heard, at + usize::from(!tell), tell);
    }
    // "Reply: that works" keeps its first word. "Reply that it works" doesn't.
    let joins = !heard.pause(at);
    let lead = match heard.word(at) {
        "saying" => 1,
        "with" | "that" if joins => 1,
        "to" if tell => 1,
        "and" if joins => 1 + usize::from(heard.word(at + 1) == "say"),
        _ => 0,
    };
    let text = heard.rest(at + lead);
    Some(Request::Reply { to, text })
}

/// Whether "thread" comes up before the next pause.
fn names_thread(heard: &Heard, from: usize) -> bool {
    (from..heard.words.len())
        .take_while(|&i| i == from || !heard.pause(i))
        .any(|i| THREAD.contains(&heard.word(i)))
}

/// Who a message is for, and where the message starts. Without a clear end to
/// the name there is no message, so that nothing gets misread as one.
fn recipient(heard: &Heard, from: usize, tell: bool) -> (Option<String>, usize) {
    let end = heard.words.len();
    let named = |range: std::ops::Range<usize>| {
        let words = &heard.words[range];
        let start = words
            .iter()
            .position(|w| !["the", "my", "a", "an", "that", "this", "our"].contains(&w.as_str()))
            .unwrap_or(words.len());
        let name = words[start..].join(" ").replace("read me", "readme");
        (!name.is_empty()).then_some(name)
    };
    let next = heard.word(from + 1);
    if ["it", "them", "him", "her"].contains(&heard.word(from))
        || ["that", "this"].contains(&heard.word(from))
            && (from + 1 >= end || heard.pause(from + 1) || THREAD.contains(&next) || next == "one")
    {
        let more = THREAD.contains(&next) || next == "one";
        return (None, from + 1 + usize::from(more));
    }
    let mut with = None;
    for i in from..end {
        let word = heard.word(i);
        if i > from && (heard.pause(i) || word == "saying") {
            return (named(from..i), i);
        }
        if THREAD.contains(&word) {
            let name = named(from..i);
            if name.is_none() && ["about", "called", "named"].contains(&heard.word(i + 1)) {
                let stop = (i + 3..end)
                    .find(|&j| {
                        heard.pause(j)
                            || ["saying", "with"].contains(&heard.word(j))
                            || tell && heard.word(j) == "to"
                    })
                    .unwrap_or(end);
                return (named((i + 2).min(end)..stop), stop);
            }
            return (name, i + 1);
        }
        if tell && i > from && ["to", "that"].contains(&word) {
            return (named(from..i), i);
        }
        if i > from && word == "with" {
            with.get_or_insert(i);
        }
    }
    let stop = with.unwrap_or(end);
    (named(from..stop), stop)
}

fn start(heard: &Heard, from: usize) -> Option<Request> {
    let mut at = from;
    let verb = [
        "start", "create", "make", "open", "begin", "launch", "spin", "kick",
    ]
    .contains(&heard.word(at));
    let opens = heard.word(at) == "open";
    if verb {
        at += 1 + usize::from(["up", "off", "me"].contains(&heard.word(at + 1)));
    }
    let article = ["a", "an", "another"].contains(&heard.word(at));
    let another = heard.word(at) == "another";
    at += usize::from(article);
    let new = ["new", "fresh"].contains(&heard.word(at));
    at += usize::from(new);
    // "Open the new thread" and "open a thread" mean one that exists.
    if !new && !another && (!verb || !article || opens) {
        return None;
    }
    let marker = (at..(at + 4).min(heard.words.len()))
        .find(|&i| ["thread", "chat", "conversation"].contains(&heard.word(i)))?;
    let name = &heard.words[at..marker];
    if any(name, &["in", "on", "the", "for", "to", "of", "a"])
        || (at + 1..=marker).any(|i| heard.pause(i))
    {
        return None;
    }
    let rest = heard.rest(marker + 1);
    Some(if name.is_empty() {
        let direct = heard.pause(marker + 1);
        Request::Start { rest, direct }
    } else {
        // "A new Perch thread" is a new thread in Perch.
        let rest = format!("in {}: {}", name.join(" "), rest.trim());
        Request::Start {
            rest,
            direct: false,
        }
    })
}

/// Opening and reading things.
fn go(said: &[String]) -> Option<Request> {
    let word = |i: usize| said.get(i).map_or("", String::as_str);
    let last = word(said.len() - 1);
    let skip = match (word(0), word(1), word(2)) {
        ("read", ..) => {
            let again = usize::from(last == "again" && said.len() > 1);
            let rest = &said[1..said.len() - again];
            return Some(asked(rest).unwrap_or_else(|| Request::Read(topic(rest))));
        }
        ("tell", "me", "about") => return Some(Request::Read(topic(&said[3..]))),
        ("catch", "me", "up") => return Some(Request::Read(topic(&said[3..]))),
        ("open" | "show" | "view", ..) => 1,
        ("pull" | "bring", ..) if any(said, &["up"]) => 1,
        ("go" | "switch", "back" | "over", "to") | ("take", "me", "to") => 3,
        ("go" | "switch" | "jump" | "back", "to" | "into", _) => 2,
        _ => return None,
    };
    let rest = &said[skip.min(said.len())..];
    if let Some(place) = place(rest) {
        return Some(Request::Show(place));
    }
    if let Some(asking) = asked(rest) {
        return Some(asking);
    }
    // These have their own meaning without a thread to go with them.
    let named = any(rest, THREAD);
    if !named && any(rest, TUNE) && any(rest, &["next", "previous", "last"])
        || !named && word(0) == "switch" && any(rest, &[WORN, SPEAKERS].concat())
    {
        return None;
    }
    Some(Request::Open(topic(rest)))
}

fn asked(rest: &[String]) -> Option<Request> {
    const ABOUT: &[&str] = &["question", "questions", "options", "choices", "permission"];
    let at = rest.iter().position(|w| ABOUT.contains(&w.as_str()))?;
    // Not a thread that happens to be about questions.
    if rest[at..].iter().any(|w| THREAD.contains(&w.as_str())) {
        return None;
    }
    let mut rest = rest.to_vec();
    rest.remove(at);
    let name = topic(&rest).replace("threads", "");
    Some(Request::Asking(name.trim().to_owned()))
}

fn place(rest: &[String]) -> Option<Place> {
    if any(rest, THREAD) {
        return None;
    }
    let kept: Vec<_> = rest
        .iter()
        .map(String::as_str)
        .filter(|w| {
            ![
                "the", "my", "me", "all", "up", "to", "perch", "panel", "page", "window", "menu",
                "list", "screen",
            ]
            .contains(w)
        })
        .collect();
    Some(match kept.join(" ").as_str() {
        "settings" | "preferences" => Place::Settings,
        "sound" | "mixer" | "volume" | "audio" | "sound mixer" | "volume mixer"
        | "sound settings" => Place::Sound,
        "music" | "music player" | "player" => Place::Music,
        "spotify" => Place::Spotify,
        "threads" | "chats" | "conversations" | "agents" => Place::Threads,
        "scratch" | "scratch pad" | "scratchpad" => Place::Scratch,
        _ => return None,
    })
}

/// Spotify, volume, the microphone and outputs.
fn sound(said: &[String]) -> Option<Request> {
    // The music thread is about music. It isn't playing any.
    if any(said, THREAD) || any(said, &["threads"]) {
        return None;
    }
    let first = said[0].as_str();
    let has = |list: &[&str]| any(said, list);
    let asks = ASKS.contains(&first);
    let tune = has(TUNE);
    let everything = has(&["sound", "audio", "volume", "speakers", "computer", "pc"]);

    let mic = has(&["mic", "microphone", "mike"]);
    if has(&["mute", "unmute", "muted", "unmuted"]) || mic && has(&["on", "off"]) {
        if asks {
            return Some(Request::Mute(None));
        }
        let on = if has(&["unmute"]) {
            false
        } else if has(&["mute"]) {
            mic || !has(&["off"])
        } else {
            has(&["off"])
        };
        if tune {
            return Some(if on {
                Request::PauseMusic
            } else {
                Request::PlayMusic
            });
        }
        if everything {
            let level = if on { Level::To(0) } else { Level::Ask };
            return Some(Request::Volume {
                music: false,
                level,
            });
        }
        // Perch can't mute one app, and must not mute the microphone instead.
        const KNOWN: &[&str] = &[
            "mute",
            "unmute",
            "mic",
            "microphone",
            "mike",
            "my",
            "the",
            "me",
            "myself",
            "turn",
            "switch",
            "on",
            "off",
            "and",
            "again",
            "back",
        ];
        let known = said.iter().all(|w| KNOWN.contains(&w.as_str()));
        return known.then_some(Request::Mute(Some(on)));
    }
    if !asks && has(&["shuffle", "shuffling"]) {
        return Some(Request::Shuffle(!has(&["off", "stop", "disable"])));
    }
    if let Some(level) = volume(said, tune, everything) {
        return Some(Request::Volume { music: tune, level });
    }
    if asks || first == "name" {
        if has(&["output"]) || has(WORN) || has(SPEAKERS) {
            return Some(Request::Output(String::new()));
        }
        let about = ["what", "whats", "which", "who", "whos", "name"].contains(&first);
        let agents = has(&[
            "needs", "waiting", "finished", "failed", "running", "working",
        ]);
        let song = has(&["playing", "sings", "singing"]) || tune && about && !agents;
        return song.then_some(Request::Song);
    }
    let device = has(WORN) || has(SPEAKERS);
    let moves = ["switch", "change", "move", "set", "use", "play", "put"].contains(&first);
    if moves && (device || has(&["output"]) || has(&["sound", "audio"]) && has(&["to"])) {
        let name: Vec<_> = said[1..]
            .iter()
            .filter(|w| {
                ![
                    "output",
                    "sound",
                    "audio",
                    "through",
                    "over",
                    "device",
                    "music",
                    "back",
                    "everything",
                ]
                .contains(&w.as_str())
            })
            .cloned()
            .collect();
        return Some(Request::Output(topic(&name)));
    }
    if !tune {
        return None;
    }
    if ["skip", "next"].contains(&first)
        || has(&["next"]) && ["go", "play", "switch", "put"].contains(&first)
        || first == "change"
    {
        return Some(Request::NextSong);
    }
    if ["previous", "back", "last"].contains(&first)
        || has(&["previous", "last", "back"]) && ["go", "play", "switch"].contains(&first)
    {
        return Some(Request::PreviousSong);
    }
    if ["pause", "stop", "kill"].contains(&first) || first == "turn" && has(&["off"]) {
        return Some(Request::PauseMusic);
    }
    let plays = ["play", "resume", "start", "unpause", "continue"].contains(&first);
    let known = said[1..]
        .iter()
        .all(|w| TUNE.contains(&w.as_str()) || FILLER.contains(&w.as_str()) || w == "some");
    // A song or artist by name is more than Perch can ask Spotify for.
    if plays && known || ["turn", "put"].contains(&first) && has(&["on"]) {
        return Some(Request::PlayMusic);
    }
    None
}

fn volume(said: &[String], tune: bool, everything: bool) -> Option<Level> {
    let first = said[0].as_str();
    let has = |list: &[&str]| any(said, list);
    let target = tune || everything || has(&["it", "that", "this", "everything"]);
    if has(&["too"]) && has(&["loud", "quiet"]) {
        return Some(Level::By(if has(&["loud"]) { -10 } else { 10 }));
    }
    let louder = has(&[
        "up", "louder", "raise", "increase", "higher", "boost", "crank",
    ]);
    let quieter = has(&["down", "quieter", "softer", "lower", "decrease", "reduce"]);
    let about = has(&["volume", "louder", "quieter", "softer"])
        || has(&["how"]) && has(&["loud"])
        || ["turn", "crank", "bring", "put"].contains(&first) && target && (louder || quieter)
        || ["lower", "raise", "increase", "decrease", "reduce", "boost"].contains(&first) && target
        || first == "set" && (tune || everything);
    if !about {
        return None;
    }
    if ASKS.contains(&first) {
        return Some(Level::Ask);
    }
    let number = amount(said);
    let to = |n: u32| u8::try_from(n).ok().filter(|n| *n <= 100);
    let sign: i8 = match (louder, quieter) {
        (true, false) => 1,
        (false, true) => -1,
        _ => {
            let end = has(&["off"]).then_some(0).or(number);
            // Anything over a hundred was misheard.
            return Some(end.and_then(to).map_or(Level::Ask, Level::To));
        }
    };
    if has(&["all"]) && has(&["way"]) {
        return Some(Level::To(if louder { 100 } else { 0 }));
    }
    Some(match number {
        Some(n) if has(&["to"]) || n == 100 => to(n).map_or(Level::Ask, Level::To),
        Some(n) => to(n).map_or(Level::Ask, |n| Level::By(sign * n as i8)),
        None if has(&["bit", "little", "slightly", "touch"]) => Level::By(sign * 5),
        None if has(&["lot", "much", "way"]) => Level::By(sign * 20),
        None => Level::By(sign * 10),
    })
}

/// The last number said, since the ones before it are often a misheard "to".
fn amount(said: &[String]) -> Option<u32> {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = [
        "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    let mut last: Option<u32> = None;
    let mut tens = false;
    for (i, word) in said.iter().enumerate() {
        let at = |list: &[&str]| list.iter().position(|w| w == word).map(|n| n as u32);
        let after_tens = std::mem::take(&mut tens);
        if let Ok(n) = word.parse() {
            last = Some(n)
        } else if let Some(n) = at(&TENS) {
            last = Some((n + 2) * 10);
            tens = true
        } else if let Some(n) = at(&SMALL) {
            if after_tens && (1..10).contains(&n) {
                last = last.map(|tens| tens + n)
            } else if n != 1 || i > 0 && ["to", "by", "volume"].contains(&said[i - 1].as_str()) {
                // Otherwise it's "this one".
                last = Some(n)
            }
        } else {
            match word.as_str() {
                "half" | "halfway" => last = Some(50),
                "hundred" | "max" | "maximum" | "full" => last = Some(100),
                _ => {}
            }
        }
    }
    last
}

/// A place in a list, counted from one. `usize::MAX` is the last. Any other
/// word means something else was asked for.
fn ordinal(said: &[String]) -> Option<usize> {
    const NTH: [&str; 10] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth",
    ];
    const COUNT: [&str; 10] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let mut found = None;
    let mut counted = None;
    for (i, word) in said.iter().enumerate() {
        let at = |list: &[&str]| list.iter().position(|w| w == word).map(|n| n + 1);
        let labelled =
            i > 0 && ["option", "number", "choice", "answer"].contains(&said[i - 1].as_str());
        let sound_alike = match word.as_str() {
            "to" | "too" if labelled => Some(2),
            "for" if labelled => Some(4),
            "won" if labelled => Some(1),
            w if labelled && w.len() == 1 => w
                .bytes()
                .next()
                .filter(u8::is_ascii_lowercase)
                .map(|c| usize::from(c - b'a') + 1),
            _ => None,
        };
        if let Some(n) = at(&NTH) {
            found = Some(n)
        } else if word == "last" {
            found = Some(usize::MAX)
        } else if let Some(n) = at(&COUNT).or(sound_alike).or_else(|| word.parse().ok()) {
            // "The second one" is still the second.
            counted = counted.or(Some(n))
        } else if ![
            "option", "number", "choice", "answer", "the", "please", "a", "an",
        ]
        .contains(&word.as_str())
        {
            return None;
        }
    }
    found.or(counted)
}

fn pick(said: &[String]) -> Option<Request> {
    let word = |i: usize| said.get(i).map_or("", String::as_str);
    if ordinal(said).is_some() {
        return Some(Request::Pick(said.join(" ")));
    }
    let skip = match (word(0), word(1), word(2)) {
        ("the" | "my", "answer", "is") | ("ill", "go", "with") => 3,
        ("answer" | "go", "with", _) | ("ill", "take" | "pick" | "choose", _) => 2,
        ("i", "choose" | "pick", _) => 2,
        ("choose" | "pick" | "select" | "use" | "answer" | "take", ..) => 1,
        _ => return None,
    };
    let rest = &said[skip..];
    if word(0) == "answer" && any(rest, THREAD) {
        return Some(Request::Asking(topic(rest)));
    }
    if rest.is_empty() || any(rest, &["question", "questions"]) {
        // "Answer the question with yes."
        let with = rest.iter().position(|w| w == "with").map(|i| i + 1);
        if let Some(answer) = with.map(|i| &rest[i..]).filter(|a| !a.is_empty()) {
            return Some(Request::Pick(answer.join(" ")));
        }
        return Some(asked(rest).unwrap_or(Request::Asking(String::new())));
    }
    Some(Request::Pick(rest.join(" ")))
}

fn question(said: &[String]) -> Option<Request> {
    let first = said[0].as_str();
    if !ASKS.contains(&first) {
        return None;
    }
    let has = |list: &[&str]| any(said, list);
    let without = |list: &[&str]| {
        let rest: Vec<_> = said[1..]
            .iter()
            .filter(|w| !list.contains(&w.as_str()))
            .cloned()
            .collect();
        topic(&rest)
    };
    let anyone =
        ["who", "whos", "which"].contains(&first) || has(&["any", "anything", "anyone", "anybody"]);
    if has(&[
        "asking",
        "ask",
        "question",
        "questions",
        "options",
        "permission",
        "permissions",
    ]) || has(&["does"]) && has(&["want", "need"])
    {
        if anyone {
            return Some(Request::Waiting);
        }
        return Some(Request::Asking(without(&[
            "is",
            "are",
            "does",
            "do",
            "did",
            "asking",
            "ask",
            "question",
            "questions",
            "options",
            "permission",
            "permissions",
            "want",
            "need",
            "has",
            "have",
            "what",
            "threads",
        ])));
    }
    if has(&["need", "needs", "waiting", "attention", "blocked", "stuck"]) {
        return Some(Request::Waiting);
    }
    let not = has(&["not", "isnt", "arent", "didnt", "doesnt"]);
    if has(&[
        "failed", "fail", "failing", "broke", "broken", "wrong", "error", "errors", "crashed",
    ]) || not && has(&["working", "work", "finish"])
    {
        return Some(Request::Failed);
    }
    if not {
        return None;
    }
    if has(&["running", "working", "busy", "happening"]) || has(&["going"]) && has(&["on"]) {
        return Some(Request::Running);
    }
    if has(&[
        "finished",
        "finish",
        "done",
        "completed",
        "complete",
        "ready",
    ]) {
        return Some(Request::Finished);
    }
    if has(&["update", "updates"]) && anyone {
        return Some(Request::Finished);
    }
    if has(&["you"]) && has(&["say", "said"]) {
        return Some(Request::Repeat);
    }
    if has(&[
        "say", "said", "latest", "happened", "doing", "going", "status",
    ]) {
        return Some(Request::Read(without(&[
            "did", "does", "say", "said", "is", "happened", "doing", "going", "status",
        ])));
    }
    None
}

/// Prose for a voice. Code and tables are described.
pub fn prose(body: &Document) -> String {
    let mut out = String::new();
    speak(body, &mut out);
    out.trim().to_owned()
}

/// Adds a sentence, with a stop so the voice pauses after it.
pub fn sentence(out: &mut String, text: &str) {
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

    #[test]
    fn everyday_phrases_are_understood() {
        use Request::*;
        let open = |s: &str| Open(s.into());
        let read = |s: &str| Read(s.into());
        for (said, want) in [
            ("What needs me?", Waiting),
            ("Hey Perch, what's waiting for me?", Waiting),
            ("Hey, Purge. What needs me?", Waiting),
            ("Hi Birch, any questions?", Waiting),
            ("Show me what needs my attention.", Waiting),
            ("What's running?", Running),
            ("Is anything running?", Running),
            ("What finished?", Finished),
            ("Did anything finish?", Finished),
            ("What failed?", Failed),
            ("What isn't working?", Failed),
            ("Did anything go wrong?", Failed),
            ("Open the README thread.", open("readme")),
            ("Open the read me thread.", open("readme")),
            ("Can you open up the mixer thread, please?", open("mixer")),
            ("Pull up the mixer thread.", open("mixer")),
            ("I want you to go to the log in thread.", open("log in")),
            ("Open the reply thread.", open("reply")),
            ("Open the new thread.", open("new")),
            ("Open it.", open("")),
            ("Read me the last response.", read("")),
            ("Read it again.", read("")),
            ("Read the search filter thread", read("search filter")),
            ("Tell me about the mixer thread.", read("mixer")),
            ("What did it say?", read("")),
            ("What did the mixer thread say?", read("mixer")),
            ("What's the mixer thread doing?", read("mixer")),
            ("Open the reply button thread.", open("reply button")),
            (
                "Read the latest reply from the mixer thread.",
                read("mixer"),
            ),
            ("Does anything need me?", Waiting),
            ("Read me what needs me.", Waiting),
            ("What was the last thing you said?", Repeat),
            ("Keep going.", More),
            ("Say that again.", Repeat),
            ("What did you say?", Repeat),
            ("Don't send it.", Cancel),
            ("Wait, don't send it.", Cancel),
            ("Never mind.", Cancel),
            ("Scratch that.", Cancel),
            ("Not yet.", Stop),
            ("Stop.", Stop),
            ("Close the panel.", Close),
            ("Approve it.", Permission),
            ("Yes, allow that.", Permission),
            ("What can I say?", Help),
            ("Open settings.", Show(Place::Settings)),
            ("Open the settings thread.", open("settings")),
            ("Show my threads.", Show(Place::Threads)),
            ("Go back.", Show(Place::Threads)),
            ("Show the sound mixer.", Show(Place::Sound)),
            ("Open Spotify.", Show(Place::Spotify)),
            ("The weather is nice.", Unknown),
            ("Go for a walk.", Unknown),
            ("Don't open the mixer thread.", Unknown),
            ("", Unknown),
        ] {
            assert_eq!(parse(said), want, "{said}");
        }
    }

    #[test]
    fn asking_what_i_can_do_survives_a_misheard_first_word() {
        for said in [
            "What can I do?",
            "What else can I do?",
            "Hey Perch, what can I do here?",
            "Yes, can I do?",
            "Can I do?",
            "Yeah, can I say, please?",
            "What commands can I use?",
            "List voice commands.",
        ] {
            assert_eq!(parse(said), Request::Help, "{said}");
        }
        for said in [
            "I do.",
            "Yes.",
            "What can I do about this error?",
            "Can I do that?",
        ] {
            assert_ne!(parse(said), Request::Help, "{said}");
        }
        assert_eq!(
            parse("Reply: what can I do?"),
            Request::Reply {
                to: None,
                text: "what can I do?".into()
            }
        );
    }

    #[test]
    fn only_the_word_send_sends() {
        for said in [
            "Send it.",
            "Yes, send it.",
            "Okay, send it now.",
            "Send the reply.",
        ] {
            assert_eq!(parse(said), Request::Send, "{said}");
        }
        for said in [
            "Yes.",
            "Yeah.",
            "Yes, please.",
            "Sure, go ahead.",
            "Go for it.",
            "Okay.",
            "Do it.",
            "Sounds good.",
        ] {
            assert_eq!(parse(said), Request::Yes, "{said}");
        }
        for said in [
            "No, send it.",
            "Don't just send it.",
            "Did you send it?",
            "Send it to the mixer thread.",
            "Don't send it yet.",
            "Send help.",
            "When should I send it?",
        ] {
            assert_ne!(parse(said), Request::Send, "{said}");
        }
    }

    #[test]
    fn a_reply_keeps_the_words_as_spoken() {
        for (said, want) in [
            ("Reply: use the second option.", "use the second option."),
            ("Reply: That works.", "That works."),
            (
                "Okay, reply with Yes, send it to Sam's branch now.",
                "Yes, send it to Sam's branch now.",
            ),
            ("Tell it to stop the music test.", "stop the music test."),
            ("Tell it that we're done.", "we're done."),
            ("Reply and say don't open the port.", "don't open the port."),
            ("Reply to it: yes.", "yes."),
            ("Reply to that thread, looks good.", "looks good."),
            ("Reply, to be clear, use tabs.", "to be clear, use tabs."),
            ("Respond, looks good, please.", "looks good, please."),
            ("Send a reply saying thanks.", "thanks."),
            ("Reply.", ""),
        ] {
            let want = Request::Reply {
                to: None,
                text: want.into(),
            };
            assert_eq!(parse(said), want, "{said}");
        }
    }

    #[test]
    fn a_reply_can_name_its_thread() {
        for (said, to, text) in [
            (
                "Reply to the mixer thread, use option two.",
                "mixer",
                "use option two.",
            ),
            (
                "Reply to the search filter thread and say try again.",
                "search filter",
                "try again.",
            ),
            (
                "Reply to the thread about billing, wait for me.",
                "billing",
                "wait for me.",
            ),
            ("Reply to the reply thread with yes.", "reply", "yes."),
            ("Reply to README: ship it.", "readme", "ship it."),
            ("Tell the mixer thread to stop.", "mixer", "stop."),
            (
                "Tell mixer to use the new thread.",
                "mixer",
                "use the new thread.",
            ),
            (
                "Ask the mixer thread why the test failed.",
                "mixer",
                "why the test failed.",
            ),
            // Nothing marks where the name ends, so there is no message.
            (
                "Reply to everyone about the outage",
                "everyone about the outage",
                "",
            ),
        ] {
            let want = Request::Reply {
                to: Some(to.into()),
                text: text.into(),
            };
            assert_eq!(parse(said), want, "{said}");
        }
    }

    #[test]
    fn new_threads_are_told_from_open_ones() {
        for (said, rest, direct) in [
            ("New thread: fix the tests.", "fix the tests.", true),
            (
                "Start a new thread in Perch. Fix it.",
                "in Perch. Fix it.",
                false,
            ),
            ("Create a thread to fix it", "to fix it", false),
            ("Open a new chat.", "", false),
            (
                "Start a new Perch thread to fix it",
                "in perch: to fix it",
                false,
            ),
        ] {
            let want = Request::Start {
                rest: rest.into(),
                direct,
            };
            assert_eq!(parse(said), want, "{said}");
        }
        for said in [
            "Open the new thread.",
            "Open a thread about search.",
            "Start the mixer thread.",
            "Make a new file for the thread.",
        ] {
            assert!(!matches!(parse(said), Request::Start { .. }), "{said}");
        }
    }

    #[test]
    fn questions_are_heard_and_answered() {
        let asking = |s: &str| Request::Asking(s.into());
        let pick = |s: &str| Request::Pick(s.into());
        for (said, want) in [
            ("What's it asking?", asking("")),
            ("What is the mixer thread asking?", asking("mixer")),
            ("What does it want?", asking("")),
            ("Read the question.", asking("")),
            ("What are my options?", asking("")),
            (
                "Read the question bank thread.",
                Request::Read("question bank".into()),
            ),
            ("Option two.", pick("option two")),
            ("The second one.", pick("the second one")),
            ("Choose SQLite.", pick("sqlite")),
            ("Let's go with Postgres.", pick("postgres")),
            ("Use the first one.", pick("the first one")),
            ("Answer with yes.", pick("yes")),
            ("Answer the question with yes.", pick("yes")),
            ("Answer the mixer thread.", asking("mixer")),
        ] {
            assert_eq!(parse(said), want, "{said}");
        }
        let nth = |s: &str| ordinal(&words(s));
        assert_eq!(nth("option to"), Some(2));
        assert_eq!(nth("option b"), Some(2));
        assert_eq!(nth("the first one"), Some(1));
        assert_eq!(nth("number 3"), Some(3));
        assert_eq!(nth("one database"), None);
    }

    #[test]
    fn music_and_sound_have_their_own_words() {
        use Request::*;
        let volume = |level| Volume {
            music: false,
            level,
        };
        let song = |level| Volume { music: true, level };
        for (said, want) in [
            ("Skip.", NextSong),
            ("Skip this song.", NextSong),
            ("Go to the next song.", NextSong),
            ("Play the last song.", PreviousSong),
            ("Go back a song.", PreviousSong),
            ("Pause.", PauseMusic),
            ("Pause the music.", PauseMusic),
            ("Turn the music off.", PauseMusic),
            ("Play some music.", PlayMusic),
            ("Play the new Taylor Swift song.", Unknown),
            ("What song is this?", Song),
            ("What's playing?", Song),
            ("Who sings this?", Song),
            ("Turn on shuffle.", Shuffle(true)),
            ("Shuffle off.", Shuffle(false)),
            ("Set the volume to 30%.", volume(Level::To(30))),
            ("Volume twenty five.", volume(Level::To(25))),
            ("Volume two forty.", volume(Level::To(40))),
            ("Volume to max.", volume(Level::To(100))),
            ("Set the volume to 500.", volume(Level::Ask)),
            ("Turn it up.", volume(Level::By(10))),
            ("Turn it down a bit.", volume(Level::By(-5))),
            ("Turn the volume down by twenty.", volume(Level::By(-20))),
            ("Turn it down to twenty.", volume(Level::To(20))),
            ("Turn the music down.", song(Level::By(-10))),
            ("What's the volume?", volume(Level::Ask)),
            ("Mute my mic.", Mute(Some(true))),
            ("Mute.", Mute(Some(true))),
            ("Unmute me.", Mute(Some(false))),
            ("Turn off the microphone.", Mute(Some(true))),
            ("Mute and turn off my mic.", Mute(Some(true))),
            ("Am I muted?", Mute(None)),
            ("Mute Discord.", Unknown),
            ("Mute the sound.", volume(Level::To(0))),
            ("Switch to my headphones.", Output("headphones".into())),
            (
                "Change the output to Studio Display.",
                Output("studio display".into()),
            ),
            ("Play through the speakers.", Output("speakers".into())),
            ("Open the music thread.", Open("music".into())),
            (
                "Switch to the headphones thread.",
                Open("headphones".into()),
            ),
            ("Pause the music thread.", Unknown),
        ] {
            assert_eq!(parse(said), want, "{said}");
        }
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
