use crate::app::{App, Msg, Panel, Picker, Tab};
use iced::{
    Alignment::Center,
    Background, Border, Color, Element, Fill, Font,
    widget::{
        Button, Column, Row, Space, Text, button, column, container, row, scrollable, slider, svg,
        text, text_editor, text_input,
    },
};
use perch::{
    platform::{sound::Command, window::HOTKEYS},
    t3::{self, Delivery, Organize, Section},
};
mod icons;
use icons::icon;
mod composer;
mod controls;
mod detail;
mod sidebar;

type El<'a> = Element<'a, Msg>;
const INK: Color = iced::color!(0xf1f2f6);
const SOFT: Color = iced::color!(0xbbbdc9);
const MUTED: Color = iced::color!(0x9799a8);
const LILAC: Color = iced::color!(0xc6b5ff);
const AMBER: Color = iced::color!(0xffc176);
const GREEN: Color = iced::color!(0x71dca9);
const RED: Color = iced::color!(0xff939f);
const DARK: Color = iced::color!(0x111018);
const PANEL: Color = iced::color!(0x14151b);
const PILL: Color = iced::color!(0x0b0c11);
const LINE: Color = iced::color!(0x2c2e37);
const PLATE: Color = iced::color!(0x22232c);
const TINT: Color = iced::color!(0x312b44);
const WARN: Color = iced::color!(0x372c21);
const ERROR: Color = iced::color!(0x382129);
const TRANSPARENT: Color = Color::TRANSPARENT;
const HEAVY: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..Font::with_name("Segoe UI")
};
const MONO: Font = Font::with_name("Cascadia Mono");

fn label<'a>(s: impl Into<String>, size: u32, c: Color) -> Text<'a> {
    text(s.into())
        .color(c)
        .size(size)
        .shaping(text::Shaping::Advanced)
        .wrapping(text::Wrapping::WordOrGlyph)
}
fn strong<'a>(s: impl Into<String>, size: u32, c: Color) -> Text<'a> {
    label(s, size, c).font(HEAVY)
}
fn line<'a>(s: impl Into<String>, size: u32, c: Color) -> Text<'a> {
    label(s, size, c)
        .wrapping(text::Wrapping::None)
        .height(size + 5)
}
fn short(s: &str, n: usize) -> String {
    let mut chars = s
        .trim()
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c });
    let mut result: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        result.push('…')
    }
    result
}
fn code<'a>(s: impl Into<String>, c: Color) -> Text<'a> {
    label(s, 13, c)
        .font(MONO)
        .line_height(iced::widget::text::LineHeight::Absolute(iced::Pixels(19.)))
}
fn style(bg: Color, radius: u32) -> container::Style {
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border::default().rounded(radius),
        ..Default::default()
    }
}
fn fill<'a>(body: impl Into<El<'a>>, bg: Color, radius: u32) -> container::Container<'a, Msg> {
    container(body).style(move |_| style(bg, radius))
}
fn space() -> Space {
    Space::new().width(Fill)
}
fn gap(n: u32) -> Space {
    Space::new().height(n)
}
fn rule() -> El<'static> {
    fill(Space::new(), LINE, 0).width(Fill).height(1).into()
}
fn divider() -> El<'static> {
    fill(Space::new(), LINE, 0).width(1).height(19).into()
}
fn dotted(c: Color) -> El<'static> {
    fill(Space::new(), c, 4).width(7).height(7).into()
}
fn btn<'a>(body: impl Into<El<'a>>, msg: Option<Msg>, bg: Color) -> Button<'a, Msg> {
    button(body)
        .on_press_maybe(msg)
        .padding([6, 9])
        .style(move |_, status| {
            let hovered = if bg == TRANSPARENT {
                PLATE
            } else {
                Color {
                    r: (bg.r + 0.059).min(1.),
                    g: (bg.g + 0.059).min(1.),
                    b: (bg.b + 0.059).min(1.),
                    ..bg
                }
            };
            let base = match status {
                button::Status::Hovered => hovered,
                button::Status::Pressed => {
                    if bg == LILAC || bg == AMBER {
                        Color::WHITE
                    } else {
                        TINT
                    }
                }
                button::Status::Disabled => Color {
                    a: bg.a * 0.58,
                    ..bg
                },
                _ => bg,
            };
            button::Style {
                background: Some(base.into()),
                text_color: INK,
                border: Border::default().rounded(8),
                ..Default::default()
            }
        })
}
fn glyph(name: &str, c: Color, msg: Option<Msg>) -> El<'static> {
    btn(container(icon(name, 17, c)).center(30), msg, TRANSPARENT)
        .padding(0)
        .into()
}
fn chip(title: impl Into<String>, msg: Msg, bg: Color, fg: Color) -> El<'static> {
    btn(strong(title, 12, fg), Some(msg), bg)
        .padding([6, 10])
        .into()
}
fn action(name: &str, title: impl Into<String>, msg: Msg, bg: Color, fg: Color) -> El<'static> {
    btn(
        row![icon(name, 15, fg), strong(title, 12, fg)]
            .align_y(Center)
            .spacing(5),
        Some(msg),
        bg,
    )
    .padding([7, 10])
    .into()
}
fn badge(title: &str, bg: Color, fg: Color) -> El<'static> {
    fill(strong(title, 11, fg), bg, 6).padding([3, 7]).into()
}
fn field<'a>(hint: &str, value: &str) -> text_input::TextInput<'a, Msg> {
    text_input(hint, value)
        .size(13)
        .padding([8, 11])
        .style(|_, s| {
            let focus = matches!(s, text_input::Status::Focused { .. });
            text_input::Style {
                background: PLATE.into(),
                border: Border::default().rounded(9).width(1).color(if focus {
                    LILAC
                } else {
                    LINE
                }),
                icon: SOFT,
                placeholder: MUTED,
                value: INK,
                selection: iced::color!(0x624e8d),
            }
        })
}
fn scroll<'a>(body: impl Into<El<'a>>, id: &'static str) -> scrollable::Scrollable<'a, Msg> {
    scrollable(body)
        .id(id)
        .height(Fill)
        .width(Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4)
                .margin(1),
        ))
}
fn empty<'a>(name: &str, heading: &str, desc: &str, footer: Option<El<'a>>) -> El<'a> {
    let mut items = column![
        fill(icon(name, 23, LILAC), TINT, 13).padding(12),
        strong(heading, 16, INK),
        label(desc, 13, SOFT).align_x(Center)
    ]
    .spacing(10)
    .align_x(Center)
    .max_width(312);
    if let Some(item) = footer {
        items = items.push(gap(3)).push(item)
    }
    container(items).center(Fill).padding(14).into()
}
fn subheading(s: &str) -> El<'static> {
    strong(s, 12, MUTED).into()
}
fn header<'a>(title: &str, back: Msg, extra: Option<El<'a>>) -> El<'a> {
    let mut r = row![
        glyph("back", SOFT, Some(back)),
        strong(title, 17, INK),
        space()
    ]
    .align_y(Center)
    .spacing(5);
    if let Some(el) = extra {
        r = r.push(el)
    }
    r.into()
}

impl App {
    fn strip(&self) -> El<'_> {
        let (running, pending) = self.counts();
        let mut status = row![icon("t3", 23, LILAC)].spacing(8).align_y(Center);
        if self.online {
            status = status.push(
                row![
                    dotted(if running > 0 { GREEN } else { MUTED }),
                    strong(running.to_string(), 13, INK)
                ]
                .align_y(Center)
                .spacing(5),
            )
        } else {
            status = status.push(label("Offline", 11, MUTED))
        }
        let threads = if self.panel == Panel::Threads {
            Msg::Close
        } else {
            Msg::Panel(Panel::Threads)
        };
        let mut r = row![btn(status, Some(threads.clone()), TRANSPARENT).padding([4, 7])]
            .align_y(Center)
            .spacing(2);
        if self.online && pending > 0 {
            r = r.push(
                btn(
                    row![
                        icon("bell", 14, AMBER),
                        strong(pending.to_string(), 12, AMBER)
                    ]
                    .spacing(4)
                    .align_y(Center),
                    Some(Msg::Attention),
                    WARN,
                )
                .padding([5, 7]),
            )
        }
        r = r.push(container(divider()).padding([0, 6]));
        let track: El<'_> = if let Some(track) = &self.audio.track {
            row![
                fill(icon("note", 17, GREEN), iced::color!(0x1b362f), 7).center(29),
                container(column![
                    line(short(&track.title, 19), 12, INK).font(HEAVY),
                    line(short(&track.artist, 21), 11, MUTED),
                ])
                .clip(true)
                .width(Fill)
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        } else {
            row![icon("spotify", 19, GREEN), strong("Open Spotify", 12, SOFT)]
                .align_y(Center)
                .spacing(8)
                .into()
        };
        r = r.push(
            btn(track, Some(Msg::Sound(Command::OpenSpotify)), TRANSPARENT)
                .width(Fill)
                .padding([2, 5]),
        );
        if let Some(track) = &self.audio.track {
            r = r
                .push(glyph(
                    if track.playing { "pause" } else { "play" },
                    INK,
                    Some(Msg::Sound(Command::PlayPause)),
                ))
                .push(glyph("skip", SOFT, Some(Msg::Sound(Command::Next))));
        } else {
            r = r.push(glyph("plus", LILAC, Some(Msg::Panel(Panel::Scratch))))
        }
        let mic = self.audio.mic_muted;
        r = r
            .push(container(divider()).padding([0, 5]))
            .push(glyph(
                "vol",
                if self.panel == Panel::Mixer {
                    LILAC
                } else {
                    INK
                },
                Some(if self.panel == Panel::Mixer {
                    Msg::Close
                } else {
                    Msg::Panel(Panel::Mixer)
                }),
            ))
            .push(glyph(
                if mic == Some(true) { "off" } else { "mic" },
                match mic {
                    Some(true) => RED,
                    Some(false) => GREEN,
                    None => MUTED,
                },
                self.audio.toggle_mic().map(Msg::Sound),
            ))
            .push(glyph(
                if self.panel == Panel::Compact {
                    "chevron"
                } else {
                    "up"
                },
                SOFT,
                Some(if self.panel == Panel::Compact {
                    threads
                } else {
                    Msg::Close
                }),
            ));
        fill(
            r,
            if self.settings.floating {
                iced::color!(0x191a21)
            } else {
                PILL
            },
            if self.settings.floating { 23 } else { 0 },
        )
        .padding([0, 11])
        .height(46)
        .width(Fill)
        .align_y(Center)
        .clip(true)
        .into()
    }

    fn notice(&self, body: &str, alert: Option<&String>) -> El<'_> {
        let fg = if alert.is_some() { AMBER } else { RED };
        let bg = if alert.is_some() { WARN } else { ERROR };
        let button = btn(
            row![
                icon(if alert.is_some() { "bell" } else { "alert" }, 15, fg),
                container(line(short(body, 72), 12, fg))
                    .clip(true)
                    .width(Fill),
                icon(if alert.is_some() { "next" } else { "close" }, 14, fg)
            ]
            .spacing(9)
            .align_y(Center),
            Some(alert.map_or(Msg::Clear, |id| Msg::Open(id.clone()))),
            bg,
        )
        .padding([8, 12])
        .width(Fill);
        container(button).padding([1, 9]).height(38).into()
    }
    fn body(&self) -> El<'_> {
        let content = match self.panel {
            Panel::Threads if self.split() => empty(
                "chat",
                "Pick a thread",
                "Open a conversation on the left or start a new one in Scratch.",
                Some(action(
                    "plus",
                    "New Scratch",
                    Msg::Panel(Panel::Scratch),
                    LILAC,
                    DARK,
                )),
            ),
            Panel::Threads => self.sidebar(),
            Panel::Scratch => self.scratch(),
            Panel::Thread => self.thread(),
            Panel::Mixer => self.mixer(),
            Panel::Settings => self.preferences(),
            Panel::Compact => return gap(0).into(),
        };
        if self.split() {
            row![
                fill(self.sidebar(), iced::color!(0x17181f), 0)
                    .height(Fill)
                    .width(301),
                fill(Space::new(), LINE, 0).width(1).height(Fill),
                container(content).width(Fill).height(Fill)
            ]
            .into()
        } else {
            content
        }
    }
    pub fn view(&self) -> El<'_> {
        let floating = self.settings.floating;
        let expanded = self.panel != Panel::Compact;
        let mut base = Column::new().width(Fill).height(Fill).align_x(Center);
        let strip = self.strip();
        base = base.push(if floating {
            container(strip).max_width(462).width(Fill)
        } else {
            container(strip).width(Fill)
        });
        if expanded && floating {
            base = base.push(gap(8))
        }
        let mut panel = Column::new().width(Fill);
        if !self.audio_error.is_empty() {
            panel = panel.push(self.notice(&self.audio_error, None))
        } else if let Some((id, text)) = &self.alert {
            panel = panel.push(self.notice(text, Some(id)))
        }
        if expanded {
            if !self.error.is_empty() {
                panel = panel.push(
                    btn(
                        row![
                            label(short(&self.error, 190), 12, RED).width(Fill),
                            icon("close", 14, RED)
                        ]
                        .spacing(7)
                        .align_y(Center),
                        Some(Msg::Clear),
                        ERROR,
                    )
                    .padding([7, 13])
                    .width(Fill),
                )
            }
            panel = panel.push(self.body()).height(Fill);
        }
        base = base.push(
            fill(panel, PANEL, if floating && expanded { 18 } else { 0 })
                .height(Fill)
                .width(Fill)
                .clip(true),
        );
        fill(base, if floating { PANEL } else { PILL }, 0)
            .width(Fill)
            .height(Fill)
            .into()
    }
}
