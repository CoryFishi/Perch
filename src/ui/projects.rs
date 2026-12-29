use super::*;
use iced::widget::{column, image};
use std::collections::HashMap;

fn rgb(c: u32) -> Color {
    Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn mark(value: &t3::ProjectIcon, size: u32) -> El<'static> {
    match value {
        t3::ProjectIcon::NoProject => icon("scratch", size, MUTED),
        t3::ProjectIcon::Emoji(value) => container(
            label(value, size * 4 / 5, INK)
                .font(Font::with_name("Segoe UI Emoji"))
                .wrapping(text::Wrapping::None),
        )
        .center(size)
        .clip(true)
        .into(),
        t3::ProjectIcon::Monogram(initials, color) => {
            let c = rgb(*color);
            let face = Font {
                weight: iced::font::Weight::Bold,
                ..MONO
            };
            let glyph = label(initials, (size * 9 / 16).max(9), c)
                .font(face)
                .wrapping(text::Wrapping::None);
            fill(glyph, Color { a: 0.14, ..c }, size / 4)
                .center(size)
                .clip(true)
                .into()
        }
        t3::ProjectIcon::Lucide(name, color) => {
            let path = format!("assets/lucide/{name}.svg");
            let glyph = lucide_static_svg::Icon::from_asset_path(&path)
                .unwrap_or(lucide_static_svg::Icon::FolderCode);
            let c = rgb(*color);
            svg(svg::Handle::from_memory(glyph.svg_bytes()))
                .width(size)
                .height(size)
                .style(move |_, _| svg::Style { color: Some(c) })
                .into()
        }
    }
}

fn compact_path(path: &str, limit: usize) -> String {
    if path.chars().count() <= limit {
        return path.to_owned();
    }
    let suffix = path.chars().rev().take(limit - 1).collect::<Vec<_>>();
    format!("…{}", suffix.into_iter().rev().collect::<String>())
}

fn menu_button(glyph: El<'static>, name: &str, active: bool, msg: Msg) -> El<'static> {
    let color = if active { LILAC } else { SOFT };
    btn(
        row![
            glyph,
            container(line(name, 12, color).font(HEAVY))
                .width(Fill)
                .clip(true),
            icon("chevron", 13, color)
        ]
        .spacing(7)
        .align_y(Center),
        Some(msg),
        if active { TINT } else { PLATE },
    )
    .padding([6, 9])
    .width(Fill)
    .into()
}

fn machine_icon(machine: &t3::Environment, size: u32, color: Color) -> El<'static> {
    let kind = match machine.machine.as_str() {
        "laptop" => "laptop",
        "server" | "linux" => "server",
        "cloud" => "cloud",
        _ => "desktop",
    };
    icon(kind, size, color)
}

fn machine_row(
    machine: &t3::Environment,
    status: Option<Color>,
    description: &str,
    select: Msg,
    selected: bool,
) -> El<'static> {
    let mut details = Row::new().align_y(Center).spacing(6);
    if let Some(fg) = status {
        details = details.push(dotted(fg));
    }
    let info = container(
        column![
            line(short(machine.name(), 48), 14, INK).font(HEAVY),
            details.push(line(description, 12, SOFT)),
        ]
        .spacing(2),
    )
    .width(Fill)
    .clip(true);
    let mark = fill(
        machine_icon(machine, 21, LILAC),
        if selected { PLATE } else { TINT },
        10,
    )
    .center(37);
    btn(
        row![mark, info, icon("next", 15, SOFT)]
            .spacing(10)
            .align_y(Center),
        Some(select),
        if selected { TINT } else { PLATE },
    )
    .width(Fill)
    .padding(12)
    .into()
}

impl App {
    pub(super) fn project_icon(&self, project: Option<&t3::Project>, size: u32) -> El<'static> {
        let Some(p) = project else {
            return icon("folder", size, MUTED);
        };
        if let Some(handle) = p.favicon.as_ref().and_then(|key| self.artwork.get(key)) {
            return image(handle.clone()).width(size).height(size).into();
        }
        mark(&p.icon, size)
    }

    pub(super) fn environment_icon(&self, size: u32, color: Color) -> El<'static> {
        machine_icon(&self.catalog.environment, size, color)
    }

    pub(super) fn draft_machine_icon(&self, size: u32, color: Color) -> El<'static> {
        machine_icon(&self.model_catalog().environment, size, color)
    }

    pub(super) fn project_overview(&self) -> El<'static> {
        let Some(p) = self
            .project_filter
            .as_deref()
            .and_then(|id| self.list.project(id))
        else {
            return empty(
                "chat",
                "Pick a thread",
                "Open a conversation on the left, or choose a project when you start a new thread.",
                Some(action(
                    "plus",
                    "New thread",
                    Msg::Panel(Panel::Scratch),
                    LILAC,
                    DARK,
                )),
            );
        };
        let destination = row![
            self.environment_icon(15, MUTED),
            label(self.catalog.environment.name(), 12, SOFT)
        ]
        .spacing(6)
        .align_y(Center);
        let mut info = column![
            self.project_icon(Some(p), 38),
            strong(self.list.project_label(&p.id), 19, INK).align_x(Center),
            destination
        ]
        .spacing(8)
        .align_x(Center)
        .max_width(350);
        if !p.scratch {
            info = info.push(label(&p.root, 12, MUTED).align_x(Center));
        }
        container(
            info.push(gap(5))
                .push(action(
                    "plus",
                    "New thread",
                    Msg::NewIn(p.id.clone()),
                    LILAC,
                    DARK,
                ))
                .push(chip("All projects", Msg::Scope(None), TRANSPARENT, SOFT)),
        )
        .center(Fill)
        .padding(18)
        .into()
    }

    pub(super) fn scopes(&self) -> El<'static> {
        let current = self
            .project_filter
            .as_deref()
            .and_then(|id| self.list.project(id));
        let name = current.map_or("All projects", |p| self.list.project_label(&p.id));
        let max = if self.split() { 12 } else { 26 };
        let env = self.catalog.environment.name();
        row![
            menu_button(
                self.environment_icon(15, if self.online { SOFT } else { MUTED }),
                &short(env, max),
                false,
                Msg::Browse(Some(Directory::Environments))
            ),
            menu_button(
                self.project_icon(current, 16),
                &short(name, max),
                current.is_some(),
                Msg::Browse(Some(Directory::Projects))
            )
        ]
        .spacing(7)
        .align_y(Center)
        .into()
    }

    pub(super) fn environments(&self, composing: bool) -> El<'static> {
        if (composing || !self.split())
            && let Some(machine) = self.selected_machine()
        {
            return self.desktop_projects(machine);
        }
        let (back, select) = if composing {
            (Msg::Picker(None), Msg::Picker(Some(Picker::Project)))
        } else {
            (Msg::Browse(None), Msg::Browse(Some(Directory::Projects)))
        };
        let local = &self.catalog.environment;
        let n = self.list.projects.iter().filter(|p| !p.scratch).count();
        let fg = if self.online { GREEN } else { AMBER };
        let text = if self.online {
            format!("This PC  ·  {n} project{}", if n == 1 { "" } else { "s" })
        } else {
            "Offline".into()
        };
        let mut rows = column![machine_row(local, Some(fg), &text, select, false)].spacing(9);
        for other in &self.catalog.linked {
            let n = other
                .projects
                .iter()
                .filter(|p| p.icon != t3::ProjectIcon::NoProject)
                .count();
            let paired = self.catalog.peers.contains(&other.id);
            let description = if paired {
                if let Some(live) = self.remote_ready(&other.id) {
                    let n = live.projects.len();
                    format!("Linked  ·  {n} project{}", if n == 1 { "" } else { "s" })
                } else if self.machines.loading.contains(&other.id) {
                    "Loading projects…".into()
                } else if self.machines.errors.contains_key(&other.id) {
                    "Linked  ·  Check connection".into()
                } else {
                    "Linked  ·  Start a thread".into()
                }
            } else if other.projects.is_empty() {
                "Saved  ·  Link in T3 to start".to_owned()
            } else {
                format!(
                    "Saved  ·  {n} project{}  ·  Link in T3 to start",
                    if n == 1 { "" } else { "s" }
                )
            };
            rows = rows.push(machine_row(
                other,
                paired.then_some(if self.remote_ready(&other.id).is_some() {
                    GREEN
                } else {
                    LILAC
                }),
                &description,
                Msg::BrowseMachine(other.id.clone()),
                self.remote.as_ref() == Some(&other.id),
            ));
        }
        if !self.online {
            rows = rows.push(label("Projects refresh when T3 reconnects.", 12, MUTED));
        }
        if !self.list.projects.is_empty() {
            rows = rows
                .push(gap(4))
                .push(subheading("Projects on this PC"))
                .push(self.project_choices(composing));
        }
        let header = header(
            "Environments",
            back,
            Some(glyph("reset", MUTED, Some(Msg::Refresh))),
        );
        container(column![header, scroll(rows, "environments")].spacing(12))
            .width(Fill)
            .height(Fill)
            .padding([12, 15])
            .into()
    }

    pub(super) fn selected_machine(&self) -> Option<&t3::Environment> {
        let id = self.remote.as_ref()?;
        self.catalog.linked.iter().find(|e| &e.id == id)
    }

    pub(super) fn desktop_projects(&self, machine: &t3::Environment) -> El<'static> {
        if let Some(live) = self.remote_ready(&machine.id) {
            return self.live_projects(machine, live);
        }
        let loading = self.machines.loading.contains(&machine.id);
        let ready = self.online && !self.waiting && !loading;
        let button = ready.then(|| {
            action(
                "open",
                "Open T3",
                Msg::OpenInDesktop(machine.id.clone(), None),
                TINT,
                LILAC,
            )
        });
        let mut controls = Row::new();
        if let Some(b) = button {
            controls = controls.push(b);
        }
        let controls = controls
            .push(glyph("reset", MUTED, (!loading).then_some(Msg::Refresh)))
            .spacing(7)
            .align_y(Center);
        let head = header(&short(machine.name(), 24), Msg::Back, Some(controls.into()));
        let tip = if !self.online {
            "Reconnect to T3 to start threads on this machine."
        } else if loading {
            "Loading projects and models from this machine…"
        } else if let Some(error) = self.machines.errors.get(&machine.id) {
            error
        } else if self.catalog.peers.contains(&machine.id) {
            "Refresh to load live projects and start a thread."
        } else {
            "Ask T3 to link this machine for new threads, then refresh here."
        };
        let rows = self.cached_projects(machine, ready);
        container(column![head, label(tip, 12, SOFT), scroll(rows, "desktop-projects")].spacing(10))
            .padding([12, 15])
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn cached_projects(&self, machine: &t3::Environment, ready: bool) -> El<'static> {
        let mut rows = Column::new().width(Fill).spacing(4);
        if machine.projects.is_empty() {
            rows = rows.push(label(
                "No cached projects. Open this machine in T3, then refresh Environments.",
                13,
                MUTED,
            ));
        } else {
            rows = rows.push(subheading("Cached projects")).push(gap(3));
        }
        let first = machine.projects.iter().position(|p| !p.threads.is_empty());
        for (index, project) in machine.projects.iter().enumerate() {
            let n = project.threads.len();
            let key = format!("desktop:{}:{}", machine.id, project.id);
            let expanded = n != 0 && ((Some(index) == first) != self.folded.contains(&key));
            let mut item = row![
                mark(&project.icon, 22),
                container(line(short(&project.title, 38), 13, INK).font(HEAVY))
                    .width(Fill)
                    .clip(true),
            ]
            .align_y(Center)
            .spacing(9);
            if n == 0 {
                item = item.push(label("No recent threads", 11, MUTED));
            } else {
                item = item.push(label(n.to_string(), 12, SOFT)).push(icon(
                    if expanded { "chevron" } else { "next" },
                    14,
                    SOFT,
                ));
            }
            rows = rows.push(
                btn(item, (n > 0).then_some(Msg::Fold(key)), PLATE)
                    .width(Fill)
                    .padding([9, 11]),
            );
            if expanded {
                for thread in &project.threads {
                    let msg = ready
                        .then(|| Msg::OpenInDesktop(machine.id.clone(), Some(thread.id.clone())));
                    let title = container(line(short(&thread.title, 61), 13, SOFT))
                        .width(Fill)
                        .clip(true);
                    rows = rows.push(
                        btn(
                            row![icon("chat", 14, MUTED), title, icon("open", 14, LILAC)]
                                .spacing(9)
                                .align_y(Center),
                            msg,
                            TRANSPARENT,
                        )
                        .width(Fill)
                        .padding(iced::Padding {
                            left: 22.,
                            right: 11.,
                            top: 6.,
                            bottom: 6.,
                        }),
                    );
                }
            }
        }
        rows.into()
    }

    fn live_projects(&self, machine: &t3::Environment, live: &t3::RemoteWorkspace) -> El<'static> {
        let id = &machine.id;
        let composing = self.picker == Some(Picker::Environment);
        let ready = !self.waiting;
        let scratch = btn(
            row![icon("plus", 15, DARK), strong("Scratch", 12, DARK)]
                .align_y(Center)
                .spacing(5),
            ready.then(|| Msg::NewOn(id.clone(), None)),
            LILAC,
        )
        .padding([7, 11]);
        let head = header(
            &short(machine.name(), 24),
            Msg::Back,
            Some(
                row![
                    scratch,
                    glyph("reset", MUTED, ready.then_some(Msg::Refresh))
                ]
                .spacing(6)
                .align_y(Center)
                .into(),
            ),
        );
        let mut top = column![head].spacing(10);
        if let Some(created) = self.machines.started.get(id) {
            let summary = column![
                strong("Thread started", 12, GREEN),
                line(short(&created.title, 39), 12, SOFT)
            ]
            .spacing(1);
            top = top.push(
                btn(
                    row![
                        icon("check", 17, GREEN),
                        container(summary).width(Fill).clip(true),
                        strong("Open in T3", 12, LILAC),
                        icon("open", 14, LILAC)
                    ]
                    .align_y(Center)
                    .spacing(8),
                    ready.then(|| Msg::OpenStarted(id.clone())),
                    PLATE,
                )
                .width(Fill)
                .padding([9, 11]),
            );
        }
        let needle = self.project_query.trim().to_lowercase();
        let mut rows = Column::new().width(Fill).spacing(4);
        let count = live.projects.len();
        let summary = format!(
            "Connected  ·  {count} project{}",
            if count == 1 { "" } else { "s" }
        );
        top = top.push(
            row![dotted(GREEN), label(summary, 12, SOFT)]
                .align_y(Center)
                .spacing(6),
        );
        if count > 4 || !needle.is_empty() {
            top = top.push(
                field("Search by name or folder", &self.project_query)
                    .id("project-query")
                    .on_input(Msg::FindProject),
            );
        }
        let mut matches = 0;
        for project in live.projects.iter().filter(|p| p.matches(&needle)) {
            matches += 1;
            let selected = composing
                && self.launch.environment == *id
                && self.launch.project.as_ref() == Some(&project.id);
            let mut summary = column![
                line(
                    short(&project.title, 40),
                    13,
                    if selected { LILAC } else { INK }
                )
                .font(HEAVY)
            ]
            .spacing(2);
            if !project.root.is_empty() {
                summary = summary.push(line(compact_path(&project.root, 51), 11, MUTED));
            }
            let cta = if composing {
                if selected { "Selected" } else { "Choose" }
            } else {
                "New"
            };
            let glyph = if selected {
                "check"
            } else if composing {
                "next"
            } else {
                "plus"
            };
            let action = fill(
                row![icon(glyph, 14, LILAC), strong(cta, 12, LILAC)]
                    .align_y(Center)
                    .spacing(4),
                TINT,
                8,
            )
            .padding([6, 10]);
            let item = row![
                mark(&project.icon, 23),
                container(summary).clip(true).width(Fill),
                action
            ]
            .align_y(Center)
            .spacing(10);
            rows = rows.push(
                btn(
                    item,
                    ready.then(|| Msg::NewOn(id.clone(), Some(project.id.clone()))),
                    TRANSPARENT,
                )
                .width(Fill)
                .padding([8, 9]),
            );
        }
        if matches == 0 {
            let message = if count == 0 {
                "Use Scratch to start without a project."
            } else {
                "No matching projects."
            };
            rows = rows.push(label(message, 13, MUTED));
        }
        if !composing && needle.is_empty() && !machine.projects.is_empty() {
            rows = rows.push(gap(9)).push(self.cached_projects(machine, ready));
        }
        container(top.push(scroll(rows, "desktop-projects")))
            .padding([12, 15])
            .width(Fill)
            .height(Fill)
            .into()
    }

    pub(super) fn project_choices(&self, composing: bool) -> El<'static> {
        let narrow = !composing && self.split();
        let needle = if composing {
            &self.filter
        } else {
            &self.project_query
        }
        .trim()
        .to_lowercase();
        let mut options = Column::new().spacing(2);
        let mut counts: HashMap<&str, usize> = HashMap::new();
        if !composing {
            for (_, id) in &self.list.order {
                *counts.entry(&self.list.threads[id].project).or_default() += 1;
            }
        }
        let any = !composing && self.project_filter.is_none()
            || composing && !self.remote_draft() && self.launch.project.is_none();
        let mut matches = 0;
        if !composing || "scratch no project".contains(&needle) {
            let (first, title, select) = if composing {
                (icon("scratch", 21, MUTED), "Scratch", Msg::Project(None))
            } else {
                (icon("layers", 20, LILAC), "All projects", Msg::Scope(None))
            };
            let mut top = row![
                first,
                strong(title, 13, if any { LILAC } else { INK }).width(Fill)
            ]
            .align_y(Center)
            .spacing(10);
            if any {
                top = top.push(icon("check", 15, LILAC))
            }
            options = options.push(
                btn(top, Some(select), if any { TINT } else { TRANSPARENT })
                    .padding([10, 12])
                    .width(Fill),
            );
            if composing {
                matches += 1;
            }
        }
        for p in self
            .list
            .projects
            .iter()
            .filter(|p| (!composing || !p.scratch) && p.matches(&needle))
        {
            matches += 1;
            let (selected, choose) = if composing {
                (
                    !self.remote_draft() && self.launch.project.as_ref() == Some(&p.id),
                    Msg::Project(Some(p.id.clone())),
                )
            } else {
                (
                    self.project_filter.as_ref() == Some(&p.id),
                    Msg::Scope(Some(p.id.clone())),
                )
            };
            let fg = if selected { LILAC } else { INK };
            let title = self.list.project_label(&p.id);
            let mut name =
                row![line(short(title, if narrow { 16 } else { 40 }), 13, fg).font(HEAVY)]
                    .spacing(6)
                    .align_y(Center);
            if p.pinned {
                name = name.push(icon("pin", 12, LILAC))
            }
            let desc = if p.scratch {
                "Scratch".into()
            } else {
                compact_path(&p.root, if narrow { 20 } else { 54 })
            };
            let info = container(column![name, line(desc, 11, MUTED)].spacing(2))
                .width(Fill)
                .clip(true);
            let mut item = row![self.project_icon(Some(p), 23), info]
                .spacing(10)
                .align_y(Center);
            if selected {
                item = item.push(icon("check", 15, LILAC));
            } else if !composing {
                item = item.push(label(
                    counts
                        .get(p.id.as_str())
                        .copied()
                        .unwrap_or_default()
                        .to_string(),
                    11,
                    MUTED,
                ));
            }
            let mut parts = row![
                btn(
                    item,
                    Some(choose),
                    if selected { TINT } else { TRANSPARENT }
                )
                .width(Fill)
                .padding([8, 12])
            ]
            .align_y(Center)
            .spacing(3);
            if !composing {
                parts = parts.push(action("plus", "New", Msg::NewIn(p.id.clone()), TINT, LILAC))
            }
            options = options.push(parts);
        }
        if matches == 0 && !needle.is_empty() {
            options = options.push(container(label("No matching projects", 13, MUTED)).padding(12));
        }
        options.into()
    }

    pub(super) fn project_directory(&self) -> El<'_> {
        let head = header(
            "Projects",
            Msg::Browse(None),
            Some(glyph("reset", MUTED, Some(Msg::Refresh))),
        );
        let env = btn(
            row![
                self.environment_icon(14, SOFT),
                line(
                    short(
                        self.catalog.environment.name(),
                        if self.split() { 24 } else { 45 }
                    ),
                    12,
                    SOFT
                ),
                icon("chevron", 12, MUTED)
            ]
            .spacing(6)
            .align_y(Center),
            Some(Msg::Browse(Some(Directory::Environments))),
            TRANSPARENT,
        )
        .padding([3, 6]);
        let mut top = column![
            head,
            env,
            field("Search by name or folder", &self.project_query)
                .id("project-query")
                .on_input(Msg::FindProject),
        ]
        .spacing(8);
        if !self.online {
            top = top.push(label(
                "T3 is offline. Projects refresh when it reconnects.",
                12,
                AMBER,
            ));
        }
        if self.online && self.list.projects.is_empty() {
            top = top.push(label(
                "There are no projects on this machine yet.",
                12,
                MUTED,
            ));
        }
        container(column![top, scroll(self.project_choices(false), "directory")].spacing(10))
            .padding([12, 15])
            .width(Fill)
            .height(Fill)
            .into()
    }
}
