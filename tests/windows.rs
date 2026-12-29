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
            // Only Nightly and the current layout are read under LOCALAPPDATA.
            // Every writable T3 path belongs to the disposable server.
            assert!(s.base.join("perch-test-only").is_file());
            assert_eq!(transport::local_port(&s.base).unwrap(), s.port);
            desktop.launch(
                demo,
                &[
                    ("T3CODE_HOME", &s.base),
                    ("USERPROFILE", &s.base),
                    ("HOME", &s.base),
                ],
            )
        } else {
            desktop.launch(
                demo,
                &[
                    ("LOCALAPPDATA", &base),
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
    fn size(&self, w: i32, h: i32) {
        let start = Instant::now();
        loop {
            let mut rect = RECT::default();
            // SAFETY: the rect output is owned by this frame.
            unsafe { assert_ne!(GetWindowRect(self.hwnd, &mut rect), 0) }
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
        self.post(WM_MOUSEMOVE, 0, xy);
        sleep(Duration::from_millis(80));
        self.post(WM_LBUTTONDOWN, 1, xy);
        sleep(Duration::from_millis(38));
        self.post(WM_LBUTTONUP, 0, xy);
        sleep(Duration::from_millis(160))
    }
    fn enter_text_and_send(&self) {
        // Leave time for first paint, and for Windows to translate each
        // WM_KEYDOWN to WM_CHAR before we queue a second keyboard message.
        sleep(Duration::from_millis(450));
        let mut pid = 0;
        // SAFETY: query our own test window and check its owner before joining.
        let tid = unsafe { GetWindowThreadProcessId(self.hwnd, &mut pid) };
        assert_eq!(pid, self.process.id);
        let _input = desktop::Input::connect(tid);
        for (vk, scan) in [
            (0x54, 0x14),
            (0x45, 0x12),
            (0x53, 0x1f),
            (0x54, 0x14),
            (0x0d, 0x1c),
        ] {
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
#[ignore = "opens two short-lived Windows bars with isolated state"]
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
    let mut sample = Running::start(&desktop, None, true);
    sample.click(29, 21);
    sample.size(502, 606);
    sample.click(392, 73);
    sample.size(502, 358);
    sample.enter_text_and_send();
    // A successful demo submit opens the new thread with a conversation.
    sample.size(502, 606);
    sample.escape();
    sample.escape();
    sample.size(462, 46);
    sample.click(365, 22);
    sample.size(486, 514);
    sample.escape();
    sample.size(462, 46);
    sample.click(28, 22);
    sample.size(502, 606);
    sample.click(472, 71);
    sample.size(476, 474);
    sample.click(331, 157);
    sample.wait_for_pill();
    sample.escape();
    sample.size(800, 626);
    sample.verify_shape();
    sample.exit();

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
    offline.size(502, 358);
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
    let floating = std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("Perch/settings.json"))
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|v| v["floating"] == true);
    ui.post(WM_HOTKEY, 19170, 0x00200003);
    if floating {
        ui.size(800, 626)
    } else {
        ui.size(502, 358)
    }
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
    if !floating {
        ui.size(502, 606);
    }
    ui.escape();
    ui.escape();
    ui.size(462, 46);
    ui.exit();
    let events = server.events();
    assert_eq!(events.lines().filter(|s| *s == "turn/start").count(), 1);
    assert!(events.contains("fixture received exact keyboard text"));
    println!("Real composer delivered one exact prompt to the offline provider.");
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
        ("scratch", 502, 358),
        ("list", 502, 606),
        ("float-edit", 800, 626),
        ("float-question", 800, 626),
        ("mixer", 486, 514),
        ("settings", 476, 474),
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
            .filter(|p| p[0] > 150 && p[1] > 150 && p[2] > 150)
            .count();
        assert!(
            light > 50 && light < pixels.len() / 8,
            "Unexpectedly blank capture on {scene}"
        );
    }
}
