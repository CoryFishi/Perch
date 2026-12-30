use super::composer::option;
use super::*;
use crate::settings::{Aloud, Pace};
use iced::widget::column;

pub(super) fn track_slider<'a, T>(
    range: std::ops::RangeInclusive<T>,
    value: T,
    change: impl Fn(T) -> Msg + 'a,
) -> slider::Slider<'a, T, Msg>
where
    T: Copy + From<u8> + PartialOrd + Into<f64> + 'a,
{
    slider(range, value, change).height(24).style(|_, status| {
        let active = matches!(status, slider::Status::Dragged);
        slider::Style {
            rail: slider::Rail {
                backgrounds: (LILAC.into(), LINE.into()),
                width: 5.,
                border: Border::default().rounded(4),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle {
                    radius: if active { 7. } else { 6. },
                },
                background: INK.into(),
                border_width: 0.,
                border_color: TRANSPARENT,
            },
        }
    })
}

pub(super) fn volume<'a>(name: &str, level: u8, cmd: impl Fn(u8) -> Command + 'a) -> El<'a> {
    let control = track_slider(0..=100, level, move |value| Msg::Sound(cmd(value)));
    row![
        container(line(short(name, 20), 13, INK))
            .clip(true)
            .width(135),
        control,
        label(format!("{level}%"), 12, SOFT)
            .width(40)
            .align_x(iced::Right)
    ]
    .spacing(10)
    .align_y(Center)
    .padding([3, 5])
    .into()
}
impl App {
    pub(super) fn mixer(&self) -> El<'_> {
        let data = &self.audio;
        let settings = action(
            "open",
            "Windows Sound",
            Msg::Sound(Command::OpenSoundSettings),
            PLATE,
            SOFT,
        );
        if self.picker == Some(Picker::Output) {
            let mut list = Column::new().spacing(5);
            for out in &data.outputs {
                list = list.push(option(
                    &out.name,
                    if out.selected { "Default output" } else { "" },
                    out.selected,
                    Msg::Sound(Command::SelectOutput(out.id.clone())),
                ))
            }
            let options=column![header("Output device",Msg::Picker(None),Some(settings)),label("Changes the Windows default. Apps with a fixed output may stay on their current device.",12,SOFT),scroll(list,"devices")].spacing(13);
            return container(options)
                .height(Fill)
                .width(Fill)
                .padding(17)
                .into();
        }
        let head = header("Sound", Msg::Close, Some(settings));
        let selected = data.outputs.iter().find(|o| o.selected);
        let icon_name = if selected.is_some_and(|o| o.name.to_lowercase().contains("head")) {
            "headphones"
        } else {
            "speaker"
        };
        let selector = btn(
            row![
                icon(icon_name, 20, LILAC),
                column![
                    label("Output", 11, MUTED),
                    strong(selected.map_or("No default device", |o| &o.name), 13, INK)
                ]
                .spacing(3)
                .width(Fill),
                icon("chevron", 16, SOFT)
            ]
            .spacing(12)
            .align_y(Center),
            (!data.outputs.is_empty()).then_some(Msg::Picker(Some(Picker::Output))),
            PLATE,
        )
        .padding([10, 13])
        .width(Fill);
        let mut body = column![head, selector].spacing(11);
        if let (Some(level), Some(id)) = (data.master, &data.output_id) {
            body = body.push(volume("Master volume", level, |level| Command::SetMaster {
                id: id.clone(),
                level,
            }))
        }
        let (name, icon_name, fg) = match data.mic_muted {
            Some(true) => ("Muted", "off", RED),
            Some(false) => ("On", "mic", GREEN),
            None => ("Unavailable", "mic", MUTED),
        };
        let mut mic = row![
            icon(icon_name, 18, fg),
            strong("Windows default mic", 13, INK),
            space(),
            strong(name, 13, fg)
        ]
        .spacing(10)
        .align_y(Center);
        let toggle = data.toggle_mic().map(Msg::Sound);
        if toggle.is_some() {
            let on = data.mic_muted == Some(false);
            let knob = fill(Space::new(), if on { DARK } else { SOFT }, 6)
                .width(12)
                .height(12);
            mic = mic.push(
                fill(knob, if on { GREEN } else { LINE }, 9)
                    .padding(3)
                    .width(32)
                    .align_x(if on { iced::Right } else { iced::Left }),
            );
        }
        body = body
            .push(btn(mic, toggle, PLATE).padding([10, 13]).width(Fill))
            .push(rule());
        body = body.push(row![
            subheading("App volume"),
            space(),
            label(format!("{} sessions", data.apps.len()), 11, MUTED)
        ]);
        let mut apps = Column::new().spacing(5);
        for app in &data.apps {
            apps = apps.push(volume(&app.name, app.level, move |v| {
                Command::SetApp(app.id.clone(), v)
            }))
        }
        if data.apps.is_empty() {
            apps = apps.push(label("No app sessions on this output.", 13, MUTED))
        }
        body = body.push(scroll(apps, "apps"));
        container(body)
            .padding([15, 18])
            .width(Fill)
            .height(Fill)
            .into()
    }
    fn speaker_picker(&self) -> El<'_> {
        let talk = &self.talk;
        let chosen = &self.settings.speaker;
        let choice = |id: &str, name: &str, detail: &str| {
            option(name, detail, chosen == id, Msg::Speaker(id.into()))
        };
        let mut list = column![subheading("Natural")].spacing(6);
        if let Some(fetching) = &talk.download {
            let name = speech::natural(&fetching.voice).unwrap_or_default();
            list = list.push(
                row![
                    label(
                        format!("Downloading for {name}: {}%", fetching.percent),
                        12,
                        LILAC
                    ),
                    space(),
                    chip("Cancel", Msg::CancelVoices, PLATE, SOFT)
                ]
                .padding([0, 6])
                .align_y(Center),
            )
        } else if !talk.natural {
            let note = format!(
                "Choosing one downloads all six ({})",
                speech::download::SIZE
            );
            list = list.push(container(label(note, 12, MUTED)).padding([0, 6]))
        }
        if !talk.download_error.is_empty() {
            list =
                list.push(container(label(talk.download_error.clone(), 12, AMBER)).padding([0, 6]))
        }
        for (id, name, detail) in speech::NATURAL {
            list = list.push(choice(id, name, detail))
        }
        list = list.push(rule()).push(subheading("Windows")).push(choice(
            "",
            "Windows default",
            "Set in Windows speech settings",
        ));
        for voice in &talk.voices {
            list = list.push(choice(&voice.id, &voice.name, &voice.detail))
        }
        let view = column![
            header("Reads with", Msg::Picker(None), None),
            scroll(list, "voices")
        ]
        .spacing(10);
        container(view).padding(16).width(Fill).height(Fill).into()
    }
    pub(super) fn preferences(&self) -> El<'_> {
        let p = &self.settings;
        if self.picker == Some(Picker::Agent) {
            return self.agent_picker();
        }
        if self.picker == Some(Picker::Shortcut) {
            let mut opts = column![header("Scratch shortcut", Msg::Picker(None), None)].spacing(8);
            for (i, name) in HOTKEYS.iter().enumerate() {
                opts = opts.push(option(name, "", p.shortcut == i, Msg::Shortcut(i)))
            }
            return container(opts).padding(16).width(Fill).height(Fill).into();
        }
        if self.picker == Some(Picker::Monitor) {
            let mut opts = column![option(
                "Follow the mouse",
                "Moves to whichever monitor you're using",
                p.monitor.is_none(),
                Msg::Monitor(None)
            )]
            .spacing(8);
            for (i, m) in self.monitors.iter().enumerate() {
                let chosen = p.monitor.as_ref().is_some_and(|pin| pin.id == m.id);
                opts = opts.push(option(&m.name, &m.detail, chosen, Msg::Monitor(Some(i))))
            }
            let view = column![
                header("Monitor", Msg::Picker(None), None),
                scroll(opts, "monitors")
            ]
            .spacing(10);
            return container(view).padding(16).width(Fill).height(Fill).into();
        }
        if self.picker == Some(Picker::Speaker) {
            return self.speaker_picker();
        }
        let title = header(
            "Settings",
            Msg::Back,
            Some(
                label(
                    if self.demo {
                        "Perch  ·  Demo"
                    } else {
                        concat!("Perch  ", env!("CARGO_PKG_VERSION"))
                    },
                    12,
                    MUTED,
                )
                .into(),
            ),
        );
        let layout = |float, name: &str, description: &str| {
            let choice = p.floating == float;
            let fg = if choice { LILAC } else { SOFT };
            btn(
                column![
                    row![
                        icon(if float { "float" } else { "edge" }, 19, fg),
                        strong(name, 14, fg),
                        space(),
                        icon(if choice { "done" } else { "circle" }, 15, fg)
                    ]
                    .spacing(7)
                    .align_y(Center),
                    label(description, 12, SOFT)
                ]
                .spacing(7),
                Some(Msg::Floating(float)),
                if choice { TINT } else { PLATE },
            )
            .padding(12)
            .width(Fill)
        };
        let monitor = p
            .monitor
            .as_ref()
            .map_or("Follow the mouse", |pin| pin.name.as_str());
        let toggle = |name: &str, title: &str, on: bool, msg: Msg| {
            btn(
                row![
                    icon(name, 17, SOFT),
                    strong(title, 13, INK),
                    space(),
                    strong(
                        if on { "On" } else { "Off" },
                        13,
                        if on { GREEN } else { MUTED }
                    )
                ]
                .spacing(9)
                .align_y(Center),
                Some(msg),
                TRANSPARENT,
            )
            .padding([7, 6])
            .width(Fill)
        };
        let looks = [
            (Look::Solid, "Off"),
            (Look::Blur, "Blur"),
            (Look::Liquid, "Liquid"),
        ]
        .map(|(look, name)| {
            let (bg, fg) = if p.look() == look {
                (TINT, LILAC)
            } else {
                (TRANSPARENT, SOFT)
            };
            chip(name, Msg::Glass(look), bg, fg)
        });
        let mut glass = column![
            row![
                icon("layers", 17, SOFT),
                strong("Glass", 13, INK),
                space(),
                Row::with_children(looks).spacing(3)
            ]
            .spacing(9)
            .align_y(Center)
        ]
        .padding([1, 6])
        .spacing(4);
        if p.look() == Look::Liquid {
            glass = glass.push(label(
                "Keeps Perch out of screenshots and screen shares",
                12,
                MUTED,
            ))
        }
        let tucks = [
            (Tuck::Off, "Off"),
            (Tuck::Sliver, "Sliver"),
            (Tuck::Tab, "Status tab"),
        ]
        .map(|(tuck, name)| {
            let (bg, fg) = if p.tuck == tuck {
                (TINT, LILAC)
            } else {
                (TRANSPARENT, SOFT)
            };
            chip(name, Msg::Tuck(tuck), bg, fg)
        });
        let tuck = row![
            icon("up", 17, SOFT),
            strong("Tuck away", 13, INK),
            space(),
            Row::with_children(tucks).spacing(3)
        ]
        .spacing(9)
        .align_y(Center);
        let mut body = column![
            subheading("Bar layout"),
            row![
                layout(false, "Edge", "One pane at the top edge"),
                layout(true, "Floating", "Pill with a wider split view")
            ]
            .spacing(9),
            self.agent_setting(),
            glass,
            container(tuck).padding([1, 6]),
            btn(
                row![
                    icon("pin", 18, SOFT),
                    strong("Monitor", 13, INK),
                    space(),
                    label(short(monitor, 28), 12, LILAC),
                    icon("next", 15, MUTED)
                ]
                .spacing(9)
                .align_y(Center),
                Some(Msg::Picker(Some(Picker::Monitor))),
                TRANSPARENT
            )
            .padding([7, 6])
            .width(Fill),
            rule(),
            btn(
                row![
                    icon("keys", 18, SOFT),
                    strong("Scratch shortcut", 13, INK),
                    space(),
                    label(HOTKEYS[p.shortcut], 12, LILAC),
                    icon("next", 15, MUTED)
                ]
                .spacing(9)
                .align_y(Center),
                Some(Msg::Picker(Some(Picker::Shortcut))),
                TRANSPARENT
            )
            .padding([7, 6])
            .width(Fill)
        ]
        .spacing(10);
        if !self.demo && !self.surface.key_ok {
            body = body.push(label(
                "Shortcut unavailable. Choose another combination.",
                12,
                AMBER,
            ))
        }
        if !self.demo && !self.surface.tray_ok {
            body = body.push(label("Windows could not add the tray icon.", 12, AMBER))
        }
        body = body
            .push(toggle("mic", "Voice", p.talk, Msg::TalkKey))
            .push(
                container(label(
                    format!("Hold {TALK_NAME}, speak, then let go"),
                    12,
                    MUTED,
                ))
                .padding([0, 6]),
            );
        if p.talk && !self.demo && !self.surface.talk_ok {
            body = body.push(label("Another app is using the voice shortcut.", 12, AMBER))
        }
        if p.talk {
            body = body
                .push(toggle(
                    "cloud",
                    "Retry unclear commands with AI",
                    p.voice_assist,
                    Msg::VoiceAssist,
                ))
                .push(
                    container(label(
                        "Sends missed phrases to T3’s model. Charges may apply.",
                        12,
                        MUTED,
                    ))
                    .padding([0, 6]),
                );
        }
        body = body.push(
            btn(
                row![
                    icon("vol", 17, SOFT),
                    strong("Reads with", 13, INK),
                    space(),
                    label(self.speaker_name(), 12, LILAC),
                    icon("next", 15, MUTED)
                ]
                .spacing(9)
                .align_y(Center),
                Some(Msg::Picker(Some(Picker::Speaker))),
                TRANSPARENT,
            )
            .padding([7, 6])
            .width(Fill),
        );
        let choices = |name: &str, title: &str, chips: Vec<El<'static>>| {
            container(
                row![
                    icon(name, 17, SOFT),
                    strong(title, 13, INK),
                    space(),
                    Row::with_children(chips).spacing(3)
                ]
                .spacing(9)
                .align_y(Center),
            )
            .padding([1, 6])
        };
        let mark = |on| {
            if on {
                (TINT, LILAC)
            } else {
                (TRANSPARENT, SOFT)
            }
        };
        let paces = Pace::ALL.map(|(pace, name)| {
            let (bg, fg) = mark(p.pace == pace);
            chip(name, Msg::Pace(pace), bg, fg)
        });
        let lengths = Aloud::ALL.map(|(aloud, name)| {
            let (bg, fg) = mark(p.aloud == aloud);
            chip(name, Msg::Aloud(aloud), bg, fg)
        });
        body = body
            .push(choices("clock", "Reading speed", paces.into()))
            .push(choices("chat", "Read aloud", lengths.into()))
            .push(toggle(
                "pause",
                "Pause Spotify for voice",
                p.hush_music,
                Msg::HushMusic,
            ))
            .push(container(label("While you talk and Perch reads", 12, MUTED)).padding([0, 6]));
        let chime = toggle("bell", "Soft alert sound", p.chime, Msg::Chime);
        body = body
            .push(
                row![chime, chip("Test", Msg::Sound(Command::Chime), PLATE, SOFT)]
                    .align_y(Center)
                    .spacing(9),
            )
            .push(toggle(
                "headphones",
                "Quiet Spotify on calls",
                p.quiet_calls,
                Msg::QuietCalls,
            ))
            .push(
                container(label(
                    "Pauses for Teams and turns down for Discord",
                    12,
                    MUTED,
                ))
                .padding([0, 6]),
            )
            .push(rule())
            .push(
                row![
                    dotted(if self.online { GREEN } else { AMBER }),
                    label(
                        if self.online {
                            "T3 Code connected"
                        } else {
                            "T3 Code offline"
                        },
                        13,
                        SOFT
                    ),
                    space(),
                    chip("Reconnect", Msg::Refresh, PLATE, LILAC)
                ]
                .spacing(8)
                .align_y(Center),
            );
        if !self.online {
            body = body.push(label(&self.connection, 12, SOFT))
        }
        let view = column![
            title,
            scroll(container(body).padding([0, 5]), "prefs"),
            row![
                label(
                    match (&p.monitor, self.pinned()) {
                        (None, _) => "Follows your mouse",
                        (_, Some(_)) => "Pinned to one monitor",
                        _ => "Pinned monitor is off. Following your mouse.",
                    },
                    12,
                    MUTED
                ),
                space(),
                chip("Quit Perch", Msg::Quit, PLATE, RED)
            ]
            .align_y(Center)
        ]
        .spacing(14);
        container(view)
            .height(Fill)
            .width(Fill)
            .padding([15, 17])
            .into()
    }
}
