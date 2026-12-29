use super::*;
use std::{collections::HashMap, sync::OnceLock};

const PATHS: &[(&str, &str)] = &[
    ("plus", "M12 5v14M5 12h14"),
    (
        "star",
        "M12 2l3.1 6.5 7.2 1-5.2 5.1 1.2 7.1L12 18.3l-6.3 3.4 1.2-7.1-5.2-5.1 7.2-1z",
    ),
    (
        "desktop",
        "M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2zM12 17v4m-5 0h10",
    ),
    (
        "laptop",
        "M4 16V6q0-2 2-2h12q2 0 2 2v10M4 16h16l2 3q.5 1-1 1H3q-1.5 0-1-1z",
    ),
    (
        "server",
        "M5 3h14q2 0 2 2v3q0 2-2 2H5q-2 0-2-2V5q0-2 2-2zm0 11h14q2 0 2 2v3q0 2-2 2H5q-2 0-2-2v-3q0-2 2-2zM7 6.5h.2M7 17.5h.2",
    ),
    (
        "cloud",
        "M6 18a5 5 0 1 1 0-10 7 7 0 0 1 13 2 4 4 0 1 1 0 8z",
    ),
    (
        "scratch",
        "M5 5H4Q2 5 2 7v1m0 4v1m0 4v1q0 2 2 2h1m4 0h2m4 0h2m4-1q1-1 1-2v-1m0-4v-1m0-4q0-2-2-2h-1m-4 0h-2M9 5h1M8 12h.1M12 12h.1M16 12h.1",
    ),
    ("chevron", "m6 9 6 6 6-6"),
    ("up", "m6 15 6-6 6 6"),
    ("back", "m15 18-6-6 6-6"),
    ("next", "m9 18 6-6-6-6"),
    (
        "alert",
        "M10 4 2.8 17a2 2 0 0 0 1.7 3h15a2 2 0 0 0 1.7-3L14 4a2.3 2.3 0 0 0-4 0zM12 9v4m0 3v.2",
    ),
    (
        "mic",
        "M9 5a3 3 0 0 1 6 0v7a3 3 0 0 1-6 0zM5 10v2a7 7 0 0 0 14 0v-2M12 19v3m-3 0h6",
    ),
    (
        "off",
        "M9 5a3 3 0 0 1 6 0v6M9 9v3a3 3 0 0 0 4.7 2.5M5 10v2a7 7 0 0 0 11.85 5M19 14v-4M12 19v3m-3 0h6M2 2l20 20",
    ),
    ("vol", "M11 4 5 9H2v6h3l6 5zM15 9q3 3 0 6M18 5q7 7 0 14"),
    (
        "headphones",
        "M3 15v-3a9 9 0 0 1 18 0v3M3 14a2 2 0 0 1 2-2h2v8H5a2 2 0 0 1-2-2zm18 0a2 2 0 0 0-2-2h-2v8h2a2 2 0 0 0 2-2z",
    ),
    (
        "speaker",
        "M6 2h12a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM12 6v.3M8 14a4 4 0 1 0 8 0 4 4 0 1 0-8 0",
    ),
    ("mute", "M11 4 5 9H2v6h3l6 5zM16 9l6 6m0-6-6 6"),
    ("play", "M6 4q0-2 2-1l13 8q2 1 0 2L8 21q-2 1-2-1Z"),
    ("pause", "M5 4h5v16H5zm9 0h5v16h-5z"),
    (
        "skip",
        "M4 4q0-1.5 1.5-.7L17 11q1.2 1 0 2L5.5 20.7Q4 21.5 4 20ZM18 4h3v16h-3Z",
    ),
    (
        "prev",
        "M20 4q0-1.5-1.5-.7L7 11q-1.2 1 0 2l11.5 7.7Q20 21.5 20 20ZM6 4H3v16h3Z",
    ),
    (
        "shuffle",
        "M16 3h5v5M4 20 21 3M21 16v5h-5M15 15l6 6M4 4l5 5",
    ),
    (
        "repeat",
        "M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3",
    ),
    (
        "repeat-one",
        "M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3M10.8 10.4l1.7-1.2v5.6",
    ),
    (
        "pin",
        "M14 3l7 7-3 .5-4.5 4.5.5 4-9-9 4 .5L13.5 6zM9.5 14.5 3 21",
    ),
    ("clock", "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l3 2"),
    ("check", "m5 12 4 4L19 6"),
    ("done", "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12l3 3 5-6"),
    (
        "question",
        "M5 4h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9l-5 3v-3a2 2 0 0 1-1-2V6a2 2 0 0 1 2-2ZM10 9a2 2 0 1 1 3 1.7q-1 .5-1 1.3m0 2v.1",
    ),
    (
        "shield",
        "M12 2q4 3 8 3v6q0 7-8 11Q4 18 4 11V5q4 0 8-3zM12 8v4m0 3v.1",
    ),
    (
        "branch",
        "M6 3v12m-3 3a3 3 0 1 0 6 0 3 3 0 1 0-6 0m12-12a3 3 0 1 0 6 0 3 3 0 1 0-6 0m3 3q0 9-9 9",
    ),
    ("file", "M5 3h9l5 5v13H5zM14 3v6h5M9 13h6m-6 4h4"),
    ("dots", "M5 12h.2m6.8 0h.2m6.8 0h.2"),
    (
        "clip",
        "m21 11-9 9a5.5 5.5 0 0 1-8-8l9-9a3.7 3.7 0 0 1 5.3 5.3l-9 9a1.9 1.9 0 0 1-2.7-2.7l8-8",
    ),
    (
        "image",
        "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2zM3 16l5-5 9 9M14 15l3-3 4 4M15 8.5h.2",
    ),
    ("send", "M12 20V4m-7 7 7-7 7 7"),
    ("stop", "M6 6h12v12H6z"),
    ("reset", "M3 12a9 9 0 1 0 3-6.6L3 9m0-6v6h6"),
    ("bell", "M6 9a6 6 0 0 1 12 0q0 6 3 8H3q3-2 3-8M10 21h4"),
    (
        "keys",
        "M3 5h18a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM6 9h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M6 12h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M8 15h8",
    ),
    (
        "wrap",
        "M3 6h18M3 12h15a3 3 0 0 1 0 6h-5m2-2-2 2 2 2M3 18h5",
    ),
    ("code", "m8 7-5 5 5 5M16 7l5 5-5 5"),
    (
        "terminal",
        "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2zM6 9l3 3-3 3M12 15h5",
    ),
    ("diff", "M5 3h14v18H5zM9 9h6m-3-3v6m-3 4h6"),
    ("inbox", "M7 3h10l5 11v6H2v-6zM2 14h6l2 3h4l2-3h6"),
    (
        "note",
        "M9 17V5l11-2v12M9 17a3 3 0 1 1-6 0 3 3 0 0 1 6 0m11-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0",
    ),
    ("bolt", "M13 2 4 14h7l-1 8 10-13h-7z"),
    (
        "settings",
        "M9.4 3 10 1.7h4L14.7 4l2.1.9 2.1-1 2.8 2.9-1.1 2 1 2.2 1 .4v3.1l-2.4.6-.8 2 1.1 2-2.8 2.8-2.1-1.1-2 .8L13 23h-3.4L9 20.9 7 20l-2.2 1-2.7-2.8 1.1-2-.9-2L1 13.7V10l2.1-.5.9-2.1-1-2.1 2.7-2.6 2 .9z M8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0",
    ),
    (
        "gear",
        "M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.7 1.7M17.3 17.3 19 19M5 19l1.7-1.7M17.3 6.7 19 5M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
    ),
    ("close", "M6 6l12 12M18 6 6 18"),
    (
        "spotify",
        "M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M6 9q7-2 12 1M7 12q6-1.5 10 1M8 15q5-1 8 1",
    ),
    (
        "folder",
        "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    ),
    (
        "open",
        "M13 4h7v7M20 4 9 15M9 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4",
    ),
    ("edit", "M4 16 16 4l4 4L8 20l-5 1zM14 6l4 4"),
    ("copy", "M8 8h13v13H8zM4 16H3V3h13v1"),
    ("search", "M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0M15 15l6 6"),
    (
        "chat",
        "M5 4h14q2 0 2 2v10q0 2-2 2H9l-5 3v-3q-2 0-2-2V6q0-2 3-2zM7 9h9M7 13h6",
    ),
    ("queue", "M4 6h16M4 12h9M4 18h6M17 13v8m-4-4h8"),
    (
        "layers",
        "M2 8l10-5 10 5-10 5zM2 12l10 5 10-5M2 16l10 5 10-5",
    ),
    (
        "edge",
        "M2 3h20M5 3v8a4 4 0 0 0 4 4h6a4 4 0 0 0 4-4V3M10 8h4",
    ),
    ("float", "M6 7h12a5 5 0 0 1 0 10H6A5 5 0 0 1 6 7zM10 12h4"),
    ("pulse", "M2 12h4l3-8 5 16 3-8h5"),
    ("dot", "M12 5a7 7 0 1 1 0 14 7 7 0 0 1 0-14"),
    ("circle", "M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0"),
];
pub(super) fn icon(name: &str, size: u32, color: Color) -> El<'static> {
    static HANDLES: OnceLock<HashMap<&str, svg::Handle>> = OnceLock::new();
    let handles=HANDLES.get_or_init(||PATHS.iter().map(|&(key,d)|{
        let solid=matches!(key,"play"|"pause"|"skip"|"prev"|"dot"|"stop"|"star");
        let weight=if key=="dots"{3.5}else{1.8};
        let fill=if solid{"white"}else{"none"};
        let data=format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path stroke="white" fill="{fill}" stroke-width="{weight}" stroke-linecap="round" stroke-linejoin="round" d="{d}"/></svg>"#);
        (key,svg::Handle::from_memory(data.into_bytes()))
    }).collect());
    svg(handles[name].clone())
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}
