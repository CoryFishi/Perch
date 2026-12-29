//! Windows placement, taskbar icon and the application hotkey.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Display {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
    pub fullscreen: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: i32,
    pub edge: bool,
}

impl Display {
    pub fn place(self, width: u32, height: u32, floating: bool) -> Frame {
        let px = |n: u32| ((n as f32 * self.dpi.max(96) as f32 / 96.0).round() as i32).max(1);
        let gap = if floating { px(12) } else { 0 };
        let width = px(width).min((self.width - px(12)).max(1));
        let height = px(height).min((self.height - gap - px(48)).max(1));
        Frame {
            x: self.x + (self.width - width) / 2,
            y: self.y + gap,
            width,
            height,
            radius: (height / 2).min(px(20)),
            edge: !floating,
        }
    }
    pub fn logical_height(self) -> u32 {
        self.height.max(0) as u32 * 96 / self.dpi.max(96)
    }
    pub fn logical_width(self) -> u32 {
        self.width.max(0) as u32 * 96 / self.dpi.max(96)
    }
}
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, AtomicUsize, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT,
            RECT, WPARAM,
        },
        Graphics::Gdi::*,
        System::Threading::CreateMutexW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

/// During a desktop change or activation Windows can briefly return no target.
/// The display observer checks again when another window becomes foreground.
pub fn has_foreground() -> bool {
    // SAFETY: querying a borrowed window doesn't transfer ownership.
    unsafe { !GetForegroundWindow().is_null() }
}

/// Re-evaluate only the foreground monitor. A borderless screen-sized client is
/// full screen; maximized apps with title bars and the desktop are excluded.
pub fn foreground(own: usize) -> Option<Display> {
    // SAFETY: the queried handles are borrowed; all destinations are local Win32 buffers.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || hwnd as usize == own {
            return None;
        }
        for_window(hwnd)
    }
}

fn for_window(hwnd: HWND) -> Option<Display> {
    // SAFETY: called with a borrowed foreground window or local test window.
    // The API calls return failure if the window has since been destroyed.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcMonitor;
        let mut dx = 96;
        let mut dy = 96;
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 {
            dx = 96
        }
        let mut class = [0u16; 96];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        let mut offset = POINT::default();
        let mut client = RECT::default();
        let full = !matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == 0
            && GetClientRect(hwnd, &mut client) != 0
            && ClientToScreen(hwnd, &mut offset) != 0
            && offset.x <= r.left
            && offset.y <= r.top
            && offset.x + client.right >= r.right
            && offset.y + client.bottom >= r.bottom;
        Some(Display {
            x: r.left,
            y: r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
            dpi: dx,
            fullscreen: full,
        })
    }
}

pub fn primary() -> Display {
    // SAFETY: integer screen metrics have no preconditions.
    unsafe {
        Display {
            x: 0,
            y: 0,
            width: GetSystemMetrics(SM_CXSCREEN),
            height: GetSystemMetrics(SM_CYSCREEN),
            dpi: GetDpiForSystem(),
            fullscreen: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Native {
    Scratch,
    Threads,
    Sound,
    Settings,
    Toggle,
    Quit,
    Reposition,
}
const TRAY: u32 = WM_APP + 601;
const KEY: i32 = 19170;
const ICON_ID: u32 = 731;
const HOOK: usize = 0x5043;
static PREVIOUS: AtomicUsize = AtomicUsize::new(0);
static PREVIOUS_PID: AtomicU32 = AtomicU32::new(0);
fn remember_previous(prior: HWND, own: HWND) {
    if prior.is_null() || prior == own {
        return;
    }
    let mut pid = 0;
    // SAFETY: borrowed window and local process-id destination. No ownership transfer.
    unsafe {
        GetWindowThreadProcessId(prior, &mut pid);
    }
    if pid != 0 {
        PREVIOUS_PID.store(pid, Ordering::Relaxed);
        PREVIOUS.store(prior as usize, Ordering::Release)
    }
}

static COMMAND: AtomicU32 = AtomicU32::new(0);
static REVEAL: AtomicU32 = AtomicU32::new(0);
/// One production bar per interactive session. Demo windows are independent.
pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire() -> Option<Self> {
        // SAFETY: named handles are per logon session. Posting a registered message
        // to the previous window never transfers pointers or thread data.
        unsafe {
            let msg = RegisterWindowMessageW(w!("Perch.Reveal.v1"));
            REVEAL.store(msg, Ordering::Release);
            let handle = CreateMutexW(null(), 0, w!("Local\\Perch.T3Code.v1"));
            if handle.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                let previous = FindWindowW(null(), w!("Perch"));
                if !previous.is_null() && msg != 0 {
                    PostMessageW(previous, msg, 0, 0);
                }
                return None;
            }
            Some(Self(handle))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the handle was created by acquire and belongs to this guard.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub const STRIP_WIDTH: u32 = 462;
pub const STRIP_HEIGHT: u32 = 46;
pub const FLOAT_GAP: u32 = 8;

fn window_region(display: Display, frame: Frame) -> HRGN {
    let px = |n: u32| (n as f32 * display.dpi.max(96) as f32 / 96.).round() as i32;
    let expanded = !frame.edge && frame.height > px(100);
    let top = if expanded {
        px(STRIP_HEIGHT + FLOAT_GAP)
    } else {
        0
    };
    let radius = if frame.edge {
        frame.radius
    } else if expanded {
        px(18)
    } else {
        px(23)
    };
    // SAFETY: only freshly allocated GDI regions are combined. The result is
    // owned by the caller and every temporary GDI handle is released here.
    unsafe {
        let body = CreateRoundRectRgn(
            0,
            top,
            frame.width + 1,
            frame.height + 1,
            2 * radius,
            2 * radius,
        );
        if body.is_null() {
            return body;
        }
        let extra = if frame.edge {
            CreateRectRgn(0, 0, frame.width, frame.radius + 1)
        } else if expanded {
            let x = (frame.width - px(STRIP_WIDTH)).max(0) / 2;
            let h = px(STRIP_HEIGHT);
            CreateRoundRectRgn(x, 0, frame.width - x + 1, h + 1, h, h)
        } else {
            null_mut()
        };
        if !extra.is_null() {
            CombineRgn(body, body, extra, RGN_OR);
            DeleteObject(extra);
        }
        body
    }
}
static TASKBAR: AtomicU32 = AtomicU32::new(0);
pub fn event() -> Option<Native> {
    match COMMAND.swap(0, Ordering::AcqRel) {
        1 => Some(Native::Scratch),
        2 => Some(Native::Threads),
        3 => Some(Native::Sound),
        4 => Some(Native::Settings),
        5 => Some(Native::Toggle),
        6 => Some(Native::Quit),
        7 => Some(Native::Reposition),
        _ => None,
    }
}

pub const HOTKEYS: [&str; 5] = [
    "Ctrl + Alt + Space",
    "Ctrl + Shift + Space",
    "Alt + Shift + P",
    "Ctrl + Alt + P",
    "Off",
];
fn set_key(hwnd: HWND, choice: usize) -> bool {
    // SAFETY: the window belongs to our UI thread and the id is private to it.
    unsafe {
        UnregisterHotKey(hwnd, KEY);
        let (flags, key) = match choice {
            0 => (MOD_CONTROL | MOD_ALT, VK_SPACE as u32),
            1 => (MOD_CONTROL | MOD_SHIFT, VK_SPACE as u32),
            2 => (MOD_ALT | MOD_SHIFT, b'P' as u32),
            3 => (MOD_CONTROL | MOD_ALT, b'P' as u32),
            _ => return true,
        };
        RegisterHotKey(hwnd, KEY, flags | MOD_NOREPEAT, key) != 0
    }
}

fn tray(hwnd: HWND, add: bool) -> bool {
    // SAFETY: Shell_NotifyIcon copies the icon. Only the icon created here is destroyed.
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            ..Default::default()
        };
        if !add {
            return Shell_NotifyIconW(NIM_DELETE, &data) != 0;
        }
        let tip: Vec<_> = "Perch · T3 Code and sound".encode_utf16().collect();
        data.szTip[..tip.len()].copy_from_slice(&tip);
        data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        data.uCallbackMessage = TRAY;
        let rgba = icon_rgba();
        let mut bgra = rgba;
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2)
        }
        let mask = [0u8; 128];
        let icon = CreateIcon(null_mut(), 32, 32, 1, 32, mask.as_ptr(), bgra.as_ptr());
        data.hIcon = icon;
        let ok = Shell_NotifyIconW(NIM_ADD, &data) != 0;
        if !icon.is_null() {
            DestroyIcon(icon);
        }
        ok
    }
}
pub fn icon_rgba() -> Vec<u8> {
    include_bytes!(concat!(env!("OUT_DIR"), "/tray.rgba")).to_vec()
}

fn show_menu(hwnd: HWND) {
    // SAFETY: the popup lives only through TrackPopupMenu, which returns a selected id.
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (id, name) in [
            (1, "New Scratch thread"),
            (2, "Threads"),
            (3, "Sound mixer"),
            (4, "Settings"),
            (5, "Show or hide bar"),
            (6, "Quit Perch"),
        ] {
            if id == 5 {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            let title: Vec<u16> = name.encode_utf16().chain([0]).collect();
            AppendMenuW(menu, MF_STRING, id, title.as_ptr());
        }
        remember_previous(GetForegroundWindow(), hwnd);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        if choice > 0 {
            COMMAND.store(choice as u32, Ordering::Release)
        }
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }
}

// A separate test pointer lets Windows smoke tests exercise the rendered
// controls with posted messages while the user's real mouse is in another app.
// TrackMouseEvent otherwise queues a leave event for the physical pointer.
fn test_pointer_enabled(integration: bool) -> bool {
    if !std::env::args_os().any(|s| s == "--virtual-pointer") {
        return false;
    }
    if !integration {
        return true;
    }
    let base = crate::t3::home();
    base.parent() == Some(std::env::temp_dir().as_path())
        && base
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("perch-nightly-"))
        && base.join("perch-test-only").is_file()
}
unsafe extern "system" fn test_pointer(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == 0x02a3 {
        return 0;
    } // WM_MOUSELEAVE
    // SAFETY: forwards untouched window arguments to the next procedure.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

unsafe extern "system" fn events(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: installed by SetWindowSubclass on the Iced window's owning thread.
    unsafe {
        match msg {
            WM_ACTIVATE if w & 0xffff != WA_INACTIVE as usize => remember_previous(l as HWND, hwnd),
            TRAY => {
                match l as u32 {
                    WM_LBUTTONUP => COMMAND.store(2, Ordering::Release),
                    WM_RBUTTONUP => show_menu(hwnd),
                    _ => {}
                }
                return 0;
            }
            WM_HOTKEY if w == KEY as usize => {
                remember_previous(GetForegroundWindow(), hwnd);
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetForegroundWindow(hwnd);
                COMMAND.store(1, Ordering::Release);
                return 0;
            }
            WM_DISPLAYCHANGE => {
                COMMAND
                    .compare_exchange(0, 7, Ordering::AcqRel, Ordering::Acquire)
                    .ok();
            }
            WM_NCDESTROY => {
                tray(hwnd, false);
                UnregisterHotKey(hwnd, KEY);
                RemoveWindowSubclass(hwnd, Some(events), HOOK);
            }
            id if id != 0 && id == REVEAL.load(Ordering::Relaxed) => {
                COMMAND.store(2, Ordering::Release);
                return 0;
            }
            id if id != 0 && id == TASKBAR.load(Ordering::Relaxed) => {
                tray(hwnd, true);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

#[derive(Debug, Default)]
pub struct Surface {
    hwnd: usize,
    pub display: Option<Display>,
    last: Option<Frame>,
    hidden: bool,
    pub key_ok: bool,
    pub tray_ok: bool,
}

impl Surface {
    pub fn raw(&self) -> usize {
        self.hwnd
    }
    pub fn attach(&mut self, handle: usize, key: usize, integration: bool) {
        if handle == 0 {
            return;
        }
        self.hwnd = handle;
        self.hidden = true;
        self.display = foreground(handle).or_else(|| Some(primary()));
        let hwnd = handle as HWND;
        // SAFETY: called on the UI thread immediately after opening the Iced window.
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongW(
                hwnd,
                GWL_EXSTYLE,
                ((ex | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW) as i32,
            );
            TASKBAR.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
            if test_pointer_enabled(integration) {
                SetWindowSubclass(hwnd, Some(test_pointer), HOOK + 1, 0);
            }
            if integration && SetWindowSubclass(hwnd, Some(events), HOOK, 0) != 0 {
                self.tray_ok = tray(hwnd, true);
                self.key_ok = set_key(hwnd, key)
            }
        }
    }
    pub fn hotkey(&mut self, choice: usize) {
        if self.hwnd != 0 {
            self.key_ok = set_key(self.hwnd as HWND, choice)
        }
    }
    pub fn follow(&mut self, hold: bool) -> bool {
        if hold {
            return false;
        }
        if let Some(d) = foreground(self.hwnd)
            && self.display != Some(d)
        {
            self.display = Some(d);
            return true;
        }
        false
    }
    pub fn invalidate(&mut self) {
        self.last = None
    }
    pub fn restore_focus(&self) {
        if !self.focused() {
            return;
        }
        let prior = PREVIOUS.swap(0, Ordering::AcqRel) as HWND;
        if prior.is_null() {
            return;
        }
        // SAFETY: a former foreground HWND can be recycled. Check that its
        // process still matches, and leave focus alone if the user switched.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(prior, &mut pid);
            if pid != 0
                && pid == PREVIOUS_PID.load(Ordering::Relaxed)
                && IsWindowVisible(prior) != 0
                && IsIconic(prior) == 0
                && self.focused()
            {
                SetForegroundWindow(prior);
            }
        }
    }
    pub fn focused(&self) -> bool {
        // SAFETY: retrieving the foreground handle does not transfer ownership.
        unsafe { self.hwnd != 0 && GetForegroundWindow() as usize == self.hwnd }
    }
    pub fn place(&mut self, w: u32, h: u32, float: bool, hide: bool, focus: bool) {
        if self.hwnd == 0 {
            return;
        }
        let hwnd = self.hwnd as HWND;
        let Some(d) = self.display else { return };
        // SAFETY: hwnd is valid until the Iced close event. SetWindowRgn takes ownership
        // of a successful region. Temporary pieces and failed transfers are released here.
        unsafe {
            if hide {
                if !self.hidden {
                    ShowWindow(hwnd, SW_HIDE);
                    self.hidden = true
                }
                return;
            }
            let f = d.place(w, h, float);
            if self.last != Some(f) || self.hidden {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    f.x,
                    f.y,
                    f.width,
                    f.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let shape = window_region(d, f);
                if !shape.is_null() && SetWindowRgn(hwnd, shape, 1) == 0 {
                    DeleteObject(shape);
                }
                self.last = Some(f);
                self.hidden = false;
            }
            if focus {
                SetForegroundWindow(hwnd);
                // Windows can decline activation when the initiating event did
                // not come from the foreground app. Setting focus in a background
                // input queue then causes spurious focus and blur notifications.
                if GetForegroundWindow() == hwnd {
                    SetFocus(hwnd);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floating_expansion_does_not_block_the_desktop_beside_the_pill() {
        let display = Display {
            width: 1920,
            height: 1080,
            dpi: 144,
            ..Default::default()
        };
        for floating in [false, true] {
            let f = display.place(800, 626, floating);
            let shape = window_region(display, f);
            assert!(!shape.is_null());
            // SAFETY: a test-owned GDI region valid through DeleteObject.
            unsafe {
                assert_ne!(PtInRegion(shape, 600, 35), 0);
                assert_eq!(PtInRegion(shape, 40, 10) != 0, !floating);
                assert_eq!(PtInRegion(shape, 600, 75) != 0, !floating);
                assert_ne!(PtInRegion(shape, 200, 95), 0);
                DeleteObject(shape);
            }
        }
    }
    #[test]
    #[ignore = "creates a transparent, non-activating test window on each attached monitor"]
    fn attached_monitors_and_fullscreen_detection() {
        unsafe extern "system" fn get_monitor(
            _: HMONITOR,
            _: HDC,
            rect: *mut RECT,
            target: isize,
        ) -> i32 {
            // SAFETY: EnumDisplayMonitors provides a valid rect and is synchronous.
            unsafe {
                (*(target as *mut Vec<RECT>)).push(*rect);
            }
            1
        }
        let mut monitors: Vec<RECT> = Vec::new();
        // SAFETY: local Windows class, hidden until fully transparent. The test
        // owns both handles and never activates either window.
        unsafe {
            assert_ne!(
                EnumDisplayMonitors(
                    null_mut(),
                    null(),
                    Some(get_monitor),
                    &mut monitors as *mut Vec<RECT> as isize
                ),
                0
            );
            let create = || {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                    w!("STATIC"),
                    w!("Perch monitor test"),
                    WS_POPUP,
                    0,
                    0,
                    2,
                    2,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            let host = create();
            let bar = create();
            assert!(!host.is_null() && !bar.is_null());
            SetLayeredWindowAttributes(bar, 0, 0, LWA_ALPHA);
            SetLayeredWindowAttributes(host, 0, 0, LWA_ALPHA);
            let mut surface = Surface::default();
            surface.attach(bar as usize, 0, false);
            assert!(!monitors.is_empty());
            for area in &monitors {
                let (w, h) = (area.right - area.left, area.bottom - area.top);
                SetWindowPos(
                    host,
                    null_mut(),
                    area.left + 42,
                    area.top + 28,
                    w / 2,
                    h / 2,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                let d = for_window(host).unwrap();
                assert_eq!((d.x, d.y, d.width, d.height), (area.left, area.top, w, h));
                assert!(!d.fullscreen);
                surface.display = Some(d);
                surface.place(STRIP_WIDTH, STRIP_HEIGHT, false, false, false);
                let mut rect = RECT::default();
                assert_ne!(GetWindowRect(bar, &mut rect), 0);
                assert!(
                    (rect.left + rect.right - area.left - area.right).abs() <= 1
                        && rect.top == area.top
                );
                SetWindowPos(
                    host,
                    null_mut(),
                    area.left,
                    area.top,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                let full = for_window(host).unwrap();
                assert!(full.fullscreen);
                surface.display = Some(full);
                surface.place(STRIP_WIDTH, STRIP_HEIGHT, false, true, false);
                assert_eq!(IsWindowVisible(bar), 0);
                surface.place(502, 358, false, false, false);
                assert_ne!(IsWindowVisible(bar), 0);
                println!(
                    "Verified {}x{} monitor at ({}, {}) and full screen",
                    w, h, d.x, d.y
                )
            }
            DestroyWindow(host);
            DestroyWindow(bar);
        }
    }
    #[test]
    fn left_monitor_and_scale_are_physical() {
        let screen = Display {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
            dpi: 120,
            fullscreen: false,
        };
        let rect = screen.place(400, 40, false);
        assert_eq!(
            (rect.x, rect.y, rect.width, rect.height),
            (-1210, 0, 500, 50)
        );
        assert!(rect.edge);
    }
    #[test]
    fn floating_bar_respects_the_top_and_bottom() {
        let d = Display {
            x: 0,
            y: -720,
            width: 1280,
            height: 720,
            dpi: 144,
            fullscreen: false,
        };
        let box_ = d.place(940, 600, true);
        assert_eq!(box_.y, -702);
        assert!(box_.x >= 0);
        assert!(box_.x + box_.width <= 1280);
        assert!(box_.y + box_.height <= 0);
        assert!(!box_.edge);
    }
}
