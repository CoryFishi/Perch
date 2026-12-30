#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod demo;
mod settings;
mod ui;

use app::App;
use iced::{Font, Size, Theme, window};
use perch::platform::window::icon_rgba;

// The UI only schedules timers and small messages. T3 and Core Audio own
// independent blocking workers, so an event thread per logical CPU is wasteful.
struct UiExecutor(tokio::runtime::Runtime);
impl iced::Executor for UiExecutor {
    fn new() -> std::io::Result<Self> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("Perch events")
            .enable_all()
            .build()
            .map(Self)
    }
    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        drop(self.0.spawn(future));
    }
    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }
    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.0.enter();
        f()
    }
}

fn diagnose() {
    let (_commands, snapshots) = perch::platform::sound::spawn();
    println!("Perch {}", env!("CARGO_PKG_VERSION"));
    match perch::t3::inventory() {
        Ok((projects, threads, models, requests, environments)) => println!(
            "T3 connected. {environments} environments. On this PC, {projects} projects, {threads} listed threads, {models} model choices, {requests} pending requests."
        ),
        Err(_) => println!("T3 is offline or read-only access is unavailable."),
    }
    if let Ok(snapshot) = snapshots.recv_timeout(std::time::Duration::from_secs(5)) {
        println!(
            "Windows audio. {} outputs, {} apps, master readable {}, mic readable {}, Spotify session {}.",
            snapshot.outputs.len(),
            snapshot.apps.len(),
            snapshot.master.is_some(),
            snapshot.mic_muted.is_some(),
            snapshot.track.is_some()
        )
    } else {
        println!("Windows audio is unavailable.")
    }
    match perch::platform::sound::detect_calls() {
        Some(calls) => println!("Calls. Teams {}, Discord {}.", calls.teams, calls.discord),
        None => println!("Calls are unavailable."),
    }
}

fn main() -> iced::Result {
    if std::env::args_os().any(|s| s == "--diagnose") {
        diagnose();
        return Ok(());
    }
    let demo = std::env::args_os().any(|s| s == "--demo");
    let _instance = if demo {
        None
    } else if let Some(instance) = perch::platform::window::Instance::acquire() {
        Some(instance)
    } else {
        return Ok(());
    };
    let options = window::Settings {
        size: Size::new(462., 46.),
        resizable: false,
        decorations: false,
        visible: false,
        transparent: true,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        icon: window::icon::from_rgba(icon_rgba(), 32, 32).ok(),
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            drag_and_drop: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let result = iced::application(App::boot, App::update, App::view)
        .title(if demo { "Perch demo" } else { "Perch" })
        .theme(|_: &App| Theme::Dark)
        .style(|app, _| iced::theme::Style {
            background_color: if app.capture.is_some() {
                iced::Color::BLACK
            } else {
                iced::Color::TRANSPARENT
            },
            text_color: iced::Color::WHITE,
        })
        .executor::<UiExecutor>()
        .font(ui::ICONS)
        .default_font(Font::with_name("Segoe UI"))
        .window(options)
        .subscription(App::subscriptions)
        .run();
    perch::platform::sound::finish();
    result
}
