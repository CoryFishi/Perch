use super::models::hint;
use super::*;
use crate::app::voice::{BARS, Stage};
use iced::keyboard::{self, key::Named};
use iced::widget::{column, tooltip};
use perch::platform::clipboard;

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

/// A line above the text box that comes and goes. Its place is always taken,
/// because the box loses the keyboard when it moves among its siblings.
fn slot(line: Option<El<'_>>) -> El<'_> {
    let below = if line.is_some() { 9. } else { 0. };
    container(line.unwrap_or_else(|| Space::new().into()))
        .padding(iced::Padding::ZERO.bottom(below))
        .into()
}

/// Space the controls take inside the box, below the text.
const CONTROLS: u32 = 46;
/// Space the attachments take above the text.
const SHELF: u32 = 46;
const BOX: u32 = 112;

fn round(name: &str, on: bool, msg: Msg, bg: Color, fg: Color) -> El<'static> {
    let (bg, fg) = if on { (bg, fg) } else { (LINE, MUTED) };
    btn(
        container(icon(name, 16, fg)).center(32),
        on.then_some(msg),
        bg,
    )
    .padding(0)
    .style(move |theme, status| {
        let mut style = btn_style(bg)(theme, status);
        style.border = Border::default().rounded(16);
        style
    })
    .into()
}

fn attachment(i: usize, file: &t3::Attachment) -> El<'static> {
    let mark: El<'static> = match &file.preview {
        Some(preview) => iced::widget::image(preview.clone())
            .width(24)
            .height(24)
            .border_radius(5)
            .into(),
        None => container(icon("file", 16, LILAC)).center(24).into(),
    };
    fill(
        row![
            mark,
            column![
                line(short(&file.name, 15), 11, INK).font(HEAVY),
                line(file.size_label(), 10, MUTED)
            ],
            btn(
                container(icon("close", 12, SOFT)).center(20),
                Some(Msg::Detach(i)),
                TRANSPARENT
            )
            .padding(0)
        ]
        .spacing(6)
        .align_y(Center),
        LINE,
        8,
    )
    .padding([3, 5])
    .into()
}

impl App {
    fn shelf(&self) -> El<'_> {
        let mut shelf = Row::new().spacing(6).align_y(Center);
        for (i, file) in self.files.iter().enumerate() {
            shelf = shelf.push(attachment(i, file));
        }
        if self.gathering > 0 {
            shelf = shelf.push(label("Reading…", 12, SOFT));
        }
        scrollable(shelf)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(3).scroller_width(3),
            ))
            .width(Fill)
            .into()
    }

    /// Replaces the controls while the user dictates.
    fn dictation_bar(&self, stage: &Stage) -> El<'static> {
        let mut bar = Row::new().spacing(8).align_y(Center).push(hint(
            glyph("close", SOFT, Some(Msg::DropDictation)),
            "Discard the recording",
            tooltip::Position::Top,
        ));
        match stage {
            Stage::Recording {
                since,
                levels,
                finishing,
                ..
            } => {
                let mut meter = Row::new().spacing(2).align_y(Center).height(24);
                for i in 0..BARS {
                    let level = (levels.len() + i)
                        .checked_sub(BARS)
                        .map_or(0., |i| levels[i]);
                    meter = meter.push(
                        fill(Space::new(), if level > 0. { LILAC } else { MUTED }, 1)
                            .width(3)
                            .height(3. + 19. * level),
                    );
                }
                let seconds = since.elapsed().as_secs();
                bar = bar
                    .push(meter)
                    .push(label(
                        format!("{}:{:02}", seconds / 60, seconds % 60),
                        12,
                        SOFT,
                    ))
                    .push(space())
                    .push(hint(
                        round("check", !finishing, Msg::FinishDictation, LILAC, DARK),
                        "Add the words to your message · Enter",
                        tooltip::Position::Top,
                    ));
            }
            Stage::Failed(_) => {
                bar = bar
                    .push(label("Your recording is still here", 12, AMBER))
                    .push(space())
                    .push(chip("Try again", Msg::RetryDictation, WARN, AMBER));
            }
            _ => bar = bar.push(label("Transcribing…", 12, LILAC)),
        }
        bar.into()
    }

    /// Anything the user should know before sending a new thread.
    fn notice_line(&self, uncertain: bool) -> Option<El<'_>> {
        let line = |mark, text, color| {
            row![icon(mark, 14, color), label(text, 12, color)]
                .spacing(6)
                .align_y(Center)
        };
        Some(if uncertain {
            line("alert", "Check T3 for this thread first", AMBER)
                .push(space())
                .push(chip("Allow retry", Msg::AllowRetry, WARN, AMBER))
                .into()
        } else if self.remote_draft() {
            if !self.can_send_remote() {
                line("alert", "Recheck the machine in Environments", AMBER).into()
            } else if !self.files.is_empty() {
                line("alert", "Remove the attachments to use this machine", AMBER).into()
            } else {
                line("shield", "Ask first on this machine", SOFT).into()
            }
        } else if !self.online {
            line("alert", "Sending opens T3", AMBER).into()
        } else {
            return None;
        })
    }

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
        let ready = !uncertain
            && (!busy || !run.is_empty())
            && (!remote || self.can_send_remote() && self.files.is_empty());
        let how = if busy {
            Delivery::Steer(run.into())
        } else {
            Delivery::Send
        };
        let send = Msg::Send(how.clone());
        let available = ready && !self.waiting && self.gathering == 0 && !self.draft_is_empty();
        let shelf = !self.files.is_empty() || self.gathering > 0;
        let above = if shelf { SHELF } else { 0 };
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
                Fill
            } else {
                iced::Length::from(BOX + above)
            })
            .wrapping(text::Wrapping::WordOrGlyph)
            .padding(iced::Padding {
                top: 12. + above as f32,
                right: 14.,
                bottom: CONTROLS as f32,
                left: 14.,
            })
            .key_binding(move |key| {
                if !matches!(key.status, text_editor::Status::Focused { .. }) {
                    return None;
                }
                if key.key == keyboard::Key::Named(Named::Enter) && !key.modifiers.shift() {
                    return ready.then(|| text_editor::Binding::Custom(Msg::Send(how.clone())));
                }
                if key.modifiers.command()
                    && !key.modifiers.alt()
                    && key.key.to_latin(key.physical_key) == Some('v')
                    && clipboard::has_attachment()
                {
                    return Some(text_editor::Binding::Custom(Msg::Paste));
                }
                text_editor::Binding::from_key_press(key)
            })
            .style(|_, status| text_editor::Style {
                background: iced::color!(0x1b1c25).into(),
                border: Border::default().rounded(16).width(1).color(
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

        let mut bar = Row::new().spacing(4).align_y(Center);
        if let Some(stage) = self.dictation() {
            bar = bar.push(self.dictation_bar(stage));
        } else {
            let blocked = self.attachments_blocked();
            bar = bar.push(hint(
                glyph(
                    "clip",
                    if blocked.is_some() { MUTED } else { SOFT },
                    blocked.is_none().then_some(Msg::Attach),
                ),
                blocked.unwrap_or("Attach files, or paste them"),
                tooltip::Position::Top,
            ));
            if !self.progress.is_empty() {
                bar = bar.push(label(&self.progress, 12, LILAC)).push(space());
            } else {
                if busy && !ready {
                    bar = bar.push(label("Waiting for the active turn…", 12, SOFT));
                }
                if let Some(d) = &self.detail
                    && !new
                    && d.queued != 0
                {
                    bar = bar.push(label(format!("{} queued", d.queued), 11, SOFT));
                }
                bar = bar.push(if new {
                    self.model_button()
                } else if ready && self.online {
                    self.row()
                        .map_or_else(|| space().into(), |t| self.thread_model_button(t))
                } else {
                    space().into()
                });
            }
            let blocked = self.voice_blocked();
            bar = bar.push(hint(
                glyph(
                    "mic",
                    if blocked.is_some() { MUTED } else { SOFT },
                    blocked.is_none().then_some(Msg::Dictate),
                ),
                blocked.unwrap_or("Dictate"),
                tooltip::Position::Top,
            ));
            if busy && ready {
                if self.row().is_some_and(|t| !t.child) {
                    bar = bar.push(hint(
                        glyph(
                            "stop",
                            RED,
                            (!self.waiting).then(|| Msg::Manage(Organize::Stop(run.into()))),
                        ),
                        "Stop this turn",
                        tooltip::Position::Top,
                    ));
                }
                bar = bar.push(hint(
                    glyph(
                        "queue",
                        if available { INK } else { MUTED },
                        available.then_some(Msg::Send(Delivery::Queue(run.into()))),
                    ),
                    "Queue for after this turn",
                    tooltip::Position::Top,
                ));
            }
            bar = bar.push(Space::new().width(2)).push(hint(
                round("send", available, send, LILAC, DARK),
                if new {
                    "Start · Enter"
                } else if busy {
                    "Steer this turn · Enter"
                } else {
                    "Send · Enter"
                },
                tooltip::Position::Top,
            ));
        }
        let mut layers = iced::widget::stack![
            input,
            container(bar)
                .padding(iced::Padding {
                    top: 0.,
                    right: 7.,
                    bottom: 7.,
                    left: 7.
                })
                .align_bottom(Fill)
        ];
        if shelf {
            layers = layers.push(container(self.shelf()).padding([8, 9]));
        }
        let notice = self.notice_line(uncertain).filter(|_| new);
        column![slot(notice), layers].into()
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
        let mut extra = None;
        let unrestricted = self.launch.mode == t3::PermissionMode::FullAccess;
        if self.launch.project.is_some() || unrestricted {
            let mut options = Row::new().spacing(8).height(32).align_y(Center);
            if self.launch.project.is_some() {
                let (mark, bg, fg) = if self.launch.worktree {
                    ("check", TINT, LILAC)
                } else {
                    ("branch", TRANSPARENT, SOFT)
                };
                options = options.push(action(mark, "Worktree", Msg::Worktree, bg, fg));
            }
            if self.launch.worktree {
                options = options.push(label("Base", 12, MUTED)).push(
                    field("HEAD", &self.launch.base_ref)
                        .width(120)
                        .on_input(Msg::BaseRef),
                );
            }
            if unrestricted {
                options = options.push(icon("shield", 14, AMBER)).push(label(
                    "Unrestricted actions",
                    12,
                    AMBER,
                ));
            }
            extra = Some(options.into());
        }
        let body = column![
            head,
            Space::new().height(10),
            destinations,
            Space::new().height(10),
            slot(extra),
            self.compose(true)
        ];
        container(body)
            .padding([14, 17])
            .width(Fill)
            .height(Fill)
            .into()
    }
}
