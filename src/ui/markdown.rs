//! Draws the blocks of a chat message.
use super::*;
use iced::{
    Padding, Pixels,
    font::Style as Slant,
    widget::{column, rich_text, span, text::Span},
};
use perch::markdown::{Block, Code, Document, Icon, Inline, Link, Token};

/// Built by assets/icons.py. Rich text can only mix in glyphs, not widgets.
pub const ICONS: &[u8] = include_bytes!("../../assets/icons.ttf");
const ICON_FONT: Font = Font::with_name("Perch Icons");

const BLUE: Color = iced::color!(0x6cb4ff);
const CYAN: Color = iced::color!(0x74d5e3);
const CODE_PILL: Color = iced::color!(0x2f313c);
const CODE_BLOCK: Color = iced::color!(0x1e2029);
/// Keeps a mark on the same line as its text.
const GLUE: &str = "\u{202f}";

type Piece<'a> = Span<'a, Link>;

pub(super) fn document(doc: &Document, unwrapped: bool) -> Column<'_, Msg> {
    let mut out = Column::new().spacing(10);
    for block in doc {
        out = out.push(match block {
            Block::Text(spans) => prose(spans, 14, INK, false),
            Block::Heading(level, spans) => {
                let size = [18, 16, 15][usize::from(level - 1).min(2)];
                prose(spans, size, INK, true)
            }
            Block::Rule => rule(),
            Block::Code(code) => code_block(code, unwrapped),
            Block::Quote(doc) => row![
                fill(Space::new(), LINE, 2).width(3).height(Fill),
                document(doc, unwrapped).width(Fill)
            ]
            .spacing(10)
            .into(),
            Block::List(start, items) => {
                let mut list = Column::new().spacing(6);
                for (i, item) in items.iter().enumerate() {
                    let mark = match start {
                        Some(n) => format!("{}.", n.saturating_add(i as u64)),
                        None => "•".into(),
                    };
                    let mark = label(mark, 14, SOFT)
                        .line_height(leading(14))
                        .wrapping(text::Wrapping::None);
                    list = list.push(row![
                        container(mark).width(if start.is_some() { 24 } else { 16 }),
                        document(item, unwrapped).spacing(6).width(Fill)
                    ]);
                }
                list.into()
            }
            Block::Table(rows) => table(rows),
        });
    }
    out
}

fn leading(size: u32) -> text::LineHeight {
    text::LineHeight::Absolute(Pixels((size as f32 * 1.46).round()))
}

fn prose<'a>(spans: &'a [Inline], size: u32, color: Color, bold: bool) -> El<'a> {
    let mut out: Vec<Piece<'a>> = Vec::with_capacity(spans.len());
    for s in spans {
        let color = match &s.link {
            Some(Link::Web(_)) => BLUE,
            Some(Link::File(_)) => CYAN,
            None => color,
        };
        if let Some(icon) = s.icon {
            let (glyph, tint) = glyph(icon);
            out.push(
                span(glyph)
                    .font(ICON_FONT)
                    .color(tint)
                    .link_maybe(s.link.clone()),
            );
            out.push(span(GLUE));
        }
        let mut font = if s.code {
            MONO
        } else if bold || s.bold || matches!(s.link, Some(Link::File(_))) {
            HEAVY
        } else {
            Font::with_name("Segoe UI")
        };
        if s.italic {
            font.style = Slant::Italic;
        }
        let mut piece = span(s.text.as_str())
            .font(font)
            .color(color)
            .strikethrough(s.strike)
            .link_maybe(s.link.clone());
        if s.code {
            // The highlight covers the full line height, so pull it in.
            piece = piece
                .size(size - 2)
                .background(CODE_PILL)
                .border(Border::default().rounded(4))
                .padding(Padding::from([-1.5, 3.]));
            out.extend([span(GLUE), piece, span(GLUE)]);
        } else {
            out.push(piece);
        }
    }
    rich_text(out)
        .size(size)
        .line_height(leading(size))
        .wrapping(text::Wrapping::WordOrGlyph)
        .on_link_click(Msg::Link)
        .into()
}

fn glyph(icon: Icon) -> (&'static str, Color) {
    match icon {
        Icon::Folder => ("\u{e001}", CYAN),
        Icon::File => ("\u{e002}", CYAN),
        Icon::Globe => ("\u{e003}", BLUE),
        Icon::Image => ("\u{e004}", SOFT),
        Icon::GitHub => ("\u{e005}", INK),
        // This glyph has its own colors.
        Icon::Microsoft => ("\u{e006}", INK),
    }
}

fn code_block(block: &Code, unwrapped: bool) -> El<'_> {
    let (name, tint) = match block.language.to_ascii_lowercase().as_str() {
        "powershell" | "pwsh" | "ps1" | "sh" | "bash" | "zsh" | "fish" | "shell" | "console"
        | "cmd" | "bat" | "batch" => ("terminal", BLUE),
        "diff" | "patch" => ("diff", SOFT),
        "" | "text" | "txt" | "plaintext" => ("file", SOFT),
        _ => ("code", LILAC),
    };
    let tool = |name, on, msg| {
        btn(
            container(icon(name, 14, if on { LILAC } else { MUTED })).center(26),
            Some(msg),
            if on { TINT } else { TRANSPARENT },
        )
        .padding(0)
    };
    let header = row![
        icon(name, 14, tint),
        line(&block.language, 11, MUTED).font(MONO),
        space(),
        tool("wrap", !unwrapped, Msg::WrapCode),
        tool("copy", false, Msg::Copy(block.text.clone())),
    ]
    .align_y(Center)
    .spacing(6);
    let tokens: Vec<Piece<'_>> = block
        .tokens
        .iter()
        .map(|(token, s)| {
            span(s.as_str()).color(match token {
                Token::Plain => INK,
                Token::Comment => MUTED,
                Token::Keyword => iced::color!(0xc9a6ff),
                Token::String => iced::color!(0x9bdc93),
                Token::Number => AMBER,
                Token::Name => iced::color!(0x8dc0ff),
                Token::Added => GREEN,
                Token::Removed => RED,
            })
        })
        .collect();
    let body = rich_text(tokens)
        .on_link_click(Msg::Link)
        .font(MONO)
        .size(12)
        .line_height(text::LineHeight::Absolute(Pixels(18.)));
    let body: El<'_> = if unwrapped {
        scrollable(container(body.wrapping(text::Wrapping::None)).padding(Padding::ZERO.bottom(8)))
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(4).scroller_width(4),
            ))
            .width(Fill)
            .into()
    } else {
        body.wrapping(text::Wrapping::WordOrGlyph)
            .width(Fill)
            .into()
    };
    container(column![
        container(header).padding(Padding::from([5, 6]).left(12)),
        container(body).padding(Padding::from([4, 12]).bottom(11))
    ])
    .style(|_| container::Style {
        border: Border::default().rounded(9).width(1).color(LINE),
        ..style(CODE_BLOCK, 9)
    })
    .width(Fill)
    .into()
}

/// Columns share the width by their longest cell. Limits stop one long cell
/// from squeezing out the others.
fn table(rows: &[Vec<Vec<Inline>>]) -> El<'_> {
    let columns = rows.iter().map(Vec::len).max().unwrap_or_default();
    let mut widths = vec![6; columns];
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            let length: usize = cell.iter().map(|s| s.text.chars().count()).sum();
            *width = length.min(40).max(*width);
        }
    }
    let mut out = Column::new().width(Fill);
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out = out.push(rule());
        }
        let mut cells = Row::new().spacing(12);
        for (cell, width) in row.iter().zip(&widths) {
            let color = if i == 0 { SOFT } else { INK };
            cells = cells.push(
                container(prose(cell, 13, color, i == 0))
                    .width(iced::Length::FillPortion(*width as u16)),
            );
        }
        out = out.push(container(cells).padding([6, 11]));
    }
    container(out)
        .style(|_| container::Style {
            border: Border::default().rounded(9).width(1).color(LINE),
            ..Default::default()
        })
        .width(Fill)
        .into()
}
