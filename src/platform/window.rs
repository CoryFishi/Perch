//! Windows placement, taskbar icon and the application hotkey.
use super::{glass::Glass, liquid::Liquid};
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
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Devices::Display::*,
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT,
            RECT, WPARAM,
        },
        Graphics::{Dwm::*, Gdi::*},
        System::{
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::CreateMutexW,
        },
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

pub fn other_foreground(own: usize) -> bool {
    // SAFETY: querying a borrowed window doesn't transfer ownership.
    let hwnd = unsafe { GetForegroundWindow() };
    !hwnd.is_null() && hwnd as usize != own
}

/// Finds the display the bar belongs on. The observer thread owns a copy, so
/// the pinned monitor is shared with the UI thread.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    own: usize,
    pin: Arc<AtomicUsize>,
    /// Left, top, right and bottom of where the mouse counts as on the bar.
    zone: Arc<Mutex<Option<[i32; 4]>>>,
}
/// Where `--virtual-pointer` last put the mouse, in screen pixels.
static VIRTUAL: Mutex<Option<(i32, i32)>> = Mutex::new(None);

/// Ignores a mouse that only brushes past, in either direction.
#[derive(Debug, Default)]
pub struct Hover {
    over: bool,
    polls: u8,
}
impl Hover {
    /// Call at a steady pace. Returns the new state once it has settled.
    pub fn poll(&mut self, watch: &Watch) -> Option<bool> {
        self.settle(watch.hovered(self.over))
    }
    fn settle(&mut self, inside: bool) -> Option<bool> {
        if inside == self.over {
            self.polls = 0;
            return None;
        }
        self.polls += 1;
        if self.polls < if self.over { 4 } else { 2 } {
            return None;
        }
        *self = Self {
            over: inside,
            polls: 0,
        };
        Some(inside)
    }
}
impl Watch {
    fn hovered(&self, already: bool) -> bool {
        let Some([left, top, right, bottom]) = *self.zone.lock().unwrap() else {
            return false;
        };
        let (x, y) = if let Some(at) = *VIRTUAL.lock().unwrap() {
            at
        } else {
            let mut pt = POINT::default();
            // SAFETY: reads the pointer and button state into local values.
            unsafe {
                // Dragging a window to the top edge should not open the bar.
                let dragging = !already && GetAsyncKeyState(VK_LBUTTON.into()) < 0;
                if dragging || GetCursorPos(&mut pt) == 0 {
                    return false;
                }
            }
            (pt.x, pt.y)
        };
        (left..right).contains(&x) && (top..bottom).contains(&y)
    }
    /// The pinned monitor, or the one under the mouse. The pointer is
    /// unreadable on a locked or inactive desktop, so the active app decides.
    pub fn display(&self) -> Option<Display> {
        // SAFETY: monitor handles are plain identifiers. A stale one makes
        // GetMonitorInfo fail, which falls through to the next choice.
        unsafe {
            let pinned = self.pin.load(Ordering::Acquire) as HMONITOR;
            if !pinned.is_null()
                && let Some(d) = on_monitor(pinned, self.own)
            {
                return Some(d);
            }
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt) != 0 {
                return on_monitor(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), self.own);
            }
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() || hwnd as usize == self.own {
                return None;
            }
            on_monitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), self.own)
        }
    }
}

fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: cbSize tells Windows that the extended local struct is available.
    (unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) } != 0).then_some(info)
}

fn on_monitor(monitor: HMONITOR, own: usize) -> Option<Display> {
    let r = monitor_info(monitor)?.monitorInfo.rcMonitor;
    let (mut dx, mut dy) = (96, 96);
    // SAFETY: both outputs are local. A removed monitor returns an error.
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } < 0 {
        dx = 96
    }
    Some(Display {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
        dpi: dx,
        fullscreen: covered(monitor, r, own),
    })
}

/// A borderless screen-sized client is full screen. Maximized apps with title
/// bars and the desktop are excluded.
fn fills(hwnd: HWND, r: RECT) -> bool {
    // SAFETY: called with a borrowed window. The API calls return failure if
    // the window has since been destroyed.
    unsafe {
        let mut class = [0u16; 96];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        let mut offset = POINT::default();
        let mut client = RECT::default();
        !matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION
            && GetClientRect(hwnd, &mut client) != 0
            && ClientToScreen(hwnd, &mut offset) != 0
            && offset.x <= r.left
            && offset.y <= r.top
            && offset.x + client.right >= r.right
            && offset.y + client.bottom >= r.bottom
    }
}

/// Whether the app in front on this monitor is full screen. It may not be the
/// active app, because the mouse or a pin can put the bar on another monitor.
fn covered(monitor: HMONITOR, area: RECT, own: usize) -> bool {
    struct Search {
        monitor: HMONITOR,
        area: RECT,
        own: usize,
        full: bool,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: data is the exclusive pointer passed to the synchronous
        // EnumWindows below. Every query accepts a window that has closed.
        unsafe {
            let search = &mut *(data as *mut Search);
            if hwnd as usize == search.own
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) != search.monitor
            {
                return 1;
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) != 0 {
                return 1;
            }
            // Suspended Store apps stay "visible" while the compositor hides them.
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return 1;
            }
            search.full = fills(hwnd, search.area);
            // A small always-on-top window can float over a full-screen video.
            i32::from(!search.full && ex & WS_EX_TOPMOST != 0)
        }
    }
    let mut search = Search {
        monitor,
        area,
        own,
        full: false,
    };
    // SAFETY: the callback only runs during this call, while search is alive.
    unsafe {
        let active = GetForegroundWindow();
        if !active.is_null()
            && active as usize != own
            && MonitorFromWindow(active, MONITOR_DEFAULTTONULL) == monitor
            && fills(active, area)
        {
            return true;
        }
        EnumWindows(Some(visit), &raw mut search as LPARAM);
    }
    search.full
}

/// A connected monitor. The id is its device path, which survives restarts.
/// Names such as DISPLAY2 can move to another screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub id: String,
    pub name: String,
    pub detail: String,
    handle: usize,
}

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

/// GDI name, device path and friendly name of each active output.
fn outputs() -> Vec<(String, String, String)> {
    // SAFETY: the arrays have the sizes Windows reported, and each request
    // struct carries its own size and type in the header.
    unsafe {
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) != 0 {
            return vec![];
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            null_mut(),
        ) != 0
        {
            return vec![];
        }
        path.truncate(paths as usize);
        path.iter()
            .filter_map(|p| {
                let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                source.header.size = size_of_val(&source) as u32;
                source.header.adapterId = p.sourceInfo.adapterId;
                source.header.id = p.sourceInfo.id;
                let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
                target.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                target.header.size = size_of_val(&target) as u32;
                target.header.adapterId = p.targetInfo.adapterId;
                target.header.id = p.targetInfo.id;
                (DisplayConfigGetDeviceInfo((&raw mut source).cast()) == 0
                    && DisplayConfigGetDeviceInfo((&raw mut target).cast()) == 0)
                    .then(|| {
                        (
                            wide(&source.viewGdiDeviceName),
                            wide(&target.monitorDevicePath),
                            wide(&target.monitorFriendlyDeviceName),
                        )
                    })
            })
            .collect()
    }
}

/// Where a monitor sits, so two of the same model can be told apart.
fn position(r: RECT) -> &'static str {
    match (r.left, r.top) {
        (0, 0) => "Main display",
        _ if r.right <= 0 => "Left of main",
        (x, _) if x >= primary().width => "Right of main",
        (_, y) if y < 0 => "Above main",
        _ => "Below main",
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn visit(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> i32 {
        // SAFETY: out is the exclusive Vec passed to the synchronous call below.
        unsafe { (*(out as *mut Vec<HMONITOR>)).push(m) }
        1
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only runs during this call, while handles is alive.
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(visit), &raw mut handles as LPARAM);
    }
    let outputs = outputs();
    let mut list: Vec<_> = handles
        .into_iter()
        .filter_map(|handle| {
            let info = monitor_info(handle)?;
            let r = info.monitorInfo.rcMonitor;
            let gdi = wide(&info.szDevice);
            let known = outputs.iter().find(|(source, ..)| *source == gdi);
            let id = known.map_or("", |k| &k.1);
            let name = known.map_or("", |k| &k.2);
            Some((
                (r.left, r.top),
                Monitor {
                    id: if id.is_empty() { &gdi } else { id }.into(),
                    name: if name.is_empty() {
                        gdi.trim_start_matches(r"\\.\")
                    } else {
                        name
                    }
                    .into(),
                    detail: format!(
                        "{}  ·  {} × {}",
                        position(r),
                        r.right - r.left,
                        r.bottom - r.top
                    ),
                    handle: handle as usize,
                },
            ))
        })
        .collect();
    list.sort_by_key(|(at, _)| *at);
    list.into_iter().map(|(_, m)| m).collect()
}

/// The Transparency effects switch in Windows Settings.
/// Animation effects in Windows Settings.
pub fn animations_enabled() -> bool {
    let mut on = 1i32;
    // SAFETY: Windows writes one BOOL. A failed read leaves the default.
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0);
    }
    on != 0
}
fn transparency_enabled() -> bool {
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: writes at most one local DWORD. A missing value keeps the default.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        );
    }
    value != 0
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
    /// The talk key went down.
    Talk,
}
const TRAY: u32 = WM_APP + 601;
const KEY: i32 = 19170;
const TALK_KEY: i32 = 19171;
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
// Separate from COMMAND so a menu choice cannot displace a monitor change.
static DISPLAYS: AtomicBool = AtomicBool::new(false);
static TALK: AtomicBool = AtomicBool::new(false);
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

/// A rounded shape inside the window, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pane {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: i32,
}

/// The pill and its panel when floating, or one sheet from the screen edge.
fn panes(display: Display, frame: Frame) -> Vec<Pane> {
    let px = |n: u32| (n as f32 * display.dpi.max(96) as f32 / 96.).round() as i32;
    let whole = Pane {
        x: 0,
        y: 0,
        width: frame.width,
        height: frame.height,
        radius: frame.radius,
    };
    if frame.edge {
        // The top corners sit above the window, which leaves a square top.
        return vec![Pane {
            y: -frame.radius,
            height: frame.height + frame.radius,
            ..whole
        }];
    }
    if frame.height <= px(100) {
        return vec![Pane {
            radius: px(23).min(frame.height / 2),
            ..whole
        }];
    }
    let top = px(STRIP_HEIGHT + FLOAT_GAP);
    let width = px(STRIP_WIDTH).min(frame.width);
    vec![
        Pane {
            x: (frame.width - width) / 2,
            width,
            height: px(STRIP_HEIGHT),
            radius: px(23),
            ..whole
        },
        Pane {
            y: top,
            height: frame.height - top,
            radius: px(18),
            ..whole
        },
    ]
}

/// Keeps clicks beside the bar on the desktop. Regions have hard edges, so the
/// corners are a little loose and the smooth painted edge stays inside them.
fn window_region(panes: &[Pane]) -> HRGN {
    // SAFETY: only freshly allocated GDI regions are combined. The result is
    // owned by the caller and every temporary GDI handle is released here.
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        if all.is_null() {
            return all;
        }
        for p in panes {
            let d = 2 * (p.radius - 2).max(0);
            let part = CreateRoundRectRgn(p.x, p.y, p.x + p.width + 1, p.y + p.height + 1, d, d);
            if !part.is_null() {
                CombineRgn(all, all, part, RGN_OR);
                DeleteObject(part);
            }
        }
        all
    }
}
static TASKBAR: AtomicU32 = AtomicU32::new(0);
/// Asks the UI thread to place the bar again.
pub(super) fn reposition() {
    DISPLAYS.store(true, Ordering::Release)
}
pub fn event() -> Option<Native> {
    if TALK.swap(false, Ordering::AcqRel) {
        return Some(Native::Talk);
    }
    match COMMAND.swap(0, Ordering::AcqRel) {
        1 => Some(Native::Scratch),
        2 => Some(Native::Threads),
        3 => Some(Native::Sound),
        4 => Some(Native::Settings),
        5 => Some(Native::Toggle),
        6 => Some(Native::Quit),
        _ => DISPLAYS
            .swap(false, Ordering::AcqRel)
            .then_some(Native::Reposition),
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

pub const TALK_NAME: &str = "Ctrl + Alt + V";
fn set_talk(hwnd: HWND, on: bool) -> bool {
    // SAFETY: as in `set_key`.
    unsafe {
        UnregisterHotKey(hwnd, TALK_KEY);
        !on || RegisterHotKey(
            hwnd,
            TALK_KEY,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            u32::from(b'V'),
        ) != 0
    }
}
/// Windows reports a shortcut's press but not its release.
pub fn talk_held() -> bool {
    // SAFETY: reads the state of one key.
    unsafe { GetAsyncKeyState(i32::from(b'V')) < 0 }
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
    if msg == WM_MOUSEMOVE {
        let mut at = POINT {
            x: (l & 0xffff) as i16 as i32,
            y: ((l >> 16) & 0xffff) as i16 as i32,
        };
        // SAFETY: converts a local point for the window receiving the message.
        if unsafe { ClientToScreen(hwnd, &mut at) } != 0 {
            *VIRTUAL.lock().unwrap() = Some((at.x, at.y));
        }
    }
    // SAFETY: forwards untouched window arguments to the next procedure.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

// Winit hides the title bar by extending the client area. A window with a
// custom region also loses its composited frame, so on activation the default
// procedure paints the classic title bar straight over the bar.
unsafe extern "system" fn frameless(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // Sent by the theme service to draw a caption or frame outside WM_NCPAINT.
    const WM_NCUAHDRAWCAPTION: u32 = 0xae;
    const WM_NCUAHDRAWFRAME: u32 = 0xaf;
    // SAFETY: forwards window arguments to the next procedure.
    unsafe {
        match msg {
            WM_NCPAINT | WM_NCUAHDRAWCAPTION | WM_NCUAHDRAWFRAME => 0,
            // Winit still needs the activation. -1 asks for no frame repaint.
            WM_NCACTIVATE => DefSubclassProc(hwnd, msg, w, -1),
            // Windows keeps room for a title bar, which is wider and taller
            // than the bar is while tucked away.
            WM_GETMINMAXINFO => {
                let result = DefSubclassProc(hwnd, msg, w, l);
                (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 1, y: 1 };
                result
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(frameless), HOOK + 2);
                DefSubclassProc(hwnd, msg, w, l)
            }
            _ => DefSubclassProc(hwnd, msg, w, l),
        }
    }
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
            WM_HOTKEY if w == TALK_KEY as usize => {
                TALK.store(true, Ordering::Release);
                return 0;
            }
            WM_DISPLAYCHANGE => DISPLAYS.store(true, Ordering::Release),
            WM_NCDESTROY => {
                tray(hwnd, false);
                UnregisterHotKey(hwnd, KEY);
                UnregisterHotKey(hwnd, TALK_KEY);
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

/// What the bar's own colors sit on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Solid,
    Blur,
    Liquid,
}
/// How long the bar takes to slide out or away.
const GLIDE: Duration = Duration::from_millis(140);
#[derive(Debug)]
struct Glide {
    start: Instant,
    from: f32,
    to: f32,
}
#[derive(Debug, Default)]
pub struct Surface {
    /// 0 is the whole bar, 1 is only the part left showing.
    pub tucked: f32,
    glide: Option<Glide>,
    /// Follows Animation effects in Windows Settings.
    pub animate: bool,
    watch: Watch,
    /// What is behind the bar right now. Liquid shows as Blur until it is ready.
    pub look: Look,
    chosen: Look,
    blur: Option<Glass>,
    liquid: Option<Liquid>,
    pub display: Option<Display>,
    last: Option<Frame>,
    hidden: bool,
    pub key_ok: bool,
    pub talk_ok: bool,
    pub tray_ok: bool,
}

impl Surface {
    pub fn raw(&self) -> usize {
        self.watch.own
    }
    pub fn attach(&mut self, handle: usize, key: usize, integration: bool) {
        if handle == 0 {
            return;
        }
        self.watch.own = handle;
        self.hidden = true;
        self.display = self.watch.display().or_else(|| Some(primary()));
        let hwnd = handle as HWND;
        // SAFETY: called on the UI thread immediately after opening the Iced window.
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongW(
                hwnd,
                GWL_EXSTYLE,
                ((ex | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW) as i32,
            );
            SetWindowSubclass(hwnd, Some(frameless), HOOK + 2, 0);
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
    pub fn gliding(&self) -> bool {
        self.glide.is_some()
    }
    /// Moves toward tucked or open. Call again until `gliding` is false.
    pub fn tuck(&mut self, away: bool, at_once: bool) {
        let to = f32::from(u8::from(away));
        // Liquid reallocates its textures for every size, so it jumps.
        if at_once || !self.animate || self.chosen == Look::Liquid {
            self.tucked = to;
            self.glide = None;
            return;
        }
        if self.glide.as_ref().map_or(self.tucked, |g| g.to) != to {
            self.glide = Some(Glide {
                start: Instant::now(),
                from: self.tucked,
                to,
            });
        }
        if let Some(g) = &self.glide {
            let t = g.start.elapsed().as_secs_f32() / GLIDE.as_secs_f32();
            if t >= 1. {
                self.tucked = to;
                self.glide = None;
            } else {
                self.tucked = g.from + (g.to - g.from) * (1. - (1. - t).powi(3));
            }
        }
    }
    pub fn hotkey(&mut self, choice: usize) {
        if self.watch.own != 0 {
            self.key_ok = set_key(self.watch.own as HWND, choice)
        }
    }
    pub fn talk_key(&mut self, on: bool) {
        if self.watch.own != 0 {
            self.talk_ok = set_talk(self.watch.own as HWND, on)
        }
    }
    pub fn watch(&self) -> Watch {
        self.watch.clone()
    }
    /// Pins the bar to a connected monitor. Anything else follows the mouse.
    pub fn pin(&mut self, monitor: Option<&Monitor>) {
        self.watch
            .pin
            .store(monitor.map_or(0, |m| m.handle), Ordering::Release)
    }
    pub fn set_glass(&mut self, look: Look) {
        self.chosen = if transparency_enabled() {
            look
        } else {
            Look::Solid
        };
        self.look = Look::Solid;
        self.last = None;
        if self.chosen == Look::Liquid {
            if self.liquid.is_none() {
                self.liquid = Liquid::new().ok();
            }
        } else {
            self.drop_liquid();
        }
        if self.chosen != Look::Solid && self.blur.is_none() {
            self.blur = Glass::new().ok();
        }
    }
    /// Frees its graphics memory. One that is still starting would hold up this
    /// thread, so it only hides and goes the next time the bar is placed.
    fn drop_liquid(&mut self) {
        if let Some(liquid) = &self.liquid {
            liquid.hide();
            if !liquid.starting() {
                self.liquid = None;
            }
        }
    }
    fn back(&mut self, hwnd: HWND, f: Frame, panes: &[Pane]) {
        self.look = Look::Solid;
        if self.chosen == Look::Liquid {
            match self.liquid.as_ref().map(|l| l.place(hwnd, f, panes)) {
                Some(Ok(true)) => self.look = Look::Liquid,
                Some(Err(_)) => self.drop_liquid(),
                _ => {}
            }
        } else {
            self.drop_liquid();
        }
        let Some(blur) = &self.blur else { return };
        // The blur goes above liquid glass that has not drawn anything yet.
        if self.chosen != Look::Solid
            && self.look != Look::Liquid
            && blur.place(hwnd, f, panes).is_ok()
        {
            self.look = Look::Blur;
        } else {
            blur.hide();
        }
    }
    /// Go to the pinned monitor or the mouse. An open panel stays on its own
    /// monitor and only picks up a new size or scale.
    pub fn follow(&mut self, stay: bool) {
        let next = match self.display {
            Some(d) if stay => {
                let center = POINT {
                    x: d.x + d.width / 2,
                    y: d.y + d.height / 2,
                };
                // SAFETY: the nearest monitor is a plain identifier.
                let monitor = unsafe { MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST) };
                on_monitor(monitor, self.watch.own)
            }
            _ => self.watch.display(),
        };
        if next.is_some() {
            self.display = next
        }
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
        unsafe { self.watch.own != 0 && GetForegroundWindow() as usize == self.watch.own }
    }
    pub fn place(&mut self, w: u32, h: u32, float: bool, hide: bool, focus: bool) {
        if self.watch.own == 0 {
            return;
        }
        let hwnd = self.watch.own as HWND;
        let Some(d) = self.display else { return };
        // SAFETY: hwnd is valid until the Iced close event. SetWindowRgn takes ownership
        // of a successful region. Temporary pieces and failed transfers are released here.
        unsafe {
            if hide {
                *self.watch.zone.lock().unwrap() = None;
                if !self.hidden {
                    ShowWindow(hwnd, SW_HIDE);
                    if let Some(blur) = &self.blur {
                        blur.hide()
                    }
                    if let Some(liquid) = &self.liquid {
                        liquid.hide()
                    }
                    self.hidden = true
                }
                return;
            }
            let mut f = d.place(w, h, float && self.tucked < 1.);
            f.y = d.y + ((f.y - d.y) as f32 * (1. - self.tucked)).round() as i32;
            // Reaches the screen edge above a floating bar, and a little past
            // the other sides once open so the mouse can wander.
            let slack = if self.tucked < 1. {
                6 * d.dpi.max(96) as i32 / 96
            } else {
                0
            };
            *self.watch.zone.lock().unwrap() = Some([
                f.x - slack,
                d.y,
                f.x + f.width + slack,
                f.y + f.height + slack,
            ]);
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
                let panes = panes(d, f);
                self.back(hwnd, f, &panes);
                let shape = window_region(&panes);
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
    fn pinned_monitor_wins_and_a_missing_one_follows_the_mouse() {
        let list = monitors();
        let mut surface = Surface::default();
        for m in &list {
            assert!(!m.id.is_empty() && !m.name.is_empty());
            let r = monitor_info(m.handle as HMONITOR).unwrap().monitorInfo;
            surface.pin(Some(m));
            // Another thread sees a pin made after it took its copy.
            surface.follow(false);
            let d = surface.display.unwrap();
            assert_eq!((d.x, d.y), (r.rcMonitor.left, r.rcMonitor.top));
            let watch = surface.watch();
            surface.pin(None);
            let unpinned = watch.display();
            assert_eq!(unpinned.is_some(), surface.watch().display().is_some());
            // An open panel keeps its monitor wherever the mouse is.
            surface.follow(true);
            assert_eq!(surface.display.map(|s| (s.x, s.y)), Some((d.x, d.y)));
        }
        let mut ids: Vec<_> = list.iter().map(|m| &m.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), list.len());
        surface.watch.pin.store(usize::MAX >> 8, Ordering::Release);
        surface.pin(None);
        surface.follow(false);
    }
    #[test]
    fn brushing_past_the_bar_neither_opens_nor_closes_it() {
        let mut hover = Hover::default();
        let mut check = |s: &str, expected: &[bool]| {
            let changes: Vec<_> = s.chars().filter_map(|c| hover.settle(c == 'x')).collect();
            assert_eq!(changes, expected, "{s}");
        };
        check(".x.x.", &[]);
        check("xx", &[true]);
        check("...x...x", &[]);
        check("....", &[false]);
        check("..xxx....", &[true, false]);
    }
    #[test]
    fn the_mouse_zone_reaches_the_screen_edge_and_nothing_when_hidden() {
        let watch = Watch::default();
        assert!(!watch.hovered(true));
        *watch.zone.lock().unwrap() = Some([100, -50, 200, -30]);
        for (at, inside) in [((100, -50), true), ((199, -31), true), ((200, -40), false)] {
            *VIRTUAL.lock().unwrap() = Some(at);
            assert_eq!(watch.hovered(false), inside, "{at:?}");
        }
        *VIRTUAL.lock().unwrap() = None;
    }
    #[test]
    fn tucking_glides_there_and_back_and_can_turn_around() {
        let mut s = Surface::default();
        s.tuck(true, false);
        assert_eq!((s.tucked, s.gliding()), (1., false));
        s.animate = true;
        s.tuck(false, false);
        assert!(s.gliding() && s.tucked > 0.9);
        std::thread::sleep(GLIDE / 3);
        s.tuck(false, false);
        let part = s.tucked;
        assert!(part > 0. && part < 0.9);
        s.tuck(true, false);
        assert!(s.gliding() && (s.tucked - part).abs() < 0.2);
        std::thread::sleep(GLIDE);
        s.tuck(true, false);
        assert_eq!((s.tucked, s.gliding()), (1., false));
        s.tuck(false, true);
        assert_eq!((s.tucked, s.gliding()), (0., false));
    }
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
            let shape = window_region(&panes(display, f));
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
            // Test windows are tool windows, which never count as the app in front.
            let shown = |hwnd| {
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let r = monitor_info(monitor).unwrap().monitorInfo.rcMonitor;
                Display {
                    fullscreen: fills(hwnd, r),
                    ..on_monitor(monitor, 0).unwrap()
                }
            };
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
                let d = shown(host);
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
                let full = shown(host);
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
