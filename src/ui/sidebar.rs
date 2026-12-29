use super::*;
use iced::widget::column;
use std::collections::{HashMap, HashSet};

/// Settled is paged before gathering its groups. In project mode Active
/// is sorted by send time, then bucketed by project in first-seen order.
fn paginate(rows: &mut Vec<&t3::Thread>, section: Section, by_project: bool, limit: usize) {
    let folders = by_project && section == Section::Active;
    if !folders {
        rows.truncate(limit)
    }
    if section != Section::Settled && !folders {
        return;
    }
    let mut places = HashMap::new();
    let mut grouped = Vec::with_capacity(rows.len());
    for (index, &t) in rows.iter().enumerate() {
        let key = if folders { &t.project } else { &t.group };
        let place = if key.is_empty() {
            index
        } else {
            *places.entry(key.as_str()).or_insert(index)
        };
        grouped.push((place, t))
    }
    grouped.sort_by_key(|row| row.0);
    *rows = grouped.into_iter().map(|(_, t)| t).collect();
}

fn age(time: i64) -> String {
    if time == 0 {
        return String::new();
    }
    let minutes = (chrono::Utc::now().timestamp_millis() - time).abs() / 60_000;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}
fn section(s: Section) -> (&'static str, &'static str) {
    match s {
        Section::Pinned => ("Pinned", "pin"),
        Section::Active => ("Active", "layers"),
        Section::Snoozed => ("Snoozed", "clock"),
        Section::Settled => ("Settled", "done"),
        Section::Working => ("Working", "pulse"),
    }
}
pub(super) fn visual(t: &t3::Thread) -> (&'static str, Color, &'static str) {
    if t.detached {
        return ("open", MUTED, "Moved");
    }
    match t.state() {
        "question" => ("question", LILAC, "Reply"),
        "approval" => ("shield", AMBER, "Review"),
        "failed" => ("alert", RED, "Error"),
        "running" => ("pulse", GREEN, "Running"),
        _ if t.snooze > chrono::Utc::now().timestamp_millis() => ("clock", MUTED, "Snoozed"),
        "completed" => ("done", MUTED, "Done"),
        _ if t.plan => ("file", LILAC, "Plan"),
        _ => ("circle", MUTED, "Idle"),
    }
}
impl App {
    fn list_item(&self, t: &t3::Thread, nested: bool) -> El<'static> {
        let selected = self.panel == Panel::Thread && self.current == t.id;
        let (_, fg, state) = visual(t);
        let project = self.list.project(&t.project);
        let right: El<'_> = if t.detached {
            badge("Moved", PLATE, MUTED)
        } else if self.list.snoozed(t, chrono::Utc::now().timestamp_millis()) {
            label(age(t.snooze), 11, MUTED).into()
        } else if !t.request.is_empty() {
            badge(state, if fg == AMBER { WARN } else { TINT }, fg)
        } else if t.state() == "failed" {
            badge("Error", ERROR, RED)
        } else if self.list.child_waiting(&t.id) {
            badge("Review", WARN, AMBER)
        } else if t.busy() || t.holding {
            label("Running", 11, GREEN).into()
        } else {
            label(age(t.updated.max(t.created)), 11, MUTED).into()
        };
        let title = if t.title.trim().is_empty() {
            "Untitled thread"
        } else {
            &t.title
        };
        let mut items = Row::new().spacing(7).align_y(Center);
        if nested {
            items = items.push(Space::new().width(10))
        }
        let compact = t.settled && t.request.is_empty() && !self.list.child_waiting(&t.id);
        if compact {
            items = items
                .push(self.project_icon(project, 16))
                .push(
                    container(line(
                        short(title, if self.split() { 28 } else { 62 }),
                        12,
                        if selected { LILAC } else { SOFT },
                    ))
                    .clip(true)
                    .width(Fill),
                )
                .push(right);
        } else {
            let name = self.list.project_label(&t.project);
            let upper = row![
                self.project_icon(project, 17),
                container(line(
                    short(name, if self.split() { 21 } else { 48 }),
                    12,
                    SOFT
                ))
                .width(Fill)
                .clip(true),
                right
            ]
            .spacing(6)
            .align_y(Center);
            let mut lower = row![
                self.environment_icon(13, MUTED),
                line(
                    short(
                        self.catalog.environment.name(),
                        if self.split() { 22 } else { 42 }
                    ),
                    11,
                    MUTED
                )
            ]
            .align_y(Center)
            .spacing(5);
            if t.child {
                lower = lower.push(label("·  Child", 11, MUTED));
            }
            if !t.worktree.is_empty() && !t.branch.is_empty() {
                lower = lower
                    .push(space())
                    .push(icon("branch", 12, MUTED))
                    .push(line(
                        short(&t.branch, if self.split() { 13 } else { 27 }),
                        11,
                        MUTED,
                    ))
            }
            let title = short(title, if self.split() { 34 } else { 62 });
            let body = column![
                upper,
                line(title, 14, if selected { LILAC } else { INK }).font(HEAVY),
                lower
            ]
            .width(Fill)
            .spacing(2);
            items = items.push(container(body).clip(true).width(Fill));
        }
        btn(
            items,
            Some(Msg::Open(t.id.clone())),
            if selected { TINT } else { TRANSPARENT },
        )
        .padding([if compact { 5 } else { 7 }, 10])
        .width(Fill)
        .into()
    }
    fn sidebar_rows(&self) -> El<'_> {
        let needle = self.search.trim().to_lowercase();
        let searching = !needle.is_empty() || self.attention;
        let visible = |t: &t3::Thread| self.matches_thread(t, &needle);
        let mut result = Column::new().width(Fill).spacing(2);
        let mut seen = HashSet::new();
        let mut any = false;
        for part in self.list.order.chunk_by(|a, b| a.0 == b.0) {
            let sec = part[0].0;
            let (name, ico) = section(sec);
            let mut threads = vec![];
            for (_, id) in part {
                let t = &*self.list.threads[id];
                if visible(t) {
                    threads.push(t)
                }
                if searching {
                    let mut next = vec![id];
                    while let Some(p) = next.pop() {
                        if !seen.insert(p) {
                            continue;
                        }
                        if let Some(children) = self.list.children.get(p) {
                            for child in children {
                                let c = &*self.list.threads[child];
                                if visible(c) {
                                    threads.push(c)
                                }
                                next.push(child)
                            }
                        }
                    }
                }
            }
            if threads.is_empty() {
                continue;
            }
            any = true;
            let folded = !searching && self.folded.contains(name);
            result = result.push(
                btn(
                    row![
                        icon(if folded { "next" } else { "chevron" }, 12, MUTED),
                        icon(ico, 13, SOFT),
                        strong(name, 12, SOFT),
                        label(threads.len().to_string(), 11, MUTED),
                        space()
                    ]
                    .align_y(Center)
                    .spacing(6),
                    (!searching).then(|| Msg::Fold(name.into())),
                    TRANSPARENT,
                )
                .padding([6, 6])
                .width(Fill),
            );
            if folded {
                continue;
            }
            let folders = self.list.by_sent && sec == Section::Active;
            let limit = self
                .limits
                .get(&sec)
                .copied()
                .unwrap_or(if sec == Section::Settled { 10 } else { 45 });
            let total = threads.len();
            paginate(&mut threads, sec, self.list.by_sent, limit);
            let group_of = |t: &&t3::Thread| {
                if folders {
                    t.project.clone()
                } else {
                    t.group.clone()
                }
            };
            for group_rows in threads.chunk_by(|a, b| group_of(a) == group_of(b)) {
                let first = group_rows[0];
                let group = group_of(&first);
                let mut hidden = false;
                if !group.is_empty() {
                    let parked = matches!(sec, Section::Snoozed | Section::Settled);
                    let key = if folders {
                        format!("project/{group}")
                    } else if parked {
                        format!("{name}/{group}")
                    } else {
                        format!("group/{group}")
                    };
                    hidden = !searching && (self.folded.contains(&key) != parked);
                    let title = if folders {
                        self.list.project_label(&first.project)
                    } else if first.group_name.is_empty() {
                        "Thread group"
                    } else {
                        &first.group_name
                    };
                    let mut heading = row![
                        icon(if hidden { "next" } else { "chevron" }, 12, MUTED),
                        if folders {
                            self.project_icon(self.list.project(&first.project), 16)
                        } else {
                            icon("folder", 14, LILAC)
                        },
                        container(line(short(title, 38), 12, LILAC).font(HEAVY))
                            .clip(true)
                            .width(Fill),
                        label(group_rows.len().to_string(), 11, MUTED)
                    ]
                    .align_y(Center)
                    .spacing(7);
                    if hidden
                        && group_rows
                            .iter()
                            .any(|t| !t.request.is_empty() || self.list.child_waiting(&t.id))
                    {
                        heading = heading.push(dotted(AMBER))
                    }
                    result = result.push(
                        btn(heading, (!searching).then_some(Msg::Fold(key)), TRANSPARENT)
                            .padding([5, 13])
                            .width(Fill),
                    );
                }
                let more_key = format!("all/{group}");
                let full = self.folded.contains(&more_key);
                for (index, t) in group_rows.iter().enumerate() {
                    let selected = self.panel == Panel::Thread && self.current == t.id;
                    if !selected && (hidden || folders && !searching && !full && index >= 6) {
                        continue;
                    }
                    result = result.push(self.list_item(t, !group.is_empty() || t.child));
                }
                if folders && group_rows.len() > 6 && !searching && !hidden {
                    result = result.push(chip(
                        if full {
                            "Show less"
                        } else {
                            "Show all in project"
                        },
                        Msg::Fold(more_key),
                        TRANSPARENT,
                        LILAC,
                    ))
                }
            }
            if total > threads.len() {
                result = result.push(chip(
                    if sec == Section::Settled {
                        format!("Show {} more", (total - threads.len()).min(25))
                    } else {
                        format!("Show more in {name}")
                    },
                    Msg::More(sec),
                    PLATE,
                    SOFT,
                ));
            }
            result = result.push(gap(5))
        }
        if !any {
            if self.attention || !needle.is_empty() {
                return empty(
                    "search",
                    if self.attention {
                        "Nothing needs you"
                    } else {
                        "No matches"
                    },
                    "Try a different title, environment or project.",
                    Some(chip(
                        "All threads",
                        if self.attention {
                            Msg::Attention
                        } else {
                            Msg::Search(String::new())
                        },
                        PLATE,
                        SOFT,
                    )),
                );
            }
            if let Some(project) = self
                .project_filter
                .as_ref()
                .and_then(|id| self.list.project(id))
            {
                return empty(
                    "folder",
                    "No threads here",
                    "Start work in this project or choose another one.",
                    Some(action(
                        "plus",
                        "New thread",
                        Msg::NewIn(project.id.clone()),
                        LILAC,
                        DARK,
                    )),
                );
            }
            if self.online {
                return empty(
                    "inbox",
                    "Your first thread",
                    "Choose a project or start in Scratch.",
                    Some(action(
                        "plus",
                        "New thread",
                        Msg::Panel(Panel::Scratch),
                        LILAC,
                        DARK,
                    )),
                );
            }
            return empty(
                "bolt",
                "Scratch is ready",
                "T3 will open when you send your first prompt. Music and Windows sound still work.",
                Some(action(
                    "plus",
                    "New thread",
                    Msg::Panel(Panel::Scratch),
                    LILAC,
                    DARK,
                )),
            );
        }
        scroll(container(result).padding([0, 7]), "list").into()
    }
    pub(super) fn sidebar(&self) -> El<'_> {
        match self.directory {
            Some(Directory::Environments) => return self.environments(false),
            Some(Directory::Projects) => return self.project_directory(),
            None => {}
        }
        let start = self
            .project_filter
            .as_deref()
            .and_then(|id| self.list.project(id))
            .map_or(Msg::Panel(Panel::Scratch), |p| Msg::NewIn(p.id.clone()));
        let new = action("plus", "New thread", start, LILAC, DARK);
        let head = row![
            strong("Threads", 17, INK),
            space(),
            new,
            glyph("settings", SOFT, Some(Msg::Panel(Panel::Settings)))
        ]
        .spacing(6)
        .align_y(Center);
        let mut items = column![head].spacing(8);
        if self.attention {
            items = items.push(
                btn(
                    row![
                        icon("bell", 15, AMBER),
                        strong("Needs you", 13, AMBER),
                        space(),
                        icon("close", 14, AMBER)
                    ]
                    .spacing(8)
                    .align_y(Center),
                    Some(Msg::Attention),
                    WARN,
                )
                .width(Fill),
            )
        }
        items = items
            .push(
                field(
                    if self.split() {
                        "Search threads and projects"
                    } else {
                        "Search threads, projects and environments"
                    },
                    &self.search,
                )
                .id("search")
                .on_input(Msg::Search),
            )
            .push(self.scopes());
        let mut body = column![container(items).padding([12, 15])];
        if !self.online {
            body = body.push(
                container(
                    row![
                        label(short(&self.connection, 110), 12, SOFT).width(Fill),
                        glyph("reset", LILAC, Some(Msg::Refresh))
                    ]
                    .align_y(Center)
                    .spacing(4),
                )
                .padding([0, 15]),
            )
        }
        body = body.push(self.sidebar_rows());
        body.push(gap(10)).height(Fill).width(Fill).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouping_uses_only_the_current_settled_page() {
        let make = |id: &str, g: &str| t3::Thread {
            id: id.into(),
            group: g.into(),
            ..Default::default()
        };
        let input = [
            make("a", "G"),
            make("b", ""),
            make("c", "G"),
            make("d", "G"),
        ];
        let mut rows: Vec<_> = input.iter().collect();
        paginate(&mut rows, Section::Settled, false, 3);
        assert_eq!(
            rows.iter().map(|t| &*t.id).collect::<Vec<_>>(),
            ["a", "c", "b"]
        )
    }
    #[test]
    fn project_mode_gathers_active_rows_without_losing_their_send_order() {
        let make = |id: &str, p: &str| t3::Thread {
            id: id.into(),
            project: p.into(),
            ..Default::default()
        };
        let input = [make("a", "A"), make("b", "B"), make("c", "A")];
        let mut rows: Vec<_> = input.iter().collect();
        paginate(&mut rows, Section::Active, true, 3);
        assert_eq!(
            rows.iter().map(|t| &*t.id).collect::<Vec<_>>(),
            ["a", "c", "b"]
        )
    }
}
