//! Live blur behind the bar, clipped to its rounded shapes.
//!
//! A composition tree always covers what its own window paints, and the bar is
//! software rendered. The blur therefore lives in a separate click-through
//! window that stays directly beneath the bar.
use super::window::{Frame, Pane};
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{
        CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::System::WinRT::{
        Composition::ICompositorDesktopInterop, CreateDispatcherQueueController, DQTAT_COM_NONE,
        DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
    },
    core::Interface,
};
use windows_numerics::{Vector2, Vector3};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

#[derive(Debug)]
struct Sheet {
    visual: SpriteVisual,
    shape: CompositionRoundedRectangleGeometry,
}
#[derive(Debug)]
pub struct Glass {
    window: Window,
    sheets: [Sheet; 2],
    _root: ContainerVisual,
    _target: DesktopWindowTarget,
    _compositor: Compositor,
    // Composition needs a dispatcher on this thread. Winit pumps its messages.
    _queue: DispatcherQueueController,
}
#[derive(Debug)]
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: created by this guard on the same UI thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

impl Glass {
    /// Call on the UI thread. An error leaves the bar with its solid colors.
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: a stock window class, checked handles and local values that
        // outlive each call. The guard destroys the window on early return.
        unsafe {
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
            let window = Window(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Perch glass"),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            ));
            if window.0.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            let on = 1i32;
            DwmSetWindowAttribute(
                window.0,
                DWMWA_USE_HOSTBACKDROPBRUSH as u32,
                (&raw const on).cast(),
                size_of::<i32>() as u32,
            );
            let compositor = Compositor::new()?;
            let target = compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(windows::Win32::Foundation::HWND(window.0), false)?;
            let root = compositor.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let blur = compositor.CreateHostBackdropBrush()?;
            let sheet = || -> windows::core::Result<Sheet> {
                let visual = compositor.CreateSpriteVisual()?;
                visual.SetBrush(&blur)?;
                let shape = compositor.CreateRoundedRectangleGeometry()?;
                visual.SetClip(&compositor.CreateGeometricClipWithGeometry(&shape)?)?;
                root.Children()?.InsertAtTop(&visual)?;
                Ok(Sheet { visual, shape })
            };
            Ok(Self {
                sheets: [sheet()?, sheet()?],
                window,
                _root: root,
                _target: target,
                _compositor: compositor,
                _queue: queue,
            })
        }
    }
    pub fn hide(&self) {
        // SAFETY: the window lives as long as self.
        unsafe {
            ShowWindow(self.window.0, SW_HIDE);
        }
    }
    /// Match the bar's shapes and sit directly beneath it.
    pub fn place(&self, bar: HWND, f: Frame, panes: &[Pane]) -> windows::core::Result<()> {
        for (i, sheet) in self.sheets.iter().enumerate() {
            let Some(p) = panes.get(i) else {
                sheet.visual.SetIsVisible(false)?;
                continue;
            };
            let size = Vector2 {
                X: p.width as f32,
                Y: p.height as f32,
            };
            sheet.visual.SetOffset(Vector3 {
                X: p.x as f32,
                Y: p.y as f32,
                Z: 0.,
            })?;
            sheet.visual.SetSize(size)?;
            sheet.shape.SetSize(size)?;
            let r = p.radius as f32;
            sheet.shape.SetCornerRadius(Vector2 { X: r, Y: r })?;
            sheet.visual.SetIsVisible(true)?;
        }
        // SAFETY: both windows belong to this thread.
        unsafe {
            SetWindowPos(
                self.window.0,
                bar,
                f.x,
                f.y,
                f.width,
                f.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        Ok(())
    }
}
