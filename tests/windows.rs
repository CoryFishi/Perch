//! Local, opt-in OS tests on an inactive desktop. Inputs are posted only to the exact child process window.
//! Run with no other Perch instance open. No desktop input injection is used.
#![cfg(windows)]
use std::{
    path::PathBuf,
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::*,
        UI::{
            HiDpi::{GetDpiForSystem, GetDpiForWindow},
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

use perch::t3 as transport;
#[path = "support/nightly.rs"]
mod nightly;
static WINDOWS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[path = "support/desktop.rs"]
mod desktop;
use desktop::Desktop;

struct Running {
    process: desktop::Process,
    hwnd: HWND,
    base: PathBuf,
    scale: f32,
}
struct ByPid {
    pid: u32,
    result: HWND,
    any: bool,
}
unsafe extern "system" fn find(hwnd: HWND, data: isize) -> i32 {
    // SAFETY: data is the exclusive pointer passed to synchronous EnumWindows below.
    unsafe {
        let info = &mut *(data as *mut ByPid);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == info.pid {
            info.any = true;
        }
        if pid == info.pid && IsWindowVisible(hwnd) != 0 {
            let mut s = [0; 40];
            let n = GetWindowTextW(hwnd, s.as_mut_ptr(), 40);
            if n > 0
                && matches!(
                    String::from_utf16_lossy(&s[..n as usize]).as_str(),
                    "Perch" | "Perch demo"
                )
            {
                info.result = hwnd;
                return 0;
            }
        }
    }
    1
}
impl Running {
    fn start(desktop: &Desktop, server: Option<&nightly::Isolated>, demo: bool) -> Self {
        let base = std::env::temp_dir().join(format!("perch-native-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();
        let process = if let Some(s) = server {
            // LOCALAPPDATA is used to locate Nightly. Keep both Perch's writable
            // preferences and every T3 path in the disposable home.
            assert!(s.base.join("perch-test-only").is_file());
            assert_eq!(transport::local_port(&s.base).unwrap(), s.port);
            desktop.launch(
                demo,
                &[
                    ("T3CODE_HOME", &s.base),
                    ("PERCH_CONFIG_DIR", &s.base.join("Local/Perch")),
                    ("USERPROFILE", &s.base),
                    ("HOME", &s.base),
                ],
            )
        } else {
            desktop.launch(
                demo,
                &[
                    ("LOCALAPPDATA", &base),
                    ("PERCH_CONFIG_DIR", &base.join("Perch")),
                    ("T3CODE_HOME", &base.join("offline")),
                ],
            )
        };
        let mut child = Self {
            process,
            hwnd: null_mut(),
            base,
            scale: 1.0,
        };
        let mut target = ByPid {
            pid: child.process.id,
            result: null_mut(),
            any: false,
        };
        let start = Instant::now();
        while target.result.is_null() && start.elapsed() < Duration::from_secs(10) {
            assert!(!child.process.finished(), "Perch exited before opening");
            // SAFETY: the callback is synchronous and receives a valid pointer through the call.
            unsafe {
                EnumWindows(Some(find), &mut target as *mut ByPid as isize);
            }
            sleep(Duration::from_millis(40))
        }
        assert!(
            !target.result.is_null(),
            "No visible bar on test desktop. Child window created: {}.",
            target.any
        );
        child.hwnd = target.result;
        // SAFETY: reading the scale of the verified child window.
        child.scale = unsafe { GetDpiForWindow(child.hwnd) } as f32 / 96.;
        child.size(462, 46);
        child
    }
    fn post(&self, event: u32, w: usize, l: isize) {
        // SAFETY: messages go only to our own test child's window, no borrowed buffers.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.hwnd, &mut pid);
            assert_eq!(pid, self.process.id);
            assert_ne!(PostMessageW(self.hwnd, event, w, l), 0)
        }
    }
    fn rect(&self) -> RECT {
        let mut rect = RECT::default();
        // SAFETY: the rect output is owned by this frame.
        unsafe { assert_ne!(GetWindowRect(self.hwnd, &mut rect), 0) }
        rect
    }
    #[track_caller]
    fn size(&self, w: i32, h: i32) {
        let start = Instant::now();
        loop {
            let rect = self.rect();
            let actual = (rect.right - rect.left, rect.bottom - rect.top);
            if actual == (self.px(w), self.px(h)) {
                sleep(Duration::from_millis(170));
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "Expected {w}×{h}, got {actual:?}"
            );
            sleep(Duration::from_millis(35));
        }
    }
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    fn click(&self, x: i32, y: i32) {
        let xy = (self.px(x) | (self.px(y) << 16)) as isize;
        // On an inactive desktop software-rendered panels can miss the next
        // press if it arrives before the hover or navigation frame is drawn.
        self.post(WM_MOUSEMOVE, 0, xy);
        sleep(Duration::from_millis(140));
        self.post(WM_LBUTTONDOWN, 1, xy);
        sleep(Duration::from_millis(90));
        self.post(WM_LBUTTONUP, 0, xy);
        sleep(Duration::from_millis(450))
    }
    fn enter_text_and_send(&self) {
        self.keys(b"TEST\r");
    }
    fn keys(&self, keys: &[u8]) {
        // Leave time for first paint, and for Windows to translate each
        // WM_KEYDOWN to WM_CHAR before we queue a second keyboard message.
        sleep(Duration::from_millis(450));
        let mut pid = 0;
        // SAFETY: query our own test window and check its owner before joining.
        let tid = unsafe { GetWindowThreadProcessId(self.hwnd, &mut pid) };
        assert_eq!(pid, self.process.id);
        let _input = desktop::Input::connect(tid);
        for &key in keys {
            // SAFETY: fixed test virtual keys, no pointers or application state.
            let scan = unsafe { MapVirtualKeyW(key.into(), MAPVK_VK_TO_VSC) } as isize;
            assert_ne!(scan, 0);
            let vk = usize::from(key);
            self.post(WM_KEYDOWN, vk, (scan << 16) | 1);
            sleep(Duration::from_millis(140));
            self.post(WM_KEYUP, vk, (scan << 16) | 0xc0000001);
            sleep(Duration::from_millis(35));
        }
    }
    fn escape(&self) {
        self.post(WM_KEYDOWN, 27, 0x00010001);
        self.post(WM_KEYUP, 27, 0xc0010001);
        sleep(Duration::from_millis(150));
    }
    fn wait_for_pill(&self) {
        // Switching the layout changes the region while the Settings window
        // keeps its size. Wait for the gap to exist before navigating back.
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            // SAFETY: this temporary region is released before testing the result.
            let detached = unsafe {
                let region = CreateRectRgn(0, 0, 1, 1);
                assert!(!region.is_null());
                let ready = GetWindowRgn(self.hwnd, region) != 0
                    && PtInRegion(region, self.px(238), self.px(20)) != 0
                    && PtInRegion(region, self.px(238), self.px(50)) == 0
                    && PtInRegion(region, self.px(238), self.px(72)) != 0;
                DeleteObject(region);
                ready
            };
            if detached {
                break;
            }
            assert!(Instant::now() < deadline, "Floating layout was not applied");
            sleep(Duration::from_millis(32))
        }
    }
    fn verify_shape(&self) {
        // SAFETY: reads the window region into a new local handle, released at the end.
        unsafe {
            let region = CreateRectRgn(0, 0, 1, 1);
            assert_ne!(GetWindowRgn(self.hwnd, region), 0);
            let inside = |x, y| PtInRegion(region, self.px(x), self.px(y)) != 0;
            assert!(inside(400, 22) && !inside(100, 22) && !inside(400, 50) && inside(100, 104));
            DeleteObject(region);
        }
    }
    fn exit(&mut self) {
        self.post(WM_CLOSE, 0, 0);
        let start = Instant::now();
        while !self.process.finished() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Window did not close"
            );
            sleep(Duration::from_millis(75))
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.process.finish();
        // Remove the two known paths only if this test created them.
        for name in ["settings.json", "settings.tmp"] {
            let _ = std::fs::remove_file(self.base.join("Perch").join(name));
        }
        let _ = std::fs::remove_dir(self.base.join("Perch"));
        let _ = std::fs::remove_dir(&self.base);
    }
}

fn shortcut_available() -> bool {
    // SAFETY: ephemeral thread registration with immediate release. This
    // verifies ownership without synthesizing a global keyboard event.
    unsafe {
        let free = RegisterHotKey(
            null_mut(),
            14417,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE as u32,
        ) != 0;
        if free {
            assert_ne!(UnregisterHotKey(null_mut(), 14417), 0);
        }
        free
    }
}

#[test]
#[ignore = "exercises project and environment controls on an inactive desktop"]
fn native_project_navigation() {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let desktop = Desktop::create();
    let mut sample = Running::start(&desktop, None, true);
    sample.click(29, 21);
    sample.size(502, 606);
    // Select a project through the environment, launch its composer, then
    // browse both pickers and return to the ordinary Scratch shortcut.
    sample.click(92, 150);
    sample.click(95, 195); // The first desktop environment, no local launch.
    sample.escape();
    sample.size(502, 606);
    sample.click(111, 127);
    sample.click(96, 238);
    sample.click(392, 73);
    sample.size(502, 428);
    sample.click(110, 122);
    sample.size(502, 510);
    sample.click(105, 266); // The second cached machine from the composer.
    sample.escape();
    sample.size(502, 510);
    sample.click(110, 127);
    sample.click(87, 166);
    sample.size(502, 428);
    sample.click(35, 75);
    sample.size(502, 606);
    sample.click(335, 150);
    sample.click(119, 191);
    sample.click(335, 150);
    sample.click(470, 239);
    sample.size(502, 428);
    sample.click(362, 122);
    sample.size(502, 510);
    sample.escape();
    sample.size(502, 428);
    // Choose a model, reasoning and permissions in one visit.
    sample.click(350, 391);
    sample.size(678, 510);
    sample.click(97, 355);
    sample.size(678, 510);
    sample.click(334, 229);
    sample.size(678, 510);
    sample.click(557, 306); // Extra High
    sample.size(678, 510);
    sample.click(358, 476); // Ask first
    sample.size(678, 510);
    sample.click(538, 476); // Auto
    sample.size(678, 510);
    sample.click(637, 78); // Done
    sample.size(502, 428);
    sample.click(350, 391);
    sample.size(678, 510);
    sample.escape();
    sample.size(502, 428);
    sample.click(35, 75);
    sample.size(502, 606);
    sample.escape();
    sample.size(462, 46);
    sample.exit();
}

#[test]
#[ignore = "opens a short-lived demo bar on a separate desktop"]
fn native_demo_controls() {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let desktop = Desktop::create();
    let mut sample = Running::start(&desktop, None, true);
    sample.click(29, 21);
    sample.size(502, 606);
    sample.click(392, 73);
    sample.size(502, 428);
    sample.enter_text_and_send();
    // One Escape from model settings returns to the running thread.
    sample.size(502, 606);
    sample.click(290, 569);
    sample.escape();
    sample.size(502, 606);
    sample.escape();
    sample.size(502, 606);
    sample.escape();
    sample.size(462, 46);
    sample.click(403, 22);
    sample.size(486, 514);
    sample.click(225, 227); // Only the demo mixer receives these mic toggles.
    sample.click(225, 227);
    sample.escape();
    sample.size(462, 46);
    sample.click(28, 22);
    sample.size(502, 606);
    sample.click(472, 71);
    sample.size(476, 604);
    sample.click(331, 157);
    sample.wait_for_pill();
    sample.escape();
    sample.size(800, 626);
    sample.verify_shape();
    sample.exit();
}

#[test]
#[ignore = "opens a short-lived demo bar on a separate desktop"]
fn native_bar_tucks_away() {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let desktop = Desktop::create();
    let mut sample = Running::start(&desktop, None, true);
    let point = |sample: &Running, x: i32, y: i32| {
        let xy = (sample.px(x) & 0xffff) | (sample.px(y) << 16);
        sample.post(WM_MOUSEMOVE, 0, xy as isize);
    };
    for (chip, w, h) in [(346, 462, 6), (410, 104, 18)] {
        sample.click(28, 22);
        sample.size(502, 606);
        sample.click(472, 71);
        sample.size(476, 604);
        sample.click(chip, 303);
        sample.escape();
        sample.size(502, 606);
        sample.escape();
        sample.size(w, h);
        point(&sample, w / 2, 2);
        sample.size(462, 46);
        // Still out while the mouse is on it.
        sleep(Duration::from_millis(600));
        sample.size(462, 46);
        point(&sample, 230, 300);
        sample.size(w, h);
        point(&sample, w / 2, 2);
        sample.size(462, 46);
    }
    // A floating bar rests on the screen edge and drops to its usual place.
    let top = sample.rect().top;
    sample.click(28, 22);
    sample.size(502, 606);
    sample.click(472, 71);
    sample.size(476, 604);
    sample.click(331, 157);
    sample.wait_for_pill();
    sample.click(346, 311);
    sample.escape();
    sample.size(800, 626);
    sample.escape();
    sample.size(462, 6);
    assert_eq!(sample.rect().top, top);
    point(&sample, 231, 2);
    let mut steps = vec![];
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        let r = sample.rect();
        let now = (r.top - top, r.bottom - r.top);
        if steps.last().is_none_or(|(_, s)| *s != now) {
            steps.push((start.elapsed().as_millis(), now));
        }
        sleep(Duration::from_millis(1));
    }
    println!("Slide: {steps:?}");
    sample.size(462, 46);
    assert_eq!(sample.rect().top, top + sample.px(12));
    sample.exit();
}

#[test]
#[ignore = "opens a short-lived Windows bar with isolated state"]
fn native_bar_controls() {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: reads only the two known top-level titles.
    unsafe {
        assert!(
            FindWindowW(null_mut(), w!("Perch")).is_null(),
            "Quit the active Perch instance before running"
        );
    }
    let desktop = Desktop::create();
    let available = shortcut_available();
    let mut offline = Running::start(&desktop, None, false);
    if available {
        assert!(!shortcut_available(), "Perch did not register its shortcut");
        println!("Verified global Ctrl+Alt+Space registration");
    } else {
        println!("Ctrl+Alt+Space already belongs to another app");
    }
    // Use a targeted hotkey message and tray callback, never a system-wide keypress.
    let prior = unsafe { GetForegroundWindow() };
    offline.post(WM_HOTKEY, 19170, 0x00200003);
    offline.size(502, 428);
    assert!(
        !offline.base.join("offline").exists(),
        "Composing should leave T3 alone"
    );
    let focused = unsafe { GetForegroundWindow() == offline.hwnd };
    offline.escape();
    offline.size(462, 46);
    if focused && !prior.is_null() {
        assert_ne!(
            unsafe { GetForegroundWindow() },
            offline.hwnd,
            "Escape should return focus to the previous app"
        );
    }
    offline.post(WM_APP + 601, 731, WM_LBUTTONUP as isize);
    offline.size(502, 606);
    assert!(!offline.base.join("offline").exists());
    offline.exit();
    if available {
        assert!(shortcut_available(), "Shortcut was not released on exit")
    }
}

#[test]
#[ignore = "launches the real Perch UI against a disposable Nightly backend"]
fn native_scratch_to_offline_provider() -> anyhow::Result<()> {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let server = nightly::Isolated::start()?;
    let desktop = Desktop::create();
    let mut ui = Running::start(&desktop, Some(&server), false);
    assert!(transport::can_connect(&server.base));
    assert_eq!(transport::local_port(&server.base)?, server.port);
    assert!(server.base.join("perch-test-only").exists());
    ui.post(WM_HOTKEY, 19170, 0x00200003);
    ui.size(502, 428);
    ui.enter_text_and_send();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if server.events().lines().any(|s| s == "turn/start") {
            break;
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "The native prompt did not reach the test provider"
        );
        sleep(Duration::from_millis(120))
    }
    ui.size(502, 606);
    ui.escape();
    ui.escape();
    ui.size(462, 46);

    // Only the marked Nightly fixture supports posted pointer events on the
    // inactive desktop. Confirm each icon choice preserves the saved model.
    let path = server.base.join("Local/Perch/settings.json");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    assert_eq!(saved["agent_icon"], "pip");
    ui.click(30, 21);
    ui.size(502, 606);
    ui.click(470, 74);
    ui.size(476, 604);
    for (y, expected) in [(236, "byte"), (301, "scout"), (366, "owl"), (171, "pip")] {
        ui.click(130, 223);
        ui.click(170, y);
        let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        assert_eq!(settings["agent_icon"], expected);
        assert_eq!(settings["last_model"], saved["last_model"]);
    }
    ui.exit();
    let events = server.events();
    assert_eq!(events.lines().filter(|s| *s == "turn/start").count(), 1);
    assert!(events.contains("fixture received exact keyboard text"));
    assert!(
        events.contains("fixture permissions auto"),
        "Scratch should start in Auto"
    );
    println!("Real composer delivered one exact prompt in Auto mode to the offline provider.");
    Ok(())
}

/// The file picker opened by the child, once its name field exists.
fn picker(pid: u32) -> HWND {
    const NAME: i32 = 1148;
    let mut dialog = null_mut();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        // SAFETY: walks top-level windows of this thread's desktop and keeps
        // only a dialog that belongs to the test child.
        unsafe {
            dialog = FindWindowExW(null_mut(), dialog, w!("#32770"), w!("Attach files"));
            let mut owner = 0;
            GetWindowThreadProcessId(dialog, &mut owner);
            if !dialog.is_null() && owner == pid && !GetDlgItem(dialog, NAME).is_null() {
                return dialog;
            }
        }
        sleep(Duration::from_millis(100));
    }
    panic!("The file picker did not open");
}

#[test]
#[ignore = "attaches a synthetic file through the Windows picker on an inactive desktop"]
fn native_attachment_to_offline_provider() -> anyhow::Result<()> {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let server = nightly::Isolated::start()?;
    let notes = server.base.join("notes.md");
    std::fs::write(&notes, "synthetic notes")?;
    let desktop = Desktop::create();
    let mut ui = Running::start(&desktop, Some(&server), false);
    sleep(Duration::from_secs(2));
    ui.post(WM_HOTKEY, 19170, 0x00200003);
    ui.size(502, 428);
    ui.click(38, 391); // Attach
    let dialog = picker(ui.process.id);
    sleep(Duration::from_millis(600));
    let path: Vec<u16> = notes.to_str().unwrap().encode_utf16().chain([0]).collect();
    // SAFETY: the dialog belongs to the test child and Windows copies the text.
    unsafe {
        let combo = GetDlgItem(GetDlgItem(dialog, 1148), 1148);
        let name = FindWindowExW(combo, null_mut(), w!("Edit"), null_mut());
        assert!(!name.is_null());
        SendMessageW(name, WM_SETTEXT, 0, path.as_ptr() as isize);
        PostMessageW(GetDlgItem(dialog, IDOK), BM_CLICK, 0, 0);
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    // SAFETY: only asks whether the dialog still exists.
    while unsafe { IsWindow(dialog) } != 0 {
        anyhow::ensure!(Instant::now() < deadline, "The picker stayed open");
        sleep(Duration::from_millis(100));
    }
    sleep(Duration::from_millis(600));
    ui.size(502, 428); // Choosing a file leaves the draft open.
    ui.click(462, 391); // Start
    let deadline = Instant::now() + Duration::from_secs(18);
    while !server.events().contains("fixture received the notes file") {
        anyhow::ensure!(Instant::now() < deadline, "The file did not arrive");
        sleep(Duration::from_millis(120));
    }
    ui.size(502, 606);
    ui.exit();
    assert_eq!(server.events().matches("turn/start").count(), 1);
    Ok(())
}

#[test]
#[ignore = "clicks Start with a selected project and secondary offline account"]
fn native_project_and_profile_to_offline_provider() -> anyhow::Result<()> {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let server = nightly::Isolated::start_with_profiles(nightly::Isolated::fresh_home(), true)?;
    server.add_project()?;
    // Use the earlier settings format in the isolated profile to exercise migration.
    let prefs = server.base.join("Local/Perch/settings.json");
    std::fs::create_dir_all(prefs.parent().unwrap())?;
    std::fs::write(&prefs, br#"{"floating":true,"chime":false,"shortcut":0}"#)?;
    let desktop = Desktop::create();
    let mut ui = Running::start(&desktop, Some(&server), false);
    assert_eq!(transport::local_port(&server.base)?, server.port);
    let (x, y) = (302, 8);
    // Let Nightly publish its initial catalog. No app or input is activated on the user's desktop.
    sleep(Duration::from_secs(2));
    ui.post(WM_HOTKEY, 19170, 0x00200003);
    ui.size(800, 626);
    ui.click(x + 120, y + 124); // Environment
    ui.size(800, 626);
    ui.click(x + 119, y + 130); // This PC
    ui.click(x + 110, y + 215); // Sample project, below Scratch
    ui.size(800, 626);
    ui.click(x + 350, 589); // Model
    let picker = (976, 626);
    ui.size(picker.0, picker.1);
    ui.keys(b"SEC PERCH");
    ui.click(x + 350, y + 196); // Shared model on the secondary profile
    ui.size(picker.0, picker.1);
    ui.click(x + 565, y + 307); // Extra High
    ui.size(picker.0, picker.1);
    ui.click(x + 356, picker.1 - 34); // Ask first
    ui.size(picker.0, picker.1);
    ui.click(x + 635, y + 77); // Done
    ui.size(800, 626);
    ui.keys(b"TEST");
    ui.click(x + 462, 589); // Start
    let deadline = Instant::now() + Duration::from_secs(18);
    while !server.secondary_events().contains("turn/start") {
        anyhow::ensure!(
            !server.events().contains("turn/start"),
            "The default account received the prompt"
        );
        anyhow::ensure!(
            Instant::now() < deadline,
            "The selected account did not receive a prompt"
        );
        sleep(Duration::from_millis(120));
    }
    ui.size(800, 626);
    ui.exit();
    let events = server.secondary_events();
    assert_eq!(events.lines().filter(|s| *s == "turn/start").count(), 1);
    assert!(events.contains("fixture received exact keyboard text"));
    assert!(events.contains("fixture received expected project folder"));
    assert!(
        events.contains("fixture effort xhigh"),
        "The provider did not receive Extra High."
    );
    assert!(
        events.contains("fixture permissions ask first"),
        "Explicit permission choice was lost"
    );
    assert!(!server.events().contains("turn/start"));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&prefs)?)?;
    assert_eq!(saved["last_model"]["provider"], "perch-secondary");
    assert_eq!(saved["last_model"]["model"], "perch-fixture");
    assert_eq!(saved["last_model"]["reasoning"]["value"], "xhigh");
    assert_eq!(saved["agent_icon"], "pip");
    assert_eq!(saved["floating"], true);
    assert_eq!(saved["chime"], false);
    assert!(!saved.to_string().contains("TEST"));
    assert!(!saved.to_string().contains("approval-required"));

    // Relaunch the executable and start a fresh Scratch without opening the picker.
    let mut restored = Running::start(&desktop, Some(&server), false);
    restored.post(WM_HOTKEY, 19170, 0x00200003);
    restored.size(800, 626);
    restored.enter_text_and_send();
    let deadline = Instant::now() + Duration::from_secs(18);
    while server
        .secondary_events()
        .matches("fixture effort xhigh")
        .count()
        < 2
    {
        anyhow::ensure!(
            !server.events().contains("turn/start"),
            "Wrong profile after restart"
        );
        anyhow::ensure!(
            Instant::now() < deadline,
            "The restored account did not receive Extra High"
        );
        sleep(Duration::from_millis(100));
    }
    restored.exit();
    let events = server.secondary_events();
    assert_eq!(events.matches("fixture permissions auto").count(), 1);
    assert_eq!(events.matches("fixture permissions ask first").count(), 1);
    assert_eq!(
        events
            .matches("fixture received exact keyboard text")
            .count(),
        2
    );
    assert!(!server.events().contains("turn/start"));
    println!(
        "Restored the exact profile, model and Extra High after restarting. The new Scratch returned to Auto."
    );
    Ok(())
}

#[test]
#[ignore = "real Perch with two linked, isolated Nightly profiles and offline providers"]
fn native_remote_scratch_and_project() -> anyhow::Result<()> {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let local = nightly::Isolated::start()?;
    let peer = nightly::Isolated::start_with_profiles(nightly::Isolated::fresh_home(), true)?;
    peer.add_project()?;
    local.link_to(&peer, "auto")?;
    let desktop = Desktop::create();
    let mut ui = Running::start(&desktop, Some(&local), false);
    sleep(Duration::from_secs(2));
    ui.post(WM_HOTKEY, 19170, 0x00200003);
    ui.size(502, 428);
    ui.click(115, 124); // Environment
    ui.size(502, 510);
    ui.click(120, 202); // Linked test machine
    sleep(Duration::from_secs(2));
    ui.click(401, 73); // + Scratch
    ui.size(502, 428);
    ui.enter_text_and_send();
    let wait_for_turn = |secondary: bool| -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(18);
        loop {
            let events = if secondary {
                peer.secondary_events()
            } else {
                peer.events()
            };
            anyhow::ensure!(
                !local.events().contains("turn/start"),
                "Prompt landed on the local server"
            );
            if events.contains("fixture received exact remote keyboard text") {
                anyhow::ensure!(events.contains("fixture permissions ask first"));
                anyhow::ensure!(
                    events.contains("fixture received expected project folder") == secondary
                );
                if secondary {
                    anyhow::ensure!(events.contains("fixture effort xhigh"));
                }
                return Ok(());
            }
            anyhow::ensure!(
                Instant::now() < deadline,
                "No remote prompt, secondary = {secondary}"
            );
            sleep(Duration::from_millis(100));
        }
    };
    wait_for_turn(false)?;
    ui.size(502, 606); // Machine page with confirmation, no local chat or focus change.
    ui.click(435, 212); // New on the sample project below the receipt
    ui.size(502, 428);
    ui.click(350, 391); // Model
    ui.size(678, 510);
    ui.keys(b"SEC PERCH");
    ui.click(350, 196);
    ui.click(565, 307); // Extra High
    ui.click(632, 76);
    ui.size(502, 428);
    ui.keys(b"TEST");
    ui.click(462, 391); // Start
    wait_for_turn(true)?;
    ui.size(502, 606);
    ui.exit();
    assert_eq!(peer.events().matches("turn/start").count(), 1);
    assert_eq!(peer.secondary_events().matches("turn/start").count(), 1);
    assert!(!local.events().contains("turn/start"));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(
        local.base.join("Local/Perch/settings.json"),
    )?)?;
    let id = std::fs::read_to_string(peer.base.join("userdata/environment-id"))?;
    assert_eq!(
        saved["remote_models"][id.trim()]["provider"],
        "perch-secondary"
    );
    assert_eq!(
        saved["remote_models"][id.trim()]["reasoning"]["value"],
        "xhigh"
    );
    assert!(saved["last_model"].is_null());
    assert!(!saved.to_string().to_lowercase().contains("test"));
    Ok(())
}

#[test]
#[ignore = "renders simulated examples on a separate desktop"]
fn native_rendered_panels() {
    let _lock = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    let desktop = Desktop::create();
    // SAFETY: the private desktop has no foreground app, so it uses primary DPI.
    let scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
    let px = |v: u32| (v as f32 * scale).round() as u32;
    for (scene, width, height) in [
        ("bar", 462, 46),
        ("working", 462, 46),
        ("sliver", 462, 6),
        ("float-sliver", 462, 6),
        ("tab", 104, 18),
        ("float-tab", 104, 18),
        ("idle", 462, 46),
        ("agents", 476, 604),
        ("scratch", 502, 428),
        ("list", 502, 606),
        ("activity", 502, 606),
        ("projects", 502, 606),
        ("environments", 502, 606),
        ("choose-environment", 502, 510),
        ("desktop-projects", 502, 606),
        ("float-desktop-projects", 800, 626),
        ("remote-project", 502, 428),
        ("remote-model", 678, 510),
        ("remote-started", 502, 606),
        ("remote-offline", 502, 606),
        ("filtered", 502, 606),
        ("project", 502, 510),
        ("model", 678, 510),
        ("reasoning", 678, 510),
        ("effort", 502, 606),
        ("permissions", 678, 510),
        ("unrestricted", 502, 428),
        ("persistent", 502, 428),
        ("followup", 502, 606),
        ("chat", 502, 606),
        ("reply", 502, 606),
        ("attached", 502, 606),
        ("dictating", 502, 606),
        ("selected", 502, 428),
        ("favorites", 678, 510),
        ("float-model", 976, 626),
        ("float-projects", 800, 626),
        ("float-filtered", 800, 626),
        ("float-edit", 800, 626),
        ("float-question", 800, 626),
        ("mixer", 486, 514),
        ("music", 486, 350),
        ("float-music", 486, 350),
        ("settings", 476, 604),
        ("voice-assist", 476, 604),
        ("voices", 476, 604),
    ] {
        let path = format!("target/test-perch-{scene}.png");
        let before = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let process = desktop.capture(scene);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !process.finished() {
            assert!(Instant::now() < deadline, "Capture timed out on {scene}");
            sleep(Duration::from_millis(80));
        }
        let input = std::fs::File::open(&path).expect("No screenshot");
        assert_ne!(
            before,
            input.metadata().unwrap().modified().ok(),
            "Stale screenshot for {scene}"
        );
        let mut decoder = png::Decoder::new(std::io::BufReader::new(input))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
        let frame = decoder.next_frame(&mut pixels).unwrap();
        assert_eq!(
            (frame.width, frame.height),
            (px(width), px(height)),
            "{scene}"
        );
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        let light = pixels
            .as_chunks::<4>()
            .0
            .iter()
            // Blue is left out because a sliver only has its amber mark.
            .filter(|p| p[0] > 150 && p[1] > 150)
            .count();
        assert!(
            light > 50 && light < pixels.len() / 8,
            "Unexpectedly blank capture on {scene}"
        );
    }
}
