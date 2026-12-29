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
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

/// Re-evaluate only the foreground monitor. A borderless screen-sized client is
/// full screen; maximized apps with title bars and the desktop are excluded.
pub fn foreground(own: usize) -> Option<Display> {
    // SAFETY: the queried handles are borrowed; all destinations are local Win32 buffers.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || hwnd as usize == own {
            return None;
        }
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
static COMMAND: AtomicU32 = AtomicU32::new(0);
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
    let mut image = Vec::with_capacity(4096);
    for y in 0..32_i32 {
        for x in 0..32_i32 {
            let dx = (x - 15).abs().saturating_sub(8).max(0);
            let dy = (y - 15).abs().saturating_sub(8).max(0);
            let stem = (8..13).contains(&x) && (7..26).contains(&y);
            let bowl = ((x - 17).pow(2) + (y - 13).pow(2) <= 46
                && (x - 17).pow(2) + (y - 13).pow(2) > 6)
                || ((10..17).contains(&x) && ((7..11).contains(&y) || (16..20).contains(&y)));
            let light = (x - 23).pow(2) + (y - 23).pow(2) <= 6;
            let pixel = if dx * dx + dy * dy > 61 {
                [0, 0, 0, 0]
            } else if light {
                [104, 225, 179, 255]
            } else if stem || bowl {
                [215, 196, 255, 255]
            } else {
                [25, 23, 37, 255]
            };
            image.extend_from_slice(&pixel);
        }
    }
    image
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
            TRAY => {
                match l as u32 {
                    WM_LBUTTONUP => COMMAND.store(2, Ordering::Release),
                    WM_RBUTTONUP => show_menu(hwnd),
                    _ => {}
                }
                return 0;
            }
            WM_HOTKEY if w == KEY as usize => {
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
                let shape =
                    CreateRoundRectRgn(0, 0, f.width + 1, f.height + 1, f.radius * 2, f.radius * 2);
                if !shape.is_null() {
                    if f.edge {
                        let top = CreateRectRgn(0, 0, f.width, f.radius + 1);
                        if !top.is_null() {
                            CombineRgn(shape, shape, top, RGN_OR);
                            DeleteObject(top);
                        }
                    }
                    if SetWindowRgn(hwnd, shape, 1) == 0 {
                        DeleteObject(shape);
                    }
                }
                self.last = Some(f);
                self.hidden = false;
            }
            if focus {
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
