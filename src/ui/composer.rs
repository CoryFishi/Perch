use super::*;
use iced::keyboard::{self, key::Named};
use iced::widget::column;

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

fn destination(title: &str, mark: El<'static>, value: &str, picker: Picker) -> El<'static> {
    let value = row![
        mark,
        container(line(short(value, 24), 13, INK).font(HEAVY))
            .width(Fill)
            .clip(true),
        icon("chevron", 13, SOFT)
    ]
    .spacing(7)
    .align_y(Center);
    btn(
        column![label(title, 11, SOFT), value].spacing(4),
        Some(Msg::Picker(Some(picker))),
        PLATE,
    )
    .width(Fill)
    .padding([8, 11])
    .into()
}

impl App {
    pub(super) fn compose(&self, new: bool) -> El<'_> {
        let busy = !new && self.row().is_some_and(|t| t.busy());
        let run = self.row().map_or("", |t| t.active_run.as_str());
        let remote = new && self.remote_draft();
        let uncertain = remote
            && !self.waiting
            && self
                .launch
                .remote
                .as_ref()
                .is_some_and(t3::RemoteOrigin::submitted);
        let ready = !uncertain && (!busy || !run.is_empty()) && (!remote || self.can_send_remote());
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
        } else if uncertain {
            bar = bar
                .push(label("Check T3 for this thread first", 12, AMBER))
                .push(chip("Allow retry", Msg::AllowRetry, WARN, AMBER));
        } else if remote {
            bar = if ready {
                bar.push(icon("shield", 14, SOFT)).push(label(
                    "Ask first on this machine",
                    12,
                    SOFT,
                ))
            } else {
                bar.push(label("Recheck the machine in Environments", 12, AMBER))
            }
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
        }
        if !new
            && ready
            && self.progress.is_empty()
            && self.online
            && let Some(t) = self.row()
        {
            bar = bar.push(self.thread_model_button(t));
        } else {
            bar = bar.push(space());
        }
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
    fn project_picker(&self) -> El<'_> {
        let mut top = column![
            header(
                "Choose a project",
                Msg::Picker(None),
                Some(self.environment_button())
            ),
            field("Search by name or folder", &self.filter)
                .on_input(Msg::Filter)
                .id("filter"),
        ]
        .spacing(11);
        if !self.online {
            top = top.push(label(
                "T3 is offline. Choices refresh when you reconnect.",
                12,
                AMBER,
            ))
        }
        container(top.push(scroll(self.project_choices(true), "chooser")))
            .padding(16)
            .height(Fill)
            .width(Fill)
            .into()
    }

    fn environment_button(&self) -> El<'static> {
        btn(
            row![
                self.environment_icon(15, SOFT),
                line(short(self.catalog.environment.name(), 20), 12, SOFT),
                icon("chevron", 12, MUTED)
            ]
            .spacing(6)
            .align_y(Center),
            Some(Msg::Picker(Some(Picker::Environment))),
            TRANSPARENT,
        )
        .padding([6, 8])
        .into()
    }
    pub(super) fn scratch(&self) -> El<'_> {
        match self.picker {
            Some(Picker::Environment) => return self.environments(true),
            Some(Picker::Project) => return self.project_picker(),
            Some(Picker::Model) => return self.model_picker(),
            _ => {}
        }
        let project = self.launch.project.as_deref().map_or("Scratch", |id| {
            if self.remote_draft() {
                self.draft_project(id)
                    .map_or("Project unavailable", |p| p.title.as_str())
            } else {
                self.list.project_label(id)
            }
        });
        let head = header(
            "New thread",
            Msg::Panel(Panel::Threads),
            Some(glyph("settings", MUTED, Some(Msg::Panel(Panel::Settings)))),
        );
        let project_mark = match self.launch.project.as_deref() {
            None => icon("scratch", 16, LILAC),
            Some(id) => self.project_icon(self.draft_project(id), 16),
        };
        let destinations = row![
            destination(
                "Environment",
                self.draft_machine_icon(16, LILAC),
                self.model_catalog().environment.name(),
                Picker::Environment
            ),
            destination("Project", project_mark, project, Picker::Project)
        ]
        .spacing(8);
        let mut controls = row![self.model_button()].spacing(8).align_y(Center);
        if self.launch.project.is_some() {
            controls = controls.push(action(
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
        let mut body = column![head, destinations, controls]
            .spacing(10)
            .height(Fill);
        let unrestricted = self.launch.mode == t3::PermissionMode::FullAccess;
        if self.launch.worktree || unrestricted {
            let mut extra = Row::new().spacing(8).align_y(Center);
            if self.launch.worktree {
                extra = extra.push(label("Base", 12, MUTED)).push(
                    field("HEAD", &self.launch.base_ref)
                        .width(130)
                        .on_input(Msg::BaseRef),
                );
            }
            if unrestricted {
                extra = extra.push(icon("shield", 14, AMBER)).push(label(
                    "Unrestricted actions",
                    12,
                    AMBER,
                ));
            }
            body = body.push(extra);
        }
        let body = body.push(self.compose(true));
        container(body)
            .padding([14, 17])
            .width(Fill)
            .height(Fill)
            .into()
    }
}
