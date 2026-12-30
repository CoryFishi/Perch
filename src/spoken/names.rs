//! Fits what was heard to threads, projects and choices. Speech gets names
//! slightly wrong, so near misses count for less instead of not at all.
use super::{Heard, NAMES, ordinal, words};
use crate::t3::{Sidebar, Thread};

fn alike(want: &str, have: &str) -> bool {
    want == have
        || want.len() > 3 && have.starts_with(want)
        || have.len() > 3 && want.starts_with(have)
}

/// One letter added, dropped or changed in a longer word.
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<_>, Vec<_>) = (a.chars().collect(), b.chars().collect());
    if a.len().min(b.len()) < 5 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[start..], &b[start..]);
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Equal => x.is_empty() || x[1..] == y[1..],
        std::cmp::Ordering::Less => *x == y[1..],
        std::cmp::Ordering::Greater => x[1..] == *y,
    }
}

/// "log in" is also "login".
fn joined(words: &[String]) -> impl Iterator<Item = String> + '_ {
    words.windows(2).map(|pair| pair.concat())
}

fn points(want: &str, title: &[String], project: &[String]) -> usize {
    if title.iter().any(|w| w == want) || joined(title).any(|w| w == want) {
        5
    } else if title.iter().any(|w| alike(want, w)) {
        4
    } else if title.iter().any(|w| near(want, w)) {
        3
    } else if project.iter().any(|w| alike(want, w)) || joined(project).any(|w| w == want) {
        2
    } else {
        0
    }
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
            let (mut score, mut misses, mut i) = (0, 0, 0);
            while i < wanted.len() {
                let both = wanted.get(i + 1).map(|next| wanted[i].clone() + next);
                if both.is_some_and(|both| title.contains(&both)) {
                    score += 10;
                    i += 2;
                    continue;
                }
                // A project name helps, but its title decides.
                match points(&wanted[i], &title, &project) {
                    0 => misses += 1,
                    n => score += n,
                }
                i += 1;
            }
            // Allow a miss in longer requests.
            let allowed = if wanted.len() > 2 {
                wanted.len() / 3
            } else {
                0
            };
            (misses <= allowed && (wanted.is_empty() || score > 0)).then_some((
                score,
                !thread.settled,
                thread.updated,
                thread,
            ))
        })
        .max_by_key(|(score, open, updated, _)| (*score, *open, *updated))
        .map(|(.., thread)| thread)
}

/// Perch's own name, however it was heard.
fn own(word: &str) -> &str {
    if NAMES.contains(&word) { "perch" } else { word }
}

type Fits = fn(&[String], &str) -> bool;

/// Where a new thread goes, or none for Scratch, and what it should do.
pub fn destination(
    list: &Sidebar,
    rest: &str,
    direct: bool,
) -> Result<(Option<String>, String), String> {
    let heard = Heard::new(rest);
    let first = heard.word(0);
    let place = ["in", "inside", "under", "within"].contains(&first);
    if !place && !["on", "for"].contains(&first) {
        return Ok((None, prompt(&heard, 0, direct)));
    }
    let start = 1 + usize::from(["the", "my"].contains(&heard.word(1)));
    if heard.word(start) == "scratch" {
        return Ok((None, prompt(&heard, start + 1, false)));
    }
    if heard.word(start) == "no" && heard.word(start + 1) == "project" {
        return Ok((None, prompt(&heard, start + 2, false)));
    }
    let spoken = &heard.words[start..];
    let exact = |said: &[String], title: &str| said.concat() == title;
    let renamed =
        |said: &[String], title: &str| said.iter().map(|w| own(w)).collect::<String>() == title;
    let close = |said: &[String], title: &str| near(&said.concat(), title);
    let ways: [Fits; 3] = [exact, renamed, close];
    for fits in ways {
        // The longest name wins, so "Perch Site" isn't taken for "Perch".
        for count in (1..=spoken.len().min(8)).rev() {
            let found: Vec<_> = list
                .projects
                .iter()
                .filter(|p| fits(&spoken[..count], &words(&p.title).concat()))
                .collect();
            let Some(project) = found.first() else {
                continue;
            };
            if found.len() > 1 {
                return Err(format!(
                    "More than one project is called {}. Choose it in Scratch.",
                    project.title
                ));
            }
            let mut end = start + count;
            if ["project", "repo", "repository"].contains(&heard.word(end)) {
                end += 1
            }
            let id = (!project.scratch).then(|| project.id.clone());
            return Ok((id, prompt(&heard, end, false)));
        }
    }
    if place && !direct {
        let name: Vec<_> = (start..heard.words.len())
            .take_while(|&i| i == start || !heard.pause(i) && heard.word(i) != "to")
            .take(4)
            .map(|i| heard.word(i))
            .collect();
        return Err(format!(
            "I couldn't find a project called {}.",
            name.join(" ")
        ));
    }
    let skip = usize::from(!direct);
    Ok((None, heard.rest(skip)))
}

/// What a new thread was asked to do, without the words that introduce it.
fn prompt(heard: &Heard, from: usize, direct: bool) -> String {
    const LEADS: [&[&str]; 10] = [
        &["and", "ask", "it", "to"],
        &["and", "tell", "it", "to"],
        &["and", "have", "it"],
        &["and", "say"],
        &["with", "the", "prompt"],
        &["with", "the", "message"],
        &["that", "says"],
        &["saying"],
        &["and"],
        &["to"],
    ];
    let paused = direct || from > 0 && heard.pause(from);
    let lead = LEADS
        .iter()
        // "New thread: to-do list" means those words.
        .filter(|lead| !paused || lead.len() > 1)
        .find(|lead| (0..lead.len()).all(|i| heard.word(from + i) == lead[i]));
    heard.rest(from + lead.map_or(0, |lead| lead.len()))
}

/// The choices that fit best. More than one means it wasn't clear.
pub fn choose(labels: &[&str], query: &str) -> Vec<usize> {
    let clean = |text: &str| {
        let mut words = words(text);
        words.retain(|w| !["the", "a", "an", "option", "one", "please"].contains(&w.as_str()));
        words
    };
    let all: Vec<_> = labels.iter().map(|l| clean(l)).collect();
    let wanted = clean(query);
    let pick = |fits: &dyn Fn(&[String]) -> bool| -> Vec<usize> {
        (0..all.len()).filter(|&i| fits(&all[i])).collect()
    };
    if !wanted.is_empty() {
        let same = pick(&|label| label == wanted);
        if !same.is_empty() {
            return same;
        }
    }
    if let Some(n) = ordinal(&words(query)) {
        let n = if n == usize::MAX { labels.len() } else { n };
        return (n >= 1 && n <= labels.len())
            .then(|| n - 1)
            .into_iter()
            .collect();
    }
    if wanted.is_empty() {
        return Vec::new();
    }
    let within = |part: &[String], whole: &[String]| {
        !part.is_empty()
            && part
                .iter()
                .all(|w| whole.iter().any(|have| alike(w, have) || near(w, have)))
    };
    let some = pick(&|label| within(&wanted, label));
    if some.is_empty() {
        return pick(&|label| within(label, &wanted));
    }
    some
}

/// Windows calls most of them speakers or headphones, whatever the box said.
pub fn output(names: &[&str], query: &str) -> Vec<usize> {
    let found = choose(names, query);
    if !found.is_empty() {
        return found;
    }
    let asked = words(query);
    for kind in [super::WORN, super::SPEAKERS] {
        if asked.iter().any(|w| kind.contains(&w.as_str())) {
            return (0..names.len())
                .filter(|&i| words(names[i]).iter().any(|w| kind.contains(&w.as_str())))
                .collect();
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::t3::Project;
    use std::sync::Arc;

    fn list(titles: &[(&str, &str, i64, bool)]) -> Sidebar {
        let threads = titles.iter().map(|&(id, title, updated, settled)| {
            let thread = Thread {
                id: id.into(),
                title: title.into(),
                updated,
                settled,
                ..Default::default()
            };
            (id.to_owned(), Arc::new(thread))
        });
        Sidebar {
            threads: threads.collect(),
            ..Default::default()
        }
    }

    #[test]
    fn threads_are_found_by_title_then_recency() {
        let list = list(&[
            ("a", "Fix the search filter", 10, false),
            ("b", "Refresh the README", 20, false),
            ("c", "Search index cleanup", 30, true),
            ("d", "Tune the mixer", 5, false),
            ("e", "Login with OAuth", 1, false),
        ]);
        let found = |q: &str| find(&list, q).map(|t| t.id.as_str());
        assert_eq!(found("search filter"), Some("a"));
        assert_eq!(found("readme"), Some("b"));
        assert_eq!(found("mixers"), Some("d"));
        // Both match, so the one still open wins.
        assert_eq!(found("search"), Some("a"));
        assert_eq!(found("billing"), None);
        // One word in two isn't enough.
        assert_eq!(found("billing search"), None);
        assert_eq!(found("fix that search filter"), Some("a"));
        for heard in ["log in", "o auth", "read me", "clean up", "filler", "mixes"] {
            assert!(found(heard).is_some(), "{heard}");
        }
    }

    #[test]
    fn new_threads_go_where_they_were_sent() {
        let project = |id: &str, title: &str| Project {
            id: id.into(),
            title: title.into(),
            ..Default::default()
        };
        let list = Sidebar {
            projects: vec![
                project("p", "Perch"),
                project("s", "Perch Site"),
                project("t", "T3 Code"),
                project("x", "Atlas"),
                project("y", "Atlas"),
            ],
            ..Default::default()
        };
        let go = |rest: &str, direct| destination(&list, rest, direct);
        let to = |id: &str, text: &str| Ok((Some(id.to_owned()), text.to_owned()));
        let scratch = |text: &str| Ok((None, text.to_owned()));
        assert_eq!(
            go("in Perch: fix the tests.", false),
            to("p", "fix the tests.")
        );
        assert_eq!(go("in Perch to fix it", false), to("p", "fix it"));
        assert_eq!(go("in the birch project, fix it", false), to("p", "fix it"));
        assert_eq!(
            go("for perch site and tell it to rest", false),
            to("s", "rest")
        );
        assert_eq!(go("in T3 code. To-do list", false), to("t", "To-do list"));
        assert_eq!(go("in Perch", false), to("p", ""));
        assert_eq!(go("in scratch, say hello", false), scratch("say hello"));
        assert_eq!(
            go("to compare two tools", false),
            scratch("compare two tools")
        );
        assert_eq!(
            go("To-do list, in order", true),
            scratch("To-do list, in order")
        );
        assert_eq!(go("for planning a trip", false), scratch("planning a trip"));
        assert!(
            go("in Billing to fix it", false)
                .unwrap_err()
                .contains("billing")
        );
        assert!(
            go("in Atlas: fix it", false)
                .unwrap_err()
                .contains("More than one")
        );
    }

    #[test]
    fn choices_are_picked_by_name_or_number_only_when_clear() {
        let labels = [
            "Postgres (Recommended)",
            "SQLite",
            "Two files",
            "Two folders",
        ];
        let go = |q: &str| choose(&labels, q);
        assert_eq!(go("sqlite"), [1]);
        assert_eq!(go("the recommended one"), [0]);
        assert_eq!(go("option two"), [1]);
        assert_eq!(go("the last one"), [3]);
        assert_eq!(go("two folders"), [3]);
        assert_eq!(choose(&["New file", "New folder"], "new"), [0, 1]);
        assert!(go("option nine").is_empty());
        assert!(go("redis").is_empty());
        assert!(go("").is_empty());
        // The opposite answer is never close enough to choose alone.
        let tricky = ["Use Redis", "Don't use Redis"];
        assert_eq!(choose(&tricky, "redis"), [0, 1]);
        assert_eq!(choose(&tricky, "don't use redis"), [1]);
        assert_eq!(choose(&["Yes", "Yes, always"], "yes"), [0]);
    }

    #[test]
    fn outputs_are_known_by_what_they_are() {
        let names = [
            "Speakers (Realtek Audio)",
            "Headset (WH-1000)",
            "Studio Display",
        ];
        assert_eq!(output(&names, "headphones"), [1]);
        assert_eq!(output(&names, "speaker"), [0]);
        assert_eq!(output(&names, "studio display"), [2]);
        assert!(output(&names, "kitchen").is_empty());
    }
}
