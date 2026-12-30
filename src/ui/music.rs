use super::controls::{track_slider, volume};
use super::models::hint;
use super::*;
use iced::widget::{column, tooltip::Position};
use perch::platform::sound::{CallApp, Repeat, Track};

fn clock(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A shuffle or repeat button. The plate marks it as on without relying on color.
fn mode(name: &str, help: &str, on: bool, command: Option<Command>) -> El<'static> {
    let fg = match (command.is_some(), on) {
        (false, _) => MUTED,
        (_, true) => GREEN,
        _ => SOFT,
    };
    let bg = if on { SPOTIFY } else { TRANSPARENT };
    let button = btn(
        container(icon(name, 17, fg)).center(34),
        command.map(Msg::Sound),
        bg,
    )
    .padding(0);
    hint(button, help, Position::Bottom)
}

fn skip(name: &str, help: &str, enabled: bool, command: Command) -> El<'static> {
    let button = btn(
        container(icon(name, 19, if enabled { INK } else { MUTED })).center(38),
        enabled.then_some(Msg::Sound(command)),
        TRANSPARENT,
    )
    .padding(0);
    hint(button, help, Position::Bottom)
}

impl App {
    pub(super) fn cover(&self, large: bool, side: u32) -> El<'_> {
        match &self.cover {
            Some(cover) => iced::widget::image(if large { &cover.large } else { &cover.small })
                .width(side)
                .height(side)
                .into(),
            None => fill(
                icon("note", side * 3 / 5, GREEN),
                SPOTIFY,
                if large { 12 } else { 7 },
            )
            .center(side)
            .into(),
        }
    }

    pub(super) fn music(&self) -> El<'_> {
        let open = action(
            "open",
            "Open Spotify",
            Msg::Sound(Command::OpenSpotify),
            PLATE,
            SOFT,
        );
        let Some(track) = &self.audio.track else {
            return container(column![
                header("Music", Msg::Close, None),
                empty(
                    "spotify",
                    "Nothing from Spotify yet",
                    "Play something in the Spotify desktop app and it will appear here.",
                    Some(open),
                )
            ])
            .padding([15, 18])
            .into();
        };
        let transport = row![
            mode(
                "shuffle",
                match track.shuffle {
                    Some(true) => "Shuffle is on",
                    Some(false) => "Shuffle is off",
                    None => "Shuffle unavailable",
                },
                track.shuffle == Some(true),
                track.shuffle.map(|on| Command::Shuffle(!on)),
            ),
            skip("prev", "Previous", track.previous, Command::Previous),
            btn(
                container(icon(if track.playing { "pause" } else { "play" }, 19, DARK)).center(44),
                Some(Msg::Sound(Command::PlayPause)),
                LILAC,
            )
            .padding(0),
            skip("skip", "Next", track.next, Command::Next),
            mode(
                if track.repeat == Some(Repeat::One) {
                    "repeat-one"
                } else {
                    "repeat"
                },
                match track.repeat {
                    Some(Repeat::Off) => "Repeat is off",
                    Some(Repeat::All) => "Repeating all",
                    Some(Repeat::One) => "Repeating this song",
                    None => "Repeat unavailable",
                },
                matches!(track.repeat, Some(Repeat::All | Repeat::One)),
                track.repeat.map(|mode| Command::Repeat(mode.next())),
            ),
        ]
        .spacing(9)
        .align_y(Center);
        let about = column![
            line(short(&track.title, 60), 17, INK).font(HEAVY),
            line(short(&track.artist, 70), 13, SOFT),
            match self.audio.call {
                Some(CallApp::Teams) => line("Paused for your Teams call", 12, AMBER),
                Some(CallApp::Discord) => line("Turned down for your Discord call", 12, AMBER),
                None => line(short(&track.album, 70), 12, MUTED),
            },
            Space::new().height(Fill),
            transport
        ]
        .spacing(3)
        .height(128);
        let mut body = column![
            header("Music", Msg::Close, Some(open)),
            row![
                self.cover(true, 128),
                container(about).clip(true).width(Fill)
            ]
            .spacing(17)
        ]
        .spacing(14);
        body = body.push(self.timeline(track)).push(rule());
        body = body.push(match self.audio.spotify_volume() {
            Some(app) => volume("Spotify volume", app.level, move |level| {
                Command::SetApp(app.id.clone(), level)
            }),
            None => container(label(
                "Volume appears after Spotify plays on this output.",
                12,
                MUTED,
            ))
            .padding([6, 5])
            .into(),
        });
        container(body)
            .padding([15, 18])
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn timeline(&self, track: &Track) -> El<'_> {
        let Some(line) = track.timeline else {
            return container(label("No position from Spotify.", 12, MUTED))
                .height(24)
                .into();
        };
        let song = track.key();
        let at = self
            .scrub
            .filter(|(held, _)| *held == song)
            .map_or_else(
                || track.position(chrono::Utc::now().timestamp_millis()),
                |(_, at)| at,
            )
            .min(line.duration);
        let time = |ms, side| label(clock(ms), 12, SOFT).width(46).align_x(side);
        let bar: El<'_> = if line.seekable {
            track_slider(0..=line.duration, at, move |at| Msg::Scrub(song, at))
                .step(1000_u32)
                .on_release(Msg::Seek)
                .into()
        } else {
            iced::widget::progress_bar(0. ..=line.duration as f32, at as f32)
                .girth(5)
                .style(|_| iced::widget::progress_bar::Style {
                    background: LINE.into(),
                    bar: LILAC.into(),
                    border: Border::default().rounded(4),
                })
                .into()
        };
        row![time(at, iced::Left), bar, time(line.duration, iced::Right)]
            .spacing(8)
            .align_y(Center)
            .height(24)
            .into()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock_covers_songs_and_long_podcasts() {
        assert_eq!(super::clock(0), "0:00");
        assert_eq!(super::clock(209_640), "3:29");
        assert_eq!(super::clock(3_725_000), "1:02:05");
    }
}
