use super::*;
use crate::app::ModelScope;
use iced::widget::{column, tooltip};
use t3::PermissionMode;

pub(super) fn hint(
    content: impl Into<El<'static>>,
    message: &str,
    position: tooltip::Position,
) -> El<'static> {
    tooltip(content, label(message, 12, INK), position)
        .delay(std::time::Duration::from_millis(350))
        .gap(5)
        .padding(8)
        .snap_within_viewport(true)
        .style(|_| style(LINE, 7))
        .into()
}

fn permissions(selected: PermissionMode) -> El<'static> {
    use PermissionMode::*;
    let mut choices = Row::new().spacing(2).align_y(Center);
    for (mode, title, width, description) in [
        (
            ApprovalRequired,
            "Ask first",
            78,
            "Ask before protected actions.",
        ),
        (
            AutoAcceptEdits,
            "Accept edits",
            98,
            "Allow file edits automatically.",
        ),
        (
            Auto,
            "Auto",
            64,
            "Use the provider’s automatic approval policy.",
        ),
        (
            FullAccess,
            "Full access",
            92,
            "Allow unrestricted actions where supported.",
        ),
    ] {
        let active = mode == selected;
        let (fg, bg) = if !active {
            (SOFT, TRANSPARENT)
        } else if mode == FullAccess {
            (AMBER, WARN)
        } else {
            (LILAC, TINT)
        };
        let mut item = Row::new().spacing(4).align_y(Center);
        if active {
            item = item.push(icon("check", 13, fg));
        }
        let item = item.push(line(title, 12, fg).font(HEAVY));
        let button =
            btn(container(item).center_x(width), Some(Msg::Mode(mode)), bg).padding([7, 0]);
        choices = choices.push(hint(button, description, tooltip::Position::Top));
    }
    row![
        icon("shield", 15, SOFT),
        strong("Permissions", 12, SOFT),
        space(),
        fill(choices, PLATE, 9).padding(3)
    ]
    .spacing(6)
    .align_y(Center)
    .into()
}

fn profile_badge(profile: &t3::Profile) -> El<'static> {
    let bg = profile.accent.map_or(LILAC, |c| {
        Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
    });
    let [r, g, b, _] = bg.into_linear();
    let brightness = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let fg = if brightness > 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    };
    let text = strong(&profile.initials, 11, fg).wrapping(text::Wrapping::None);
    fill(text, bg, 5)
        .center_x(27)
        .center_y(18)
        .clip(true)
        .into()
}

impl App {
    fn model_name<'a>(&'a self, provider: &str, slug: &'a str) -> &'a str {
        self.model_catalog()
            .model(provider, slug)
            .map_or(slug, |m| &m.name)
    }

    pub(super) fn model_identity(&self, provider: &str, slug: &str) -> El<'static> {
        let name = self.model_name(provider, slug);
        let mut identity = Row::new().align_y(Center).spacing(7);
        if let Some(profile) = self.model_catalog().profile(provider) {
            identity = identity
                .push(profile_badge(profile))
                .push(line(short(&profile.name, 25), 12, SOFT).font(HEAVY));
        } else if !provider.is_empty() {
            identity = identity.push(line("Unavailable profile", 12, AMBER));
        }
        if !name.is_empty() {
            identity = identity.push(line(short(name, 32), 12, MUTED));
        }
        container(identity).clip(true).width(Fill).into()
    }

    pub(super) fn model_button(&self) -> El<'static> {
        let selection = self.selection();
        let id = t3::text(&selection["instanceId"]);
        let slug = t3::text(&selection["model"]);
        let profile = self.model_catalog().profile(id);
        let mark = profile.map_or_else(|| icon("bolt", 17, LILAC), profile_badge);
        let name = if let Some(saved) = &self.launch.deferred_model {
            saved.model()
        } else if slug.is_empty() && self.remote_draft() {
            "Machine default"
        } else if slug.is_empty() {
            "Choose a model"
        } else {
            self.model_name(id, slug)
        };
        let fallback = if self.launch.deferred_model.is_some() {
            "Last used · Waiting for T3"
        } else if id.is_empty() && self.remote_draft() {
            self.model_catalog().environment.name()
        } else if id.is_empty() {
            "T3 default"
        } else {
            "Unavailable profile"
        };
        let provider = profile.map_or(fallback, |p| p.name.as_str());
        let info = column![
            line(short(name, 37), 13, INK).font(HEAVY),
            line(
                short(provider, 40),
                12,
                if profile.is_none() && !id.is_empty() {
                    AMBER
                } else {
                    SOFT
                }
            )
        ]
        .spacing(1);
        let button = btn(
            row![
                mark,
                container(info).clip(true).width(Fill),
                icon("chevron", 13, SOFT)
            ]
            .align_y(Center)
            .spacing(9),
            Some(Msg::Picker(Some(Picker::Model))),
            PLATE,
        )
        .width(Fill)
        .padding([7, 11]);
        hint(
            button,
            "Choose a model, reasoning level and permissions",
            tooltip::Position::Top,
        )
    }

    fn profile_option(
        &self,
        scope: ModelScope,
        mark: El<'static>,
        title: &str,
        available: bool,
    ) -> El<'static> {
        let active = self.model_scope == scope && self.filter.trim().is_empty();
        if !self.wide_model_picker() {
            let button = btn(
                container(mark).center_x(Fill),
                Some(Msg::Profile(scope)),
                if active { TINT } else { TRANSPARENT },
            )
            .width(Fill)
            .padding([9, 5]);
            let name = if available {
                title.into()
            } else {
                format!("{title} · Unavailable")
            };
            return hint(button, &name, tooltip::Position::Right);
        }
        let color = if active { LILAC } else { INK };
        let mut name = column![strong(title, 12, color)].width(Fill);
        if !available {
            name = name.push(label("Unavailable", 11, AMBER));
        }
        btn(
            row![mark, name].align_y(Center).spacing(8),
            Some(Msg::Profile(scope)),
            if active { TINT } else { TRANSPARENT },
        )
        .width(Fill)
        .padding([9, 8])
        .into()
    }

    fn profile_list(&self) -> El<'static> {
        let mut choices = column![
            self.profile_option(
                ModelScope::All,
                container(icon("layers", 16, SOFT)).center_x(27).into(),
                "All profiles",
                true
            ),
            self.profile_option(
                ModelScope::Favorites,
                container(icon("star", 15, AMBER)).center_x(27).into(),
                "Favorites",
                true
            ),
            gap(2),
            rule(),
            gap(2)
        ]
        .spacing(3);
        for profile in &self.model_catalog().profiles {
            choices = choices.push(self.profile_option(
                ModelScope::Profile(profile.id.clone()),
                profile_badge(profile),
                &profile.name,
                profile.available,
            ));
        }
        let (heading, width) = if self.wide_model_picker() {
            ("Provider profiles", 172)
        } else {
            ("Profiles", 53)
        };
        column![subheading(heading), scroll(choices, "profiles")]
            .spacing(7)
            .width(width)
            .into()
    }

    fn model_results(&self) -> El<'static> {
        let selection = self.selection();
        let mut choices = Column::new().spacing(3);
        let searching = !self.filter.trim().is_empty();
        let single = matches!(self.model_scope, ModelScope::Profile(_)) && !searching;
        let models = self.visible_models();
        let count = models.len();
        for (profile, model) in models {
            let on = selection["instanceId"] == profile.id && selection["model"] == model.slug;
            let mut info = column![strong(&model.name, 13, if on { LILAC } else { INK })]
                .width(Fill)
                .spacing(2);
            if !single || !self.wide_model_picker() {
                info = info.push(label(&profile.name, 11, SOFT));
            }
            let mut item = row![profile_badge(profile), info]
                .align_y(Center)
                .spacing(8);
            if model.favorite {
                item = item.push(icon("star", 13, AMBER));
            }
            if on {
                item = item.push(icon("check", 15, LILAC));
            }
            choices = choices.push(
                btn(
                    item,
                    Some(Msg::Model(Some((profile.id.clone(), model.slug.clone())))),
                    if on { TINT } else { TRANSPARENT },
                )
                .padding([9, 9])
                .width(Fill),
            );
        }
        if count == 0 {
            let message = if searching {
                "No matching profiles or models."
            } else if self.model_scope == ModelScope::Favorites {
                "Star a model in T3 to see it here."
            } else if !self.online {
                "Model choices refresh when T3 reconnects."
            } else {
                "No visible models. Check your provider settings in T3."
            };
            choices = choices.push(container(label(message, 13, SOFT)).padding(9));
        }
        let heading = row![
            subheading(if searching {
                "Search results"
            } else {
                "Models"
            }),
            space(),
            label(count.to_string(), 12, MUTED)
        ]
        .align_y(Center);
        column![heading, scroll(choices, "chooser")]
            .spacing(7)
            .width(Fill)
            .into()
    }

    fn default_model_button(&self) -> El<'static> {
        let automatic = self.launch.selection.is_none() && self.launch.deferred_model.is_none();
        let mut reset = row![strong(
            "T3 default",
            12,
            if automatic { LILAC } else { SOFT }
        )]
        .align_y(Center)
        .spacing(7);
        let default = &self.model_catalog().default;
        let id = t3::text(&default["instanceId"]);
        let slug = t3::text(&default["model"]);
        if self.wide_model_picker() && !slug.is_empty() {
            if let Some(profile) = self.model_catalog().profile(id) {
                reset = reset.push(profile_badge(profile));
            }
            reset = reset.push(
                container(line(short(self.model_name(id, slug), 22), 12, SOFT))
                    .max_width(145)
                    .clip(true),
            );
        }
        if automatic {
            reset = reset.push(icon("check", 14, LILAC));
        }
        hint(
            btn(
                reset,
                Some(Msg::Model(None)),
                if automatic { TINT } else { PLATE },
            )
            .padding([6, 10]),
            "Use T3’s default model and reasoning. Permissions stay the same.",
            tooltip::Position::Bottom,
        )
    }

    pub(super) fn model_picker(&self) -> El<'_> {
        let controls = row![
            self.default_model_button(),
            chip("Done", Msg::Picker(None), LILAC, DARK)
        ]
        .align_y(Center)
        .spacing(9);
        let search = field("Search all profiles and models", &self.filter)
            .on_input(Msg::Filter)
            .id("filter");
        let columns = row![
            self.profile_list(),
            fill(Space::new(), LINE, 0).width(1).height(Fill),
            self.model_results(),
            fill(Space::new(), LINE, 0).width(1).height(Fill),
            container(self.effort_levels(true)).height(Fill).width(153)
        ]
        .spacing(if self.wide_model_picker() { 11 } else { 8 })
        .height(Fill);
        let mut panel = column![
            header("Choose a model", Msg::Picker(None), Some(controls.into())),
            search
        ]
        .spacing(12);
        if !self.online {
            panel = panel.push(label(
                "T3 is offline. Choices refresh when you reconnect.",
                12,
                AMBER,
            ));
        }
        let access = if self.remote_draft() {
            row![
                icon("shield", 15, SOFT),
                strong("Ask first", 12, LILAC),
                label(
                    "T3 requires approval for protected actions on this machine.",
                    12,
                    SOFT
                )
            ]
            .align_y(Center)
            .spacing(8)
            .into()
        } else {
            permissions(self.launch.mode)
        };
        let panel = panel.push(columns).push(access);
        container(panel).width(Fill).height(Fill).padding(16).into()
    }

    pub(super) fn thread_model_button(&self, thread: &t3::Thread) -> El<'static> {
        if self.effort_state().is_none() {
            return self.model_identity(&thread.provider, &thread.model);
        }
        let identity = if thread.busy() {
            let mut info = Row::new().spacing(7).align_y(Center);
            if let Some(profile) = self.model_catalog().profile(&thread.provider) {
                info = info.push(profile_badge(profile));
            }
            let name = self.model_name(&thread.provider, &thread.model);
            container(info.push(line(short(name, 22), 12, INK)))
                .width(Fill)
                .clip(true)
                .into()
        } else {
            self.model_identity(&thread.provider, &thread.model)
        };
        let button = btn(
            row![identity, icon("chevron", 13, SOFT)]
                .align_y(Center)
                .spacing(6),
            Some(Msg::Picker(Some(Picker::Model))),
            PLATE,
        )
        .padding([7, 10])
        .width(Fill);
        let help = if thread.busy() {
            "Choose reasoning for the next queued message"
        } else {
            "Choose reasoning for the next message"
        };
        hint(button, help, tooltip::Position::Top)
    }

    fn effort_levels(&self, docked: bool) -> El<'static> {
        if docked && !self.selected_model_visible() {
            return column![
                subheading("Reasoning"),
                label("Choose a model to see its effort levels.", 12, SOFT)
            ]
            .spacing(12)
            .into();
        }
        let Some(state) = self.effort_state() else {
            return column![
                subheading("Reasoning"),
                label("This model has no effort levels.", 12, SOFT)
            ]
            .spacing(12)
            .into();
        };
        let mut top = Column::new().spacing(if docked { 7 } else { 12 });
        if docked {
            top = top.push(subheading(&state.control.label));
            let mut model = Row::new().align_y(Center).spacing(6);
            if let Some(profile) = self.model_catalog().profile(&state.model.provider) {
                model = model.push(profile_badge(profile));
            }
            top = top.push(
                model.push(
                    container(line(short(&state.model.name, 18), 12, SOFT))
                        .width(Fill)
                        .clip(true),
                ),
            );
        } else {
            top = top.push(self.model_identity(&state.model.provider, &state.model.slug));
            if self.panel == Panel::Thread && self.row().is_some_and(|r| r.busy()) {
                top = top.push(label(
                    "Applies to the next queued message. Steering keeps the running turn’s effort.",
                    12,
                    SOFT,
                ));
            }
            top = top.push(rule()).push(subheading(&state.control.label));
        }
        if state.locked {
            top = top.push(label(
                "Your prompt sets Ultrathink. Remove that word to choose a level here.",
                12,
                AMBER,
            ));
        }
        let mut levels = Column::new().spacing(2);
        for level in &state.control.levels {
            let active = !state.locked && state.level == Some(level);
            let color = if state.locked {
                MUTED
            } else if active {
                LILAC
            } else {
                INK
            };
            let mut item =
                row![strong(&level.label, if docked { 12 } else { 14 }, color).width(Fill)]
                    .align_y(Center)
                    .spacing(5);
            if level.is_default {
                item = item.push(label("Default", 11, if active { LILAC } else { MUTED }));
            }
            if active {
                item = item.push(icon("check", 14, LILAC));
            }
            let choose =
                (!state.locked).then(|| Msg::Effort(state.control.choice(state.model, level)));
            levels = levels.push(
                btn(item, choose, if active { TINT } else { TRANSPARENT })
                    .width(Fill)
                    .padding(if docked { [7, 8] } else { [10, 12] }),
            );
        }
        top.push(scroll(levels, "levels"))
            .height(Fill)
            .width(Fill)
            .into()
    }

    pub(super) fn thread_model_picker(&self) -> El<'static> {
        container(
            column![
                header("Model settings", Msg::Picker(None), None),
                self.effort_levels(false)
            ]
            .spacing(12),
        )
        .padding(16)
        .width(Fill)
        .height(Fill)
        .into()
    }
}
