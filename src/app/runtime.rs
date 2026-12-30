use super::*;
use iced::{Event, Subscription, futures::channel::mpsc, keyboard, window as win};
use raw_window_handle::RawWindowHandle;
use std::{path::PathBuf, sync::mpsc::Receiver, thread};

impl App {
    pub fn boot() -> (Self, Task<Msg>) {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let demo = args.iter().any(|s| s == "--demo");
        let settings = if demo {
            Settings {
                floating: args.iter().any(|s| s == "--floating"),
                liquid: args.iter().any(|s| s == "--liquid"),
                ..Settings::default()
            }
        } else {
            Settings::load()
        };
        let mut app = Self::empty(settings, demo);
        if demo {
            app.capture = args
                .windows(2)
                .find(|p| p[0] == "--capture")
                .map(|p| PathBuf::from(&p[1]));
        }
        let (tx, rx) = mpsc::unbounded();
        if demo {
            let scene = args
                .windows(2)
                .find(|p| p[0] == "--show")
                .and_then(|p| p[1].to_str())
                .unwrap_or("bar");
            crate::demo::setup(&mut app, scene, tx);
        } else {
            let (cmd, responses) = t3::spawn();
            app.t3 = Some(cmd);
            bridge("T3 updates", responses, tx.clone(), Msg::T3);
            let (cmd, snapshots) = sound::spawn();
            let _ = cmd.send(sound::Command::QuietCalls(app.settings.quiet_calls));
            app.sound = Some(cmd);
            bridge("Audio updates", snapshots, tx, |s| Msg::Audio(Arc::new(s)));
        }
        let handle = win::oldest().and_then(|id| {
            win::run(id, move |w| {
                let handle = match w.window_handle().map(|h| h.as_raw()) {
                    Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as usize,
                    _ => 0,
                };
                Msg::Ready(id, handle)
            })
        });
        (
            app,
            Task::batch([handle, Task::run(rx, std::convert::identity)]),
        )
    }
    pub(super) fn attach(&mut self, id: win::Id, hwnd: usize) -> Task<Msg> {
        if hwnd == 0 {
            return iced::exit();
        }
        self.window = Some(id);
        self.refresh_monitors();
        self.surface
            .attach(hwnd, self.settings.shortcut, !self.demo);
        if !self.demo {
            self.surface.talk_key(self.settings.talk);
        }
        // A saved demo image has no desktop behind it to blur.
        self.surface.set_glass(match self.capture {
            None => self.settings.look(),
            Some(_) => window::Look::Solid,
        });
        self.surface.animate = self.capture.is_none() && window::animations_enabled();
        let mut hover = window::Hover::default();
        let mut display = self.surface.display;
        let mut other_app = true;
        let watch = self.surface.watch();
        let (tx, rx) = mpsc::unbounded();
        thread::Builder::new()
            .name("Perch monitor".into())
            .spawn(move || {
                while !tx.is_closed() {
                    if let Some(event) = window::event() {
                        let _ = tx.unbounded_send(Msg::Native(event));
                    }
                    // Windows can briefly report no foreground window during
                    // activation. Only collapse once another app has focus.
                    let was = std::mem::replace(&mut other_app, window::other_foreground(hwnd));
                    if other_app && !was {
                        let _ = tx.unbounded_send(Msg::Blur);
                    }
                    if let Some(over) = hover.poll(&watch) {
                        let _ = tx.unbounded_send(Msg::Hover(over));
                    }
                    let next = watch.display();
                    if next != display {
                        if let Some(d) = next {
                            let _ = tx.unbounded_send(Msg::Display(d));
                        }
                        display = next;
                    }
                    thread::sleep(Duration::from_millis(85));
                }
            })
            .expect("monitor observer");
        let mut tasks = vec![Task::run(rx, std::convert::identity)];
        if self.capture.is_some() {
            tasks.push(Task::perform(
                async { tokio::time::sleep(Duration::from_millis(640)).await },
                |_| Msg::Capture,
            ));
        }
        if self.panel == Panel::Scratch {
            tasks.push(Self::focus_editor())
        }
        Task::batch(tasks)
    }
    pub fn subscriptions(&self) -> Subscription<Msg> {
        let events = iced::event::listen_with(|event, _, _| match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => Some(Msg::Back),
            Event::Window(win::Event::Unfocused) if window::has_foreground() => Some(Msg::Blur),
            Event::Window(win::Event::CloseRequested) => Some(Msg::Quit),
            Event::Window(win::Event::Rescaled(_)) => Some(Msg::Native(Native::Reposition)),
            _ => None,
        });
        let playing = self.audio.track.as_ref().is_some_and(|t| t.playing);
        let mut all = vec![events];
        if self.panel == Panel::Music && playing && self.capture.is_none() {
            all.push(iced::time::every(Duration::from_millis(500)).map(|_| Msg::Tick));
        }
        if self.listening() && !self.demo {
            all.push(iced::time::every(Duration::from_millis(30)).map(|_| Msg::TalkCheck));
        }
        if self.surface.gliding() {
            all.push(iced::time::every(Duration::from_millis(15)).map(|_| Msg::Glide));
        }
        Subscription::batch(all)
    }
    pub(super) fn screenshot(&self) -> Task<Msg> {
        if self.demo
            && let (Some(id), Some(path)) = (self.window, self.capture.clone())
        {
            // This update replaced the text that was drawn. Wait for the next
            // frame or the picture lacks it.
            let redraw = async { tokio::time::sleep(Duration::from_millis(150)).await };
            let shot = Task::perform(redraw, |_| ()).then(move |_| win::screenshot(id));
            return shot.map(move |shot| {
                let save = || -> anyhow::Result<()> {
                    let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
                    let mut encoder = png::Encoder::new(file, shot.size.width, shot.size.height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    let mut out = encoder.write_header()?;
                    out.write_image_data(&shot.rgba)?;
                    out.finish()?;
                    Ok(())
                };
                Msg::Saved(save().is_ok())
            });
        }
        Task::none()
    }
}

fn bridge<T: Send + 'static>(
    name: &str,
    rx: Receiver<T>,
    tx: mpsc::UnboundedSender<Msg>,
    wrap: impl Fn(T) -> Msg + Send + 'static,
) {
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            for item in rx {
                if tx.unbounded_send(wrap(item)).is_err() {
                    break;
                }
            }
        })
        .expect("event bridge");
}
