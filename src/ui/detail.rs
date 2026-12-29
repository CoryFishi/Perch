use super::sidebar::visual;
use super::*;
use iced::widget::column;

fn patch_view(patch: &str, title: &str, index: usize) -> Column<'static, Msg> {
    let count = patch.lines().count();
    let page = index.min(count.saturating_sub(1) / 160);
    let mut controls = row![strong(title, 13, INK), space()]
        .align_y(Center)
        .spacing(5);
    if count > 160 {
        controls = controls
            .push(glyph(
                "back",
                SOFT,
                (page > 0).then(|| Msg::PatchPage(page - 1)),
            ))
            .push(label(
                format!("{} / {}", page + 1, count.div_ceil(160)),
                12,
                SOFT,
            ))
            .push(glyph(
                "next",
                SOFT,
                ((page + 1) * 160 < count).then_some(Msg::PatchPage(page + 1)),
            ));
    }
    controls = controls.push(glyph("copy", SOFT, Some(Msg::Copy(patch.to_owned()))));

    let mut lines = Column::new().width(Fill);
    for s in patch.lines().skip(page * 160).take(160) {
        let (bg, fg) = if s.starts_with("+++")
            || s.starts_with("---")
            || s.starts_with("diff --")
            || (s.starts_with("@@") || s.starts_with("Repository ·"))
        {
            (PLATE, LILAC)
        } else if s.starts_with('+') {
            (iced::color!(0x142c25), GREEN)
        } else if s.starts_with('-') {
            (ERROR, RED)
        } else {
            (PILL, SOFT)
        };
        lines = lines.push(
            fill(code(if s.is_empty() { " " } else { s }, fg), bg, 0)
                .width(Fill)
                .padding([2, 7]),
        );
    }
    column![controls, lines].width(Fill).spacing(5)
}

fn duration(seconds: i64) -> String {
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, m, _) => format!("{h}h {m}m"),
    }
}

impl App {
    pub(super) fn thread(&self) -> El<'_> {
        if self.picker == Some(Picker::Model) {
            return self.thread_model_picker();
        }
        let row = self.row();
        let title = row
            .map(|t| t.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Thread");
        let (ico, color, state) = row.map_or(("clock", MUTED, "Loading"), visual);
        let mut context = row![icon(ico, 13, color), label(state, 11, color)]
            .align_y(Center)
            .spacing(5);
        if let Some(t) = row {
            context = context
                .push(Space::new().width(2))
                .push(self.project_icon(self.list.project(&t.project), 15))
                .push(line(
                    short(self.list.project_label(&t.project), 16),
                    11,
                    SOFT,
                ))
                .push(Space::new().width(2))
                .push(self.environment_icon(13, MUTED))
                .push(line(short(self.catalog.environment.name(), 16), 11, MUTED));
            if !t.branch.is_empty() {
                context = context.push(icon("branch", 12, MUTED)).push(line(
                    short(&t.branch, 16),
                    11,
                    MUTED,
                ));
            }
        }
        let mut header = Row::new().spacing(8).align_y(Center);
        if !self.split() {
            header = header.push(glyph("back", SOFT, Some(Msg::Panel(Panel::Threads))))
        }
        header = header.push(
            container(column![line(short(title, 48), 15, INK).font(HEAVY), context].spacing(3))
                .clip(true)
                .width(Fill),
        );
        if self.online {
            header = header.push(glyph("open", MUTED, Some(Msg::Desktop)))
        }
        header = header.push(glyph(
            "dots",
            if self.tab == Tab::Manage { LILAC } else { SOFT },
            Some(Msg::Tab(if self.tab == Tab::Manage {
                Tab::Chat
            } else {
                Tab::Manage
            })),
        ));
        let mut wrap = column![header].spacing(11);
        let Some(detail) = &self.detail else {
            let (heading, desc) = if !self.online {
                ("T3 is offline", self.connection.as_str())
            } else if self.error.is_empty() {
                ("Opening thread…", self.progress.as_str())
            } else {
                ("Thread unavailable", "Refresh to try again.")
            };
            let footer = (!self.online || !self.error.is_empty())
                .then(|| action("reset", "Open thread", Msg::Refresh, PLATE, LILAC));
            return container(wrap.push(empty("chat", heading, desc, footer)))
                .padding([14, 17])
                .height(Fill)
                .into();
        };
        let mut tabs = Row::new().spacing(5);
        let tab = |kind, name: &str, c: Color| {
            chip(
                name,
                Msg::Tab(kind),
                if self.tab == kind {
                    if c == AMBER { WARN } else { TINT }
                } else {
                    TRANSPARENT
                },
                if self.tab == kind || c == AMBER {
                    c
                } else {
                    SOFT
                },
            )
        };
        tabs = tabs.push(tab(Tab::Chat, "Chat", LILAC));
        if let Some(request) = self.request() {
            tabs = tabs.push(tab(
                Tab::Review,
                if request.kind == "user_input" {
                    "Question"
                } else {
                    "Review"
                },
                if request.kind == "user_input" {
                    LILAC
                } else {
                    AMBER
                },
            ))
        }
        let changes = if detail.files.is_empty() {
            "Changes".to_string()
        } else {
            format!("Changes  {}", detail.files.len())
        };
        tabs = tabs
            .push(tab(Tab::Changes, &changes, LILAC))
            .push(space())
            .push(tab(Tab::Manage, "Manage", LILAC));
        wrap = wrap.push(tabs).push(rule());
        let body = match self.tab {
            Tab::Review if self.request().is_some() => self.review_panel(detail),
            Tab::Changes => self.changes(detail),
            Tab::Manage => self.manage(detail),
            _ => self.chat(detail),
        };
        container(wrap.push(body).height(Fill))
            .height(Fill)
            .width(Fill)
            .padding([14, 17])
            .into()
    }
    /// `ends` marks the last message of a turn.
    fn message<'a>(&self, m: &'a t3::Chat, ends: bool) -> El<'a> {
        let body = markdown::document(&m.body, self.unwrapped);
        let copy = || {
            btn(
                container(icon("copy", 14, MUTED)).center(24),
                Some(Msg::Copy(m.text.clone())),
                TRANSPARENT,
            )
            .padding(0)
        };
        let mut footer = row![].align_y(Center).spacing(4);
        if let Some(time) = chrono::DateTime::from_timestamp_millis(m.time).filter(|_| m.time > 0) {
            let time = time.with_timezone(&chrono::Local).format("%-I:%M %p");
            footer = footer.push(label(time.to_string(), 11, MUTED));
        }
        if m.who == "user" {
            let mut content = Column::new().spacing(7);
            if !m.text.trim().is_empty() {
                content = content.push(body);
            }
            for (name, picture) in &m.files {
                let mark = if *picture { "image" } else { "clip" };
                content = content.push(
                    row![icon(mark, 14, LILAC), label(name, 12, SOFT)]
                        .spacing(6)
                        .align_y(Center),
                );
            }
            let bubble = fill(content, iced::color!(0x23202f), 12).padding([9, 13]);
            return column![bubble, footer.push(copy())]
                .align_x(iced::Right)
                .width(Fill)
                .padding(iced::Padding::ZERO.left(48))
                .into();
        }
        let mut col = Column::new().width(Fill).spacing(6);
        if m.worked > 0 {
            col = col
                .push(label(
                    format!("Worked for {}", duration(m.worked)),
                    12,
                    MUTED,
                ))
                .push(rule())
                .push(gap(2));
        }
        if m.who != "assistant" {
            col = col.push(strong(&m.who, 12, SOFT));
        }
        if ends && !m.streaming {
            col.push(body)
                .push(row![copy(), footer].align_y(Center).spacing(2))
                .into()
        } else {
            // Progress notes would fill the panel with buttons.
            let corner = container(fill(copy(), PLATE, 8)).align_right(Fill);
            iced::widget::hover(col.push(body), corner)
        }
    }
    fn chat<'a>(&'a self, d: &'a t3::Detail) -> El<'a> {
        let mut chat = Column::new().width(Fill).spacing(12);
        if d.has_more {
            chat = chat.push(label(
                "Recent messages  ·  Open T3 for the full history",
                11,
                MUTED,
            ))
        }
        for (i, m) in d.messages.iter().enumerate() {
            let next = d.messages.get(i + 1);
            chat = chat.push(self.message(m, next.is_none_or(|n| n.who == "user")))
        }
        if d.messages.is_empty() && d.activity.is_empty() {
            chat = chat.push(label("No messages yet.", 13, SOFT))
        }
        if let Some(t) = self.row() {
            if !t.error.is_empty() && t.state() == "failed" {
                chat = chat.push(label(&t.error, 13, RED))
            }
            if t.busy() && !d.activity.is_empty() {
                chat = chat.push(
                    row![icon("pulse", 15, GREEN), label(&d.activity, 12, SOFT)]
                        .align_y(Center)
                        .spacing(8),
                )
            }
            if !t.request.is_empty() && d.requests.is_empty() {
                let desc = if t.waiting_on_user {
                    "This task needs a step in T3, such as signing in."
                } else {
                    "T3 has a pending request without a review card here."
                };
                chat = chat.push(
                    fill(
                        column![
                            label(desc, 13, AMBER),
                            action("open", "Open T3", Msg::Desktop, PLATE, INK)
                        ]
                        .spacing(8),
                        WARN,
                        8,
                    )
                    .padding(10)
                    .width(Fill),
                );
            }
            if self.list.child_waiting(&t.id) {
                chat = chat.push(action(
                    "branch",
                    "View child requests",
                    Msg::Tab(Tab::Manage),
                    WARN,
                    AMBER,
                ))
            }
        }
        let mut result =
            column![scroll(container(chat).padding([0, 6]), "chat").anchor_bottom()].spacing(10);
        if self.editable() {
            result = result.push(self.compose(false))
        } else if self.row().is_some_and(|t| t.settled && !t.child) {
            result = result.push(action(
                "reset",
                "Reopen thread",
                Msg::Manage(Organize::Reopen),
                TINT,
                LILAC,
            ))
        } else {
            result = result.push(label(
                "Read only  ·  Continue in the parent thread or T3.",
                12,
                MUTED,
            ))
        }
        result.height(Fill).into()
    }
    fn review_panel(&self, d: &t3::Detail) -> El<'_> {
        let r = self.request().expect("review tab");
        let ticket = self.review.epoch;
        let ready = self.review_allowed();
        let mut body = Column::new().width(Fill).spacing(11);
        if d.requests.len() > 1 {
            let i = self.review.index;
            body = body.push(
                row![
                    glyph("back", SOFT, (i > 0).then(|| Msg::Request(i - 1))),
                    strong(
                        format!("Request {} of {}", i + 1, d.requests.len()),
                        12,
                        SOFT
                    ),
                    glyph(
                        "next",
                        SOFT,
                        (i + 1 < d.requests.len()).then_some(Msg::Request(i + 1))
                    )
                ]
                .align_y(Center)
                .spacing(4),
            )
        }
        if r.kind == "user_input" {
            for q in &r.questions {
                let mut head = Row::new().spacing(6).align_y(Center);
                head = head.push(icon("question", 16, LILAC)).push(strong(
                    if q.header.is_empty() {
                        "Question"
                    } else {
                        &q.header
                    },
                    12,
                    LILAC,
                ));
                if q.multi {
                    head = head.push(label(format!("Select at least {}", q.minimum), 11, MUTED))
                }
                if !q.required {
                    head = head.push(label("Optional", 11, MUTED))
                }
                body = body.push(head).push(strong(&q.title, 15, INK));
                let picks = self.review.picks.get(&q.id);
                for choice in &q.options {
                    let selected = picks.is_some_and(|p| p.contains(&choice.value));
                    let color = if selected { LILAC } else { SOFT };
                    let mut block = column![strong(&choice.label, 13, INK)].spacing(3);
                    if !choice.description.is_empty() {
                        block = block.push(label(&choice.description, 12, SOFT))
                    }
                    if !choice.preview.is_empty() {
                        block = block.push(code(&choice.preview, MUTED))
                    }
                    let choose =
                        ready.then(|| Msg::Select(ticket, q.id.clone(), choice.value.clone()));
                    body = body.push(
                        btn(
                            row![
                                icon(if selected { "done" } else { "circle" }, 16, color),
                                block.width(Fill)
                            ]
                            .spacing(9),
                            choose,
                            if selected { TINT } else { PLATE },
                        )
                        .padding([10, 12])
                        .width(Fill),
                    );
                }
                if q.custom && ready {
                    let id = q.id.clone();
                    let current = self.review.custom.get(&id).map_or("", |s| s.as_str());
                    body = body.push(
                        field(
                            if q.options.is_empty() {
                                "Your answer"
                            } else {
                                "Write your own answer"
                            },
                            current,
                        )
                        .on_input(move |s| Msg::Custom(ticket, id.clone(), s)),
                    )
                }
            }
            if ready {
                let mut actions = row![
                    action("send", "Send answers", Msg::Answer(ticket), LILAC, DARK),
                    space()
                ]
                .align_y(Center);
                if r.dismissible {
                    actions = actions.push(chip("Dismiss", Msg::Dismiss(ticket), PLATE, SOFT))
                }
                body = body.push(actions);
            }
        } else {
            let kind = if r.app_name.is_empty() {
                "Permission requested".into()
            } else {
                format!("Permission for {}", r.app_name)
            };
            body = body.push(
                row![icon("shield", 17, AMBER), strong(kind, 14, AMBER)]
                    .align_y(Center)
                    .spacing(7),
            );
            if !r.reason.is_empty() {
                body = body.push(label(&r.reason, 14, INK))
            }
            if !r.extra.is_empty() {
                body = body.push(fill(code(&r.extra, AMBER), WARN, 9).padding(11).width(Fill))
            }
            if !r.prompt.is_empty() {
                body = body.push(fill(code(&r.prompt, INK), PILL, 10).padding(13).width(Fill))
            }
            let cwd = if r.cwd.is_empty() {
                self.row()
                    .and_then(|t| self.list.project(&t.project))
                    .map_or("", |p| p.root.as_str())
            } else {
                &r.cwd
            };
            if !cwd.is_empty() {
                body = body.push(
                    row![icon("folder", 14, MUTED), label(cwd, 12, SOFT)]
                        .align_y(Center)
                        .spacing(7),
                )
            }
            if r.kind == "file-change" && r.active {
                if let Some(edit) = &r.edit
                    && !edit.diff.is_empty()
                {
                    body = body.push(patch_view(
                        &edit.diff,
                        "Proposed edit",
                        self.review.edit_page,
                    ))
                } else {
                    body = body.push(label(
                        "T3 supplied the file request without patch text.",
                        12,
                        AMBER,
                    ));
                }
            }
            if ready {
                if let Some(selected) = &self.review.confirm
                    && let Some(choice) = r.options.iter().find(|c| &c.id == selected)
                {
                    let scope = match choice.scope.as_str() {
                        "project" => {
                            "Future matching requests in this project can run without asking."
                        }
                        "session" => {
                            "Future matching requests in this session can run without asking."
                        }
                        _ if choice.id == "acceptForSession" => "Applies to this session.",
                        _ if choice.scope.is_empty() => "Send this decision to T3?",
                        s => s,
                    };
                    let mut note =
                        column![strong(&choice.label, 15, AMBER), label(scope, 13, INK)].spacing(7);
                    if !choice.warning.is_empty() {
                        note = note.push(label(&choice.warning, 13, AMBER))
                    }
                    body = body.push(fill(note, WARN, 10).padding(12).width(Fill));
                    if choice.id == "decline" && r.supports_feedback {
                        body = body.push(
                            field("Why are you declining? (optional)", &self.review.feedback)
                                .on_input(move |s| Msg::Feedback(ticket, s)),
                        );
                    }
                    body = body.push(
                        row![
                            chip("Go back", Msg::Cancel, PLATE, INK),
                            space(),
                            chip("Confirm decision", Msg::Confirm(ticket), AMBER, DARK)
                        ]
                        .align_y(Center),
                    );
                } else {
                    for choice in &r.options {
                        let fg = match choice.id.as_str() {
                            "accept" => LILAC,
                            "decline" | "cancel" => RED,
                            _ => INK,
                        };
                        let mut label_col = column![strong(&choice.label, 13, fg)]
                            .width(Fill)
                            .spacing(4);
                        if !choice.warning.is_empty() {
                            label_col = label_col.push(label(&choice.warning, 12, AMBER))
                        }
                        let mut row = row![label_col].align_y(Center).spacing(7);
                        if !choice.scope.is_empty() {
                            row = row.push(label(&choice.scope, 11, SOFT))
                        }
                        body = body.push(
                            btn(
                                row.push(icon("next", 15, MUTED)),
                                Some(Msg::Choose(ticket, choice.id.clone())),
                                if choice.id == "accept" { TINT } else { PLATE },
                            )
                            .padding([9, 12])
                            .width(Fill),
                        )
                    }
                }
            }
        }
        if !ready {
            if self.waiting {
                body = body.push(label("Sending response…", 13, LILAC))
            } else {
                body = body
                    .push(label(
                        if r.warning.is_empty() {
                            "Complete this request directly in T3."
                        } else {
                            &r.warning
                        },
                        13,
                        AMBER,
                    ))
                    .push(action("open", "Open T3", Msg::Desktop, PLATE, INK))
            }
        }
        scroll(container(body).padding([2, 6]), "review").into()
    }
    fn manage(&self, d: &t3::Detail) -> El<'_> {
        let Some(t) = self.row() else {
            return empty(
                "inbox",
                "Thread unavailable",
                "Refresh the list to continue.",
                None,
            );
        };
        let mut body = Column::new().spacing(8).width(Fill);
        body = body.push(strong(&t.title, 15, INK));
        if !d.cwd.is_empty() {
            body = body.push(label(&d.cwd, 12, MUTED))
        }
        if !t.model.is_empty() {
            body = body.push(self.model_identity(&t.provider, &t.model))
        }
        if self.waiting {
            body = body.push(label(&self.progress, 12, LILAC))
        }
        if !t.child && !t.detached && self.online && !self.waiting {
            let item = |name: &str, title: &str, op: Organize, fg: Color| {
                btn(
                    row![
                        icon(name, 16, fg),
                        strong(title, 13, fg),
                        space(),
                        icon("next", 14, MUTED)
                    ]
                    .align_y(Center)
                    .spacing(10),
                    Some(Msg::Manage(op)),
                    PLATE,
                )
                .padding([10, 12])
                .width(Fill)
            };
            if t.pinned {
                body = body.push(item("pin", "Unpin thread", Organize::Unpin, INK))
            } else {
                body = body.push(item("pin", "Pin thread", Organize::Pin, INK))
            }
            if t.settled {
                body = body.push(item("reset", "Reopen thread", Organize::Reopen, LILAC))
            } else {
                let now = chrono::Utc::now().timestamp_millis();
                if self.list.snoozed(t, now) {
                    body = body.push(item("bell", "Wake now", Organize::Wake, LILAC))
                } else if (t.request.is_empty() || t.request_kind == "user_input")
                    && !t.guest
                    && !t.queued_start(now)
                    && !self.list.child_waiting(&t.id)
                    && d.queued == 0
                {
                    body = body.push(
                        row![
                            icon("clock", 15, MUTED),
                            label("Snooze", 12, SOFT),
                            space(),
                            chip(
                                "1 hour",
                                Msg::Manage(Organize::Snooze(now + 3_600_000)),
                                PLATE,
                                INK
                            ),
                            chip(
                                "4 hours",
                                Msg::Manage(Organize::Snooze(now + 14_400_000)),
                                PLATE,
                                INK
                            ),
                            chip(
                                "1 day",
                                Msg::Manage(Organize::Snooze(now + 86_400_000)),
                                PLATE,
                                INK
                            )
                        ]
                        .align_y(Center)
                        .spacing(7),
                    );
                }
                if !t.active_run.is_empty() {
                    body = body.push(item(
                        "stop",
                        "Stop active turn",
                        Organize::Stop(t.active_run.clone()),
                        RED,
                    ))
                } else if !t.busy() {
                    body = body.push(item("done", "Settle thread", Organize::Settle, INK))
                }
            }
        }
        if !t.parent.is_empty() {
            body = body.push(action(
                "back",
                "Parent thread",
                Msg::Open(t.parent.clone()),
                TINT,
                LILAC,
            ))
        }
        if let Some(children) = self.list.children.get(&t.id) {
            body = body.push(subheading("Child threads"));
            for id in children {
                let c = &self.list.threads[id];
                let (ico, color, state) = visual(c);
                body = body.push(
                    btn(
                        row![
                            icon(ico, 16, color),
                            label(&c.title, 13, INK).width(Fill),
                            label(state, 11, color)
                        ]
                        .align_y(Center)
                        .spacing(8),
                        Some(Msg::Open(c.id.clone())),
                        PLATE,
                    )
                    .width(Fill)
                    .padding(10),
                )
            }
        }
        scroll(container(body).padding([3, 6]), "manage").into()
    }
    fn changes(&self, d: &t3::Detail) -> El<'_> {
        let mut files = Column::new().spacing(5).width(Fill);
        if !d.files.is_empty() {
            files = files.push(strong(
                format!(
                    "{} changed file{}",
                    d.files.len(),
                    if d.files.len() == 1 { "" } else { "s" }
                ),
                13,
                INK,
            ));
            for name in d.files.iter().take(20) {
                files = files.push(row![icon("file", 13, SOFT), label(name, 12, LILAC)].spacing(6))
            }
            if d.files.len() > 20 {
                files = files.push(label("Further files appear in the diff.", 12, MUTED))
            }
        }
        if let Some(patch) = &self.patch
            && !patch.trim().is_empty()
        {
            files = files.push(patch_view(patch, "Thread diff", self.patch_page))
        } else if d.last_turn == 0 || self.patch.is_some() {
            files = files.push(label("No saved patch for this thread yet.", 13, MUTED))
        } else if self.patch_error.is_empty() {
            files = files.push(label("Loading diff…", 13, SOFT))
        } else {
            files = files.push(label(&self.patch_error, 13, AMBER)).push(chip(
                "Retry",
                Msg::Tab(Tab::Changes),
                PLATE,
                SOFT,
            ))
        }
        scroll(container(files).padding([0, 6]), "changes").into()
    }
}
