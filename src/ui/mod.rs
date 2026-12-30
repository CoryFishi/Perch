use crate::app::{App, Directory, Msg, Panel, Picker, Tab};
use crate::settings::Tuck;
use iced::{
    Alignment::Center,
    Background, Border, Color, Element, Fill, Font,
    widget::{
        Button, Column, Row, Space, Text, button, column, container, row, scrollable, slider, svg,
        text, text_editor, text_input,
    },
};
use perch::{
    platform::{
        sound::Command,
        speech,
        window::{HOTKEYS, Look, TALK_NAME},
    },
    t3::{self, Delivery, Organize, Section},
};
mod agent;
mod icons;
mod projects;
use icons::icon;
mod composer;
mod controls;
mod detail;
mod markdown;
pub use markdown::ICONS;
mod models;
mod music;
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
const SPOTIFY: Color = iced::color!(0x1b362f);
const TRANSPARENT: Color = Color::TRANSPARENT;
const HEAVY: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..Font::with_name("Segoe UI")
};
/// Matches the corners of `Display::place` along the screen edge.
const EDGE_RADIUS: u32 = 20;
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
fn style(bg: Color, radius: impl Into<iced::border::Radius>) -> container::Style {
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border::default().rounded(radius),
        ..Default::default()
    }
}
/// Clear enough for the blur to show, dark enough to keep text readable. The
/// tint is slate because a black one vanishes over dark windows. The edge
/// stays faint because a bright one pixel line looks jagged on the curves.
fn glass(tint: impl Into<Background>, edge: f32, radius: iced::border::Radius) -> container::Style {
    container::Style {
        background: Some(tint.into()),
        border: Border::default()
            .rounded(radius)
            .width(1)
            .color(Color::from_rgba(1., 1., 1., edge)),
        ..Default::default()
    }
}
fn pane(look: Look, radius: iced::border::Radius) -> container::Style {
    match look {
        Look::Solid => style(PANEL, radius),
        Look::Blur => glass(Color::from_rgba8(30, 33, 43, 0.8), 0.07, radius),
        // Liquid glass darkens what is behind it and lights its own edge.
        Look::Liquid => glass(Color::from_rgba8(18, 20, 28, 0.42), 0., radius),
    }
}
/// Only for the bar. A gradient behind a whole panel makes every software
/// rendered frame several times slower.
fn sheen(top: Color, bottom: Color) -> iced::gradient::Linear {
    iced::gradient::Linear::new(iced::Radians::PI)
        .add_stop(0., top)
        .add_stop(1., bottom)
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
        .style(btn_style(bg))
}
fn btn_style(bg: Color) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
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
    }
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
                .margin(1)
                .spacing(5),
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
        let (state, running, pending) = self.activity();
        let mut status = row![agent::face(self.settings.agent_icon, state, 26)]
            .spacing(8)
            .align_y(Center);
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
                self.cover(false, 29),
                container(column![
                    line(short(&track.title, 24), 12, INK).font(HEAVY),
                    line(short(&track.artist, 26), 11, SOFT),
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
        let song = match (&self.audio.track, self.panel) {
            (_, Panel::Music) => Msg::Close,
            (Some(_), _) => Msg::Panel(Panel::Music),
            (None, _) => Msg::Sound(Command::OpenSpotify),
        };
        r = r.push(
            btn(track, Some(song), TRANSPARENT)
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
                .push(glyph(
                    "skip",
                    if track.next { SOFT } else { MUTED },
                    track.next.then_some(Msg::Sound(Command::Next)),
                ));
        } else {
            r = r.push(glyph("plus", LILAC, Some(Msg::Panel(Panel::Scratch))))
        }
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
        let radius = match (self.settings.floating, self.panel) {
            (true, _) => 23.into(),
            (_, Panel::Compact) if !self.noticed() => iced::border::bottom(EDGE_RADIUS),
            _ => 0.into(),
        };
        container(r)
            .style(self.plate(radius))
            .padding([0, 11])
            .height(46)
            .width(Fill)
            .align_y(Center)
            .clip(true)
            .into()
    }

    /// What the bar's controls sit on.
    fn plate(&self, radius: iced::border::Radius) -> impl Fn(&iced::Theme) -> container::Style {
        let bg = if self.settings.floating {
            iced::color!(0x191a21)
        } else {
            PILL
        };
        let look = self.surface.look;
        move |_| match look {
            Look::Solid => style(bg, radius),
            Look::Blur => glass(
                sheen(
                    Color::from_rgba8(70, 78, 97, 0.68),
                    Color::from_rgba8(28, 31, 41, 0.78),
                ),
                0.07,
                radius,
            ),
            Look::Liquid => glass(
                sheen(
                    Color::from_rgba8(18, 20, 28, 0.10),
                    Color::from_rgba8(18, 20, 28, 0.22),
                ),
                0.,
                radius,
            ),
        }
    }

    /// The bar while it is tucked away or on the move. The controls only appear
    /// once there is room for them.
    fn tucked(&self) -> El<'_> {
        let (width, height) = self.dimensions();
        if width >= 400 && height >= 34 {
            return self.strip();
        }
        let away = self.surface.tucked >= 1.;
        let (_, running, pending) = self.activity();
        let content: El<'_> = match self.settings.tuck {
            Tuck::Sliver if away && pending > 0 => container(Space::new().width(44).height(2))
                .style(|_| style(AMBER, 1))
                .into(),
            Tuck::Tab if away && !self.online => label("Offline", 11, MUTED).into(),
            Tuck::Tab if away => {
                let count = |n: usize, c| {
                    row![dotted(c), strong(n.to_string(), 11, INK)]
                        .spacing(5)
                        .align_y(Center)
                };
                let mut counts = row![count(running, if running > 0 { GREEN } else { MUTED })]
                    .spacing(12)
                    .align_y(Center);
                if pending > 0 {
                    counts = counts.push(count(pending, AMBER))
                }
                counts.into()
            }
            _ => space().into(),
        };
        let radius = if self.settings.floating && !away {
            23.into()
        } else {
            iced::border::bottom(EDGE_RADIUS.min(height / 2))
        };
        container(content)
            .style(self.plate(radius))
            .center(Fill)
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
        let content = if self.split()
            && self.directory == Some(Directory::Environments)
            && let Some(machine) = self.selected_machine()
        {
            self.desktop_projects(machine)
        } else {
            match self.panel {
                Panel::Threads if self.split() => self.project_overview(),
                Panel::Threads => self.sidebar(),
                Panel::Scratch => self.scratch(),
                Panel::Thread => self.thread(),
                Panel::Mixer => self.mixer(),
                Panel::Music => self.music(),
                Panel::Settings => self.preferences(),
                Panel::Compact => return gap(0).into(),
            }
        };
        if self.split() {
            row![
                fill(
                    self.sidebar(),
                    if self.surface.look != Look::Solid {
                        TRANSPARENT
                    } else {
                        iced::color!(0x17181f)
                    },
                    0
                )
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
        if !expanded && self.surface.tucked > 0. {
            return self.tucked();
        }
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
        } else if !self.talk.line.is_empty() {
            let fg = if self.listening() { GREEN } else { LILAC };
            let button = btn(
                row![
                    icon("mic", 15, fg),
                    container(line(short(&self.talk.line, 72), 12, fg))
                        .clip(true)
                        .width(Fill),
                    icon("close", 14, fg)
                ]
                .spacing(9)
                .align_y(Center),
                Some(Msg::TalkDismiss),
                TINT,
            )
            .padding([8, 12])
            .width(Fill);
            panel = panel.push(container(button).padding([1, 9]).height(38))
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
        let radius = match (floating, expanded) {
            (true, true) => 18.into(),
            (true, false) => 0.into(),
            _ => iced::border::bottom(EDGE_RADIUS),
        };
        let look = self.surface.look;
        let noticed = self.noticed();
        base = base.push(
            container(panel)
                .style(move |_| {
                    if expanded || noticed {
                        pane(look, radius)
                    } else {
                        style(TRANSPARENT, 0)
                    }
                })
                .height(Fill)
                .width(Fill)
                .clip(true),
        );
        // Saved images keep the solid surround that the window region removes.
        let backdrop = match (self.capture.is_some(), floating) {
            (false, _) => TRANSPARENT,
            (_, true) => PANEL,
            _ => PILL,
        };
        fill(base, backdrop, 0).width(Fill).height(Fill).into()
    }
}
