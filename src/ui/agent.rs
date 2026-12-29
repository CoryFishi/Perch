use super::*;
use crate::{app::Activity, settings::AgentIcon};
use iced::widget::column;
use std::sync::OnceLock;

// Each 32-unit silhouette shares three sets of cutouts. The expression stays
// distinguishable at bar size even without the state color.
fn geometry(icon: AgentIcon) -> (&'static str, [&'static str; 3]) {
    match icon {
        AgentIcon::Pip => (
            "M14.5 7V5.6a3 3 0 1 1 3 0V7H22q7 0 7 7v7q0 7-7 7H10q-7 0-7-7v-7q0-7 7-7ZM0 15h2v6H0zM30 15h2v6h-2ZM10 11a4 4 0 0 0-4 4v5a4 4 0 0 0 4 4h12a4 4 0 0 0 4-4v-5a4 4 0 0 0-4-4Z",
            [
                "M10 16a1.75 1.75 0 0 1 3.5 0v3a1.75 1.75 0 0 1-3.5 0ZM18.5 16a1.75 1.75 0 0 1 3.5 0v3a1.75 1.75 0 0 1-3.5 0Z",
                "M9 15l2-2 4.5 4.5L11 22l-2-2 2.5-2.5ZM16.5 15l2-2 4.5 4.5-4.5 4.5-2-2 2.5-2.5Z",
                "M14.2 12.5h3.6l-.4 6h-2.8ZM14.4 21.3a1.6 1.6 0 1 1 3.2 0 1.6 1.6 0 1 1-3.2 0ZM3 3l2-2 3.5 4L6.5 7ZM23.5 5 27 1l2 2-3.5 4Z",
            ],
        ),
        AgentIcon::Byte => (
            "M6 3h4v4h3v2h6V7h3V3h4v4h-3v2h4v3h3v12h-4v3h-4v3h-4v-3h-4v3h-4v-3H6v-3H2V12h3V9h4V7H6Z",
            [
                "M8 14h5v7H8ZM19 14h5v7h-5Z",
                "M7 13h4v2h3v2h2v3h-2v2h-3v2H7v-3h3v-2h2v-1h-2v-2H7ZM18 21h7v3h-7Z",
                "M14 12h4v7h-4ZM14 21h4v3h-4ZM6 15h4v4H6ZM22 15h4v4h-4Z",
            ],
        ),
        AgentIcon::Scout => (
            "M16 3a13 13 0 1 1 0 26 13 13 0 1 1 0-26ZM16 8a8 8 0 1 0 0 16 8 8 0 0 0 0-16ZM0 12h2v8H0ZM30 12h2v8h-2Z",
            [
                "M16 11a5 5 0 1 0 0 10 5 5 0 0 0 0-10ZM17.5 12.5a1.6 1.6 0 1 0 0 3.2 1.6 1.6 0 1 0 0-3.2Z",
                "M10.5 12.5 14 10l7 6-7 6-3.5-2.5 4-3.5Z",
                "M14 10h4l-.4 7.2h-3.2ZM14.2 20.5a1.8 1.8 0 1 1 3.6 0 1.8 1.8 0 1 1-3.6 0ZM1 6l4-5 2.5 2-4.5 5ZM24.5 3 27 1l4 5-2 2Z",
            ],
        ),
        AgentIcon::Owl => (
            "M1 4l9 4q6-2 12 0l9-4-2 9q2 8-4 12l-9 5-9-5q-6-4-4-12ZM13 22h6l-3 4Z",
            [
                "M9.5 10a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11ZM22.5 10a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11ZM8 15.5a2 2 0 1 0 4 0 2 2 0 0 0-4 0ZM20 15.5a2 2 0 1 0 4 0 2 2 0 0 0-4 0Z",
                "M5 12l10 4q-1 6-7 4-4-2-3-8ZM27 12l-10 4q1 6 7 4 4-2 3-8ZM8 16l3 1q-.5 2-2 1-1-.5-1-2ZM24 16l-3 1q.5 2 2 1 1-.5 1-2Z",
                "M9.5 10a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11ZM22.5 10a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11ZM14.5 0h3v5h-3ZM8 1l3 4-2 1-3-4ZM24 1l2 1-3 4-2-1Z",
            ],
        ),
    }
}

pub(super) fn face(icon: AgentIcon, state: Activity, size: u32) -> El<'static> {
    static HANDLES: OnceLock<[[svg::Handle; 3]; 4]> = OnceLock::new();
    let handles = HANDLES.get_or_init(|| AgentIcon::ALL.map(|bot| {
        let (outline, expressions) = geometry(bot);
        expressions.map(|expression| {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><path fill="white" fill-rule="evenodd" d="{outline}{expression}"/></svg>"#);
            svg::Handle::from_memory(svg.into_bytes())
        })
    }));
    let (index, color) = match state {
        Activity::Idle => (0, LILAC),
        Activity::Working => (1, GREEN),
        Activity::Attention => (2, AMBER),
        Activity::Offline => (0, MUTED),
    };
    svg(handles[icon as usize][index].clone())
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

impl App {
    pub(super) fn agent_setting(&self) -> El<'static> {
        let selected = self.settings.agent_icon;
        btn(
            row![
                face(selected, Activity::Idle, 20),
                strong("Agent icon", 13, INK),
                space(),
                label(selected.name(), 12, LILAC),
                icon("next", 15, MUTED)
            ]
            .spacing(9)
            .align_y(Center),
            Some(Msg::Picker(Some(Picker::Agent))),
            TRANSPARENT,
        )
        .padding([6, 6])
        .width(Fill)
        .into()
    }

    pub(super) fn agent_picker(&self) -> El<'static> {
        let headings = row![
            container(subheading("Bot")).width(82),
            container(subheading("Idle")).center_x(Fill),
            container(subheading("Working")).center_x(Fill),
            container(subheading("Attention")).center_x(Fill),
        ];
        let mut list = column![
            header("Agent icon", Msg::Picker(None), None),
            container(headings).padding(iced::Padding::new(10.).left(12.).right(28.)),
        ]
        .spacing(7);
        for bot in AgentIcon::ALL {
            let selected = bot == self.settings.agent_icon;
            let mut item =
                row![strong(bot.name(), 14, if selected { LILAC } else { INK }).width(82)]
                    .align_y(Center);
            for state in [Activity::Idle, Activity::Working, Activity::Attention] {
                item = item.push(container(face(bot, state, 32)).center_x(Fill));
            }
            item = item.push(icon(
                if selected { "done" } else { "circle" },
                16,
                if selected { LILAC } else { MUTED },
            ));
            list = list.push(
                btn(
                    item,
                    Some(Msg::AgentIcon(bot)),
                    if selected { TINT } else { TRANSPARENT },
                )
                .width(Fill)
                .padding([13, 12]),
            );
        }
        container(list).padding(17).width(Fill).height(Fill).into()
    }
}
