use super::*;
use iced::keyboard::{self, key::Named};
use iced::widget::column;
const MODES: [(&str, &str, &str); 4] = [
    (
        "approval-required",
        "Ask first",
        "Request approval for protected actions.",
    ),
    (
        "auto-accept-edits",
        "Accept edits",
        "Allow file edits automatically.",
    ),
    (
        "auto",
        "Auto",
        "Use the provider’s automatic approval policy.",
    ),
    (
        "full-access",
        "Full access",
        "Allow unrestricted actions where the provider supports it.",
    ),
];
pub(super) fn option(title: &str, desc: &str, on: bool, msg: Msg) -> El<'static> {
    let mut descs = column![strong(title, 13, if on { LILAC } else { INK })]
        .width(Fill)
        .spacing(3);
    if !desc.is_empty() {
        descs = descs.push(label(desc, 12, SOFT))
    }
    btn(
        row![
            descs,
            icon(
                if on { "check" } else { "next" },
                15,
                if on { LILAC } else { MUTED }
            )
        ]
        .spacing(7)
        .align_y(Center),
        Some(msg),
        if on { TINT } else { TRANSPARENT },
    )
    .padding([9, 12])
    .width(Fill)
    .into()
}

impl App {
    pub(super) fn compose(&self, new: bool) -> El<'_> {
        let busy = !new && self.row().is_some_and(|t| t.busy());
        let run = self.row().map_or("", |t| t.active_run.as_str());
        let ready = !busy || !run.is_empty();
        let how = if busy {
            Delivery::Steer(run.into())
        } else {
            Delivery::Send
        };
        let send = Msg::Send(how.clone());
        let title = if new {
            "Start"
        } else if busy {
            "Steer"
        } else {
            "Send"
        };
        let available = ready && !self.waiting && !self.editor.text().trim().is_empty();
        let input = text_editor(&self.editor)
            .id("composer")
            .on_action(Msg::Edit)
            .placeholder(if new {
                "What would you like to work on?"
            } else if busy {
                "Steer this turn or queue a follow-up…"
            } else {
                "Message this thread…"
            })
            .size(if new { 15 } else { 14 })
            .height(if new {
                iced::Length::Fill
            } else {
                iced::Length::Fixed(64.0)
            })
            .wrapping(text::Wrapping::WordOrGlyph)
            .padding([11, 12])
            .key_binding(move |key| {
                if matches!(key.status, text_editor::Status::Focused { .. })
                    && key.key == keyboard::Key::Named(Named::Enter)
                    && !key.modifiers.shift()
                {
                    ready.then(|| text_editor::Binding::Custom(Msg::Send(how.clone())))
                } else {
                    text_editor::Binding::from_key_press(key)
                }
            })
            .style(|_, status| text_editor::Style {
                background: iced::color!(0x1b1c25).into(),
                border: Border::default().rounded(11).width(1).color(
                    if matches!(status, text_editor::Status::Focused { .. }) {
                        iced::color!(0x8676b5)
                    } else {
                        LINE
                    },
                ),
                value: INK,
                placeholder: MUTED,
                selection: iced::color!(0x5f5088),
            });
        let mut bar = Row::new().spacing(6).align_y(Center);
        if !self.progress.is_empty() {
            bar = bar.push(label(&self.progress, 12, LILAC))
        } else if !self.online {
            bar = bar.push(label("Sending opens T3", 12, AMBER))
        } else if new {
            bar = bar.push(label("Shift + Enter for a new line", 12, MUTED))
        } else if busy {
            if !ready {
                bar = bar.push(label("Waiting for the active turn…", 12, SOFT))
            } else if self.row().is_some_and(|t| !t.child) {
                bar = bar.push(action(
                    "stop",
                    "Stop",
                    Msg::Manage(Organize::Stop(run.into())),
                    ERROR,
                    RED,
                ));
            }
            if let Some(d) = &self.detail
                && d.queued != 0
            {
                bar = bar.push(label(format!("{} queued", d.queued), 11, SOFT))
            }
        } else if let Some(t) = self.row() {
            bar = bar.push(line(short(&t.model, 28), 11, MUTED))
        }
        bar = bar.push(space());
        if busy && ready {
            bar = bar.push(
                btn(
                    row![icon("queue", 14, SOFT), strong("Queue", 12, SOFT)]
                        .spacing(5)
                        .align_y(Center),
                    available.then_some(Msg::Send(Delivery::Queue(run.into()))),
                    PLATE,
                )
                .padding([8, 11]),
            )
        }
        let color = if available { DARK } else { MUTED };
        bar = bar.push(
            btn(
                row![strong(title, 13, color), icon("send", 15, color)]
                    .spacing(7)
                    .align_y(Center),
                available.then_some(send),
                if available { LILAC } else { LINE },
            )
            .padding([8, 14]),
        );
        column![input, bar].spacing(9).into()
    }
    fn chooser(&self, picker: Picker) -> El<'_> {
        let title = match picker {
            Picker::Project => "Choose a project",
            Picker::Model => "Choose a model",
            _ => "Permissions",
        };
        let mut top = column![header(title, Msg::Picker(None), None)].spacing(11);
        let mut options = Column::new().spacing(3);
        let q = self.filter.to_lowercase();
        if matches!(picker, Picker::Model | Picker::Project) {
            top = top.push(
                field("Filter choices", &self.filter)
                    .on_input(Msg::Filter)
                    .id("filter"),
            );
        }
        match picker {
            Picker::Project => {
                options = options.push(option(
                    "Scratch",
                    "Start without choosing a project",
                    self.launch.project.is_none(),
                    Msg::Project(None),
                ));
                for p in self.list.projects.iter().filter(|p| {
                    !p.scratch
                        && (p.title.to_lowercase().contains(&q)
                            || p.root.to_lowercase().contains(&q))
                }) {
                    options = options.push(option(
                        &p.title,
                        &p.root,
                        self.launch.project.as_ref() == Some(&p.id),
                        Msg::Project(Some(p.id.clone())),
                    ))
                }
            }
            Picker::Model => {
                options = options.push(option(
                    "T3 default",
                    t3::text(&self.catalog.default["model"]),
                    self.launch.selection.is_none(),
                    Msg::Model(None),
                ));
                for (i, m) in self.catalog.models.iter().enumerate().filter(|(_, m)| {
                    m.name.to_lowercase().contains(&q)
                        || m.display.to_lowercase().contains(&q)
                        || m.slug.to_lowercase().contains(&q)
                }) {
                    let selected = self
                        .launch
                        .selection
                        .as_ref()
                        .is_some_and(|v| v["model"] == m.slug && v["instanceId"] == m.provider);
                    options =
                        options.push(option(&m.name, &m.display, selected, Msg::Model(Some(i))))
                }
            }
            _ => {
                for (mode, name, desc) in MODES {
                    options = options.push(option(
                        name,
                        desc,
                        self.launch.mode.as_deref().unwrap_or("approval-required") == mode,
                        Msg::Mode(mode),
                    ))
                }
            }
        }
        if !self.online && picker != Picker::Mode {
            top = top.push(label(
                "T3 is offline. Choices refresh when you reconnect.",
                12,
                AMBER,
            ))
        }
        container(top.push(scroll(options, "chooser")))
            .padding(16)
            .height(Fill)
            .width(Fill)
            .into()
    }

    pub(super) fn scratch(&self) -> El<'_> {
        if let Some(picker) = self.picker {
            return self.chooser(picker);
        }
        let project = self
            .launch
            .project
            .as_deref()
            .map_or("Scratch", |id| self.list.project_label(id));
        let model = self
            .launch
            .selection
            .as_ref()
            .unwrap_or(&self.catalog.default);
        let model = model["model"].as_str().unwrap_or("T3 default");
        let mode = self.launch.mode.as_deref().unwrap_or("approval-required");
        let mode_name = MODES
            .iter()
            .find(|m| m.0 == mode)
            .map_or("Ask first", |m| m.1);
        let head = header(
            "New thread",
            Msg::Panel(Panel::Threads),
            Some(glyph("settings", MUTED, Some(Msg::Panel(Panel::Settings)))),
        );
        let controls = row![
            action(
                "folder",
                short(project, 15),
                Msg::Picker(Some(Picker::Project)),
                TINT,
                LILAC
            ),
            action(
                "bolt",
                short(model, 17),
                Msg::Picker(Some(Picker::Model)),
                PLATE,
                SOFT
            ),
            space(),
            action(
                "shield",
                mode_name,
                Msg::Picker(Some(Picker::Mode)),
                if mode == "full-access" { WARN } else { PLATE },
                if mode == "full-access" { AMBER } else { SOFT }
            )
        ]
        .align_y(Center)
        .spacing(6);
        let mut options = row![action(
            if self.launch.plan { "check" } else { "file" },
            "Plan",
            Msg::Plan,
            if self.launch.plan { TINT } else { TRANSPARENT },
            if self.launch.plan { LILAC } else { SOFT }
        )]
        .spacing(8)
        .align_y(Center);
        if self.launch.project.is_some() {
            options = options.push(action(
                if self.launch.worktree {
                    "check"
                } else {
                    "branch"
                },
                "Worktree",
                Msg::Worktree,
                if self.launch.worktree {
                    TINT
                } else {
                    TRANSPARENT
                },
                if self.launch.worktree { LILAC } else { SOFT },
            ))
        }
        if self.launch.worktree {
            options = options.push(label("Base", 12, MUTED)).push(
                field("HEAD", &self.launch.base_ref)
                    .width(130)
                    .on_input(Msg::BaseRef),
            )
        } else if mode == "full-access" {
            options = options.push(label("Unrestricted actions", 12, AMBER))
        }
        let body = column![head, controls, options, self.compose(true)]
            .spacing(10)
            .height(Fill);
        container(body)
            .padding([14, 17])
            .width(Fill)
            .height(Fill)
            .into()
    }
}
