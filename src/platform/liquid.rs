//! Liquid glass behind the bar: the live desktop, bent and lit by `liquid-rust`.
//!
//! The glass is a click-through window directly beneath the bar. A worker thread
//! captures the monitor, takes the part behind the bar and draws glass over it.
//! Both windows leave screen captures, otherwise the glass would show itself.
use super::window::{Frame, Pane};
use liquid_rust::{Glass as Sheet, Material, Rect, Renderer, Scene, Shape, Tone};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::Common::*, Dxgi::IDXGIDevice,
            Gdi::HMONITOR,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RO_INIT_MULTITHREADED, RoInitialize,
        },
    },
    core::Interface,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::w,
};

type Fault = Box<dyn std::error::Error + Send + Sync>;

enum Signal {
    Place,
    Desktop,
    Quit,
}
#[derive(Clone, Debug, PartialEq)]
struct Layout {
    frame: Frame,
    panes: Vec<Pane>,
    scale: f32,
}
#[derive(Debug)]
pub struct Liquid {
    state: Arc<State>,
    signals: Sender<Signal>,
    layout: Arc<Mutex<Option<Layout>>>,
    worker: Option<JoinHandle<()>>,
    bar: Arc<AtomicUsize>,
    // Last, so the worker is done with it first.
    window: Window,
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
impl Drop for Liquid {
    fn drop(&mut self) {
        let _ = self.signals.send(Signal::Quit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn captured(window: HWND, on: bool) -> bool {
    let affinity = if on { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
    // SAFETY: a window of this process. A stale handle only fails.
    unsafe { SetWindowDisplayAffinity(window, affinity) != 0 }
}

/// Where the worker is. Every change asks the UI thread to place the bar again.
#[derive(Debug, Default)]
struct State(AtomicU8);
const STARTING: u8 = 0;
const LIVE: u8 = 1;
const STOPPED: u8 = 2;
impl State {
    fn set(&self, to: u8) {
        if self.0.swap(to, Ordering::AcqRel) != to {
            super::window::reposition();
        }
    }
    fn get(&self) -> u8 {
        self.0.load(Ordering::Acquire)
    }
}
/// Covers a panic in the graphics driver too.
struct Stopped(Arc<State>);
impl Drop for Stopped {
    fn drop(&mut self) {
        self.0.set(STOPPED)
    }
}

impl Liquid {
    /// Call on the UI thread. The glass itself starts in the background, which
    /// takes about a second.
    pub fn new() -> Result<Self, Fault> {
        // SAFETY: a stock window class with checked creation.
        let window = unsafe {
            Window(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Perch liquid glass"),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            ))
        };
        if window.0.is_null() || !captured(window.0, false) {
            return Err(windows::core::Error::from_thread().into());
        }
        let layout = Arc::new(Mutex::new(None));
        let bar = Arc::new(AtomicUsize::new(0));
        let (signals, inbox) = mpsc::channel();
        let state = Arc::new(State::default());
        let worker = std::thread::Builder::new()
            .name("Perch glass".into())
            .spawn({
                let (layout, bar, signals) = (layout.clone(), bar.clone(), signals.clone());
                let state = state.clone();
                let handle = window.0 as usize;
                move || {
                    let stopped = Stopped(state);
                    // A driver update or a changed display can end a session that
                    // worked. One that never draws is not tried for long.
                    let mut tries = 0;
                    while tries < 3 {
                        let result =
                            Worker::new(handle, signals.clone(), &layout, &bar, &stopped.0)
                                .and_then(|mut worker| worker.run(&inbox));
                        let Err(e) = result else { return };
                        eprintln!("Perch glass: {e}");
                        tries = if stopped.0.get() == LIVE {
                            0
                        } else {
                            tries + 1
                        };
                        stopped.0.set(STARTING);
                        let until = Instant::now() + Duration::from_secs(2);
                        loop {
                            match inbox
                                .recv_timeout(until.saturating_duration_since(Instant::now()))
                            {
                                Ok(Signal::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                                Ok(_) if Instant::now() < until => {}
                                _ => break,
                            }
                        }
                    }
                }
            })?;
        Ok(Self {
            state,
            signals,
            layout,
            worker: Some(worker),
            bar,
            window,
        })
    }
    pub fn starting(&self) -> bool {
        self.state.get() == STARTING
    }
    pub fn hide(&self) {
        *self.layout.lock().unwrap() = None;
        let _ = self.signals.send(Signal::Place);
        captured(self.bar.swap(0, Ordering::Relaxed) as HWND, true);
        // SAFETY: the window lives as long as self.
        unsafe {
            ShowWindow(self.window.0, SW_HIDE);
        }
    }
    /// Match the bar's shapes and sit directly beneath it. False until the glass
    /// has drawn something.
    pub fn place(&self, bar: HWND, f: Frame, panes: &[Pane]) -> Result<bool, Fault> {
        if self.state.get() == STOPPED {
            return Err("the glass has stopped".into());
        }
        if self.bar.load(Ordering::Relaxed) != bar as usize {
            if !captured(bar, false) {
                return Err("the bar cannot leave screen captures".into());
            }
            self.bar.store(bar as usize, Ordering::Relaxed);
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
            *self.layout.lock().unwrap() = Some(Layout {
                frame: f,
                panes: panes.to_vec(),
                scale: GetDpiForWindow(bar).max(96) as f32 / 96.,
            });
        }
        self.signals.send(Signal::Place)?;
        Ok(self.state.get() == LIVE)
    }
}

/// One monitor's live picture. Closing a session is final, so moving to another
/// monitor starts a new one.
struct Desktop {
    monitor: usize,
    origin: (i32, i32),
    size: SizeInt32,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    arrived: i64,
    latest: Option<Direct3D11CaptureFrame>,
}
impl Drop for Desktop {
    fn drop(&mut self) {
        if let Some(frame) = self.latest.take() {
            let _ = frame.Close();
        }
        let _ = self.pool.RemoveFrameArrived(self.arrived);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Whether this frame changed anything behind the bar. Windows versions that
/// cannot tell count as a yes.
fn touches(frame: &Direct3D11CaptureFrame, x: i32, y: i32, f: Frame) -> bool {
    let Ok(regions) = frame.DirtyRegions() else {
        return true;
    };
    regions
        .into_iter()
        .any(|r| r.X < x + f.width && r.X + r.Width > x && r.Y < y + f.height && r.Y + r.Height > y)
}

struct Worker<'a> {
    state: &'a State,
    window: usize,
    signals: Sender<Signal>,
    layout: &'a Mutex<Option<Layout>>,
    bar: &'a AtomicUsize,
    d3d: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    items: Vec<(usize, GraphicsCaptureItem)>,
    desktop: Option<Desktop>,
    staging: Option<(ID3D11Texture2D, (u32, u32))>,
    pixels: Vec<u8>,
    painter: Painter,
    shown: Option<Layout>,
}

impl<'a> Worker<'a> {
    fn new(
        window: usize,
        signals: Sender<Signal>,
        layout: &'a Mutex<Option<Layout>>,
        bar: &'a AtomicUsize,
        state: &'a State,
    ) -> Result<Self, Fault> {
        // SAFETY: COM output pointers are checked, and every object stays on
        // this thread apart from the free-threaded frame pool.
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let (mut d3d, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                Some(&mut context),
            )?;
            let d3d: ID3D11Device = d3d.ok_or("no Direct3D device")?;
            let winrt =
                CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)?.cast()?;
            Ok(Self {
                state,
                window,
                signals,
                layout,
                bar,
                d3d,
                context: context.ok_or("no Direct3D context")?,
                winrt,
                items: Vec::new(),
                desktop: None,
                staging: None,
                pixels: Vec::new(),
                painter: Painter::new(window)?,
                shown: None,
            })
        }
    }
    /// Returns when the glass is dropped. An error means the session is lost.
    fn run(&mut self, inbox: &Receiver<Signal>) -> Result<(), Fault> {
        // Lets a development build pose for test pictures. After this long the
        // glass holds still and both windows show up in captures.
        let freeze = cfg!(debug_assertions)
            .then(|| std::env::var("PERCH_GLASS_FREEZE_MS").ok()?.parse().ok())
            .flatten()
            .map(|ms| Instant::now() + Duration::from_millis(ms));
        // The bar may have been placed before this session began.
        let mut next = Some(Signal::Place);
        loop {
            let first = match (next.take(), freeze) {
                (Some(signal), _) => signal,
                (_, Some(at)) => inbox
                    .recv_timeout(at.saturating_duration_since(Instant::now()))
                    .unwrap_or(Signal::Desktop),
                _ => inbox.recv().unwrap_or(Signal::Quit),
            };
            // Catch up in one go. Only the newest state matters.
            if std::iter::once(first)
                .chain(inbox.try_iter())
                .any(|s| matches!(s, Signal::Quit))
            {
                return Ok(());
            }
            if freeze.is_some_and(|at| Instant::now() >= at) && self.shown.is_some() {
                self.desktop = None;
                captured(self.window as HWND, true);
                captured(self.bar.load(Ordering::Relaxed) as HWND, true);
                while !matches!(inbox.recv(), Ok(Signal::Quit) | Err(_)) {}
                return Ok(());
            }
            let layout = self.layout.lock().unwrap().clone();
            if let Some(layout) = layout {
                self.draw(layout)?;
            } else {
                self.desktop = None;
                self.shown = None;
            }
        }
    }
    fn watch(&mut self) -> Result<(), Fault> {
        // SAFETY: plain window and monitor queries, then a WinRT session whose
        // callback only sends on a channel.
        unsafe {
            let monitor = MonitorFromWindow(self.window as HWND, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(monitor, &mut info);
            let RECT { left, top, .. } = info.rcMonitor;
            if let Some(d) = &mut self.desktop
                && d.monitor == monitor as usize
            {
                d.origin = (left, top);
                return Ok(());
            }
            self.desktop = None;
            // Windows keeps a handle for every item, so each monitor gets one.
            let item = match self.items.iter().find(|i| i.0 == monitor as usize) {
                Some((_, item)) => item.clone(),
                None => {
                    let item: GraphicsCaptureItem =
                        windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>(
                        )?
                        .CreateForMonitor(HMONITOR(monitor))?;
                    self.items.push((monitor as usize, item.clone()));
                    item
                }
            };
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &self.winrt,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                size,
            )?;
            let signals = self.signals.clone();
            let arrived = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                let _ = signals.send(Signal::Desktop);
                Ok(())
            }))?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(false)?;
            // Older Windows 11 builds lack these. They only cost a border or
            // extra frames.
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 160_000 });
            session.StartCapture()?;
            self.desktop = Some(Desktop {
                monitor: monitor as usize,
                origin: (left, top),
                size,
                pool,
                session,
                arrived,
                latest: None,
            });
        }
        Ok(())
    }
    fn draw(&mut self, layout: Layout) -> Result<(), Fault> {
        self.watch()?;
        let desktop = self.desktop.as_mut().ok_or("no desktop")?;
        let f = layout.frame;
        let (x, y) = (f.x - desktop.origin.0, f.y - desktop.origin.1);
        let mut touched = self.shown.as_ref() != Some(&layout);
        while let Ok(frame) = desktop.pool.TryGetNextFrame() {
            if frame.ContentSize()? != desktop.size {
                desktop.size = frame.ContentSize()?;
                desktop.latest = None;
                drop(frame);
                desktop.pool.Recreate(
                    &self.winrt,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    desktop.size,
                )?;
                return Ok(());
            }
            touched |= touches(&frame, x, y, f);
            desktop.latest = Some(frame);
        }
        let Some(latest) = &desktop.latest else {
            return Ok(());
        };
        // Reading pixels back is the costly part, and most screen changes happen
        // away from the bar.
        if !touched {
            return Ok(());
        }
        let size = (f.width as u32, f.height as u32);
        if x < 0 || y < 0 || x + f.width > desktop.size.Width || y + f.height > desktop.size.Height
        {
            return Ok(());
        }
        // SAFETY: the box is inside the source, and the mapped rows are read
        // within their pitch before unmapping.
        let changed = unsafe {
            let source: ID3D11Texture2D = latest
                .Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?;
            if self.staging.as_ref().is_none_or(|s| s.1 != size) {
                let mut texture = None;
                self.d3d.CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Width: size.0,
                        Height: size.1,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_STAGING,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut texture),
                )?;
                self.staging = Some((texture.ok_or("no staging texture")?, size));
            }
            let staging = &self.staging.as_ref().ok_or("no staging texture")?.0;
            self.context.CopySubresourceRegion(
                staging,
                0,
                0,
                0,
                0,
                &source,
                0,
                Some(&D3D11_BOX {
                    left: x as u32,
                    top: y as u32,
                    front: 0,
                    right: x as u32 + size.0,
                    bottom: y as u32 + size.1,
                    back: 1,
                }),
            );
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let row = size.0 as usize * 4;
            let mut changed = self.pixels.len() != row * size.1 as usize;
            self.pixels.resize(row * size.1 as usize, 0);
            for (i, to) in self.pixels.chunks_exact_mut(row).enumerate() {
                let from = std::slice::from_raw_parts(
                    map.pData.cast::<u8>().add(i * map.RowPitch as usize),
                    row,
                );
                if to != from {
                    to.copy_from_slice(from);
                    changed = true;
                }
            }
            self.context.Unmap(staging, 0);
            changed
        };
        if changed || self.shown.as_ref() != Some(&layout) {
            self.shown = None;
            if self.painter.paint(&self.pixels, size, &layout)? {
                self.shown = Some(layout);
                self.state.set(LIVE);
            }
        }
        Ok(())
    }
}

/// Dark enough for white labels, clear enough to see what is behind.
fn material() -> Material {
    // Pulls bright content down and leaves dark content alone.
    let tone = Tone {
        lift: 0.05,
        darken_to: 0.12,
        darken: 0.66,
        ..Tone::NONE
    };
    Material {
        depth: 18.,
        frost: 3.2,
        refraction: 1.,
        dispersion: 0.5,
        splay: 0.35,
        specular: 0.7,
        rim: 0.22,
        rim_shade: 0.05,
        hairline: 0.12,
        dim: 0.12,
        light_tone: tone,
        dark_tone: tone,
        ..Material::clear()
    }
}

struct Canvas {
    size: (u32, u32),
    content: wgpu::Texture,
    content_view: wgpu::TextureView,
    glass_view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}
struct Painter {
    failed: Arc<AtomicBool>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    mask: wgpu::RenderPipeline,
    shapes: wgpu::Buffer,
    canvas: Option<Canvas>,
}

/// Cuts the finished picture to the rounded shapes, as premultiplied sRGB.
const MASK: &str = "
struct Panes { box: array<vec4f, 2>, radius: vec4f };
@group(0) @binding(0) var<uniform> panes: Panes;
@group(0) @binding(1) var picture: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {
    var a = 0.0;
    for (var i = 0; i < 2; i++) {
        let b = panes.box[i];
        let r = panes.radius[i];
        let q = abs(p.xy - b.xy) - b.zw + r;
        let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
        a = max(a, clamp(0.5 - d, 0.0, 1.0));
    }
    return vec4f(textureLoad(picture, vec2i(p.xy), 0).rgb * a, a);
}";

const LINEAR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const SRGB: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;

impl Painter {
    fn new(window: usize) -> Result<Self, Fault> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        desc.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
        let instance = wgpu::Instance::new(desc);
        let handle = raw_window_handle::Win32WindowHandle::new(
            std::num::NonZeroIsize::new(window as isize).ok_or("no window")?,
        );
        // SAFETY: Liquid joins this thread before it destroys the window.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(raw_window_handle::WindowsDisplayHandle::new().into()),
                raw_window_handle: handle.into(),
            })?
        };
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            }))?;
        // The default handler panics.
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        device.on_uncaptured_error(Arc::new(move |_| flag.store(true, Ordering::Release)));
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or("no surface")?;
        config.format = LINEAR;
        config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 1;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(MASK.into()),
        });
        let mask = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(LINEAR.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let shapes = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            failed,
            renderer: Renderer::new(&device, SRGB),
            surface,
            config,
            device,
            queue,
            mask,
            shapes,
            canvas: None,
        })
    }
    fn canvas(&self, size: (u32, u32)) -> Canvas {
        let texture = |usage, views: &[wgpu::TextureFormat]| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SRGB,
                usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: views,
            })
        };
        let content = texture(wgpu::TextureUsages::COPY_DST, &[]);
        let glass = texture(wgpu::TextureUsages::RENDER_ATTACHMENT, &[LINEAR]);
        let encoded = glass.create_view(&wgpu::TextureViewDescriptor {
            format: Some(LINEAR),
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            ..Default::default()
        });
        Canvas {
            size,
            content_view: content.create_view(&Default::default()),
            content,
            glass_view: glass.create_view(&Default::default()),
            bind: self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.mask.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.shapes.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&encoded),
                    },
                ],
            }),
        }
    }
    fn paint(&mut self, pixels: &[u8], size: (u32, u32), layout: &Layout) -> Result<bool, Fault> {
        if self.canvas.as_ref().is_none_or(|c| c.size != size) {
            self.canvas = Some(self.canvas(size));
            (self.config.width, self.config.height) = size;
            self.surface.configure(&self.device, &self.config);
        }
        let canvas = self.canvas.as_ref().ok_or("no canvas")?;
        self.queue.write_texture(
            canvas.content.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.0 * 4),
                rows_per_image: Some(size.1),
            },
            canvas.content.size(),
        );
        let mut scene = Scene::new();
        scene.physics = false;
        scene.appearance.dark = true;
        let mut shapes = [0f32; 12];
        for (i, p) in layout.panes.iter().take(2).enumerate() {
            let [x, y, w, h, r] = [p.x, p.y, p.width, p.height, p.radius].map(|n| n as f32);
            let s = layout.scale;
            scene.add(
                Sheet::new(Rect::new(x / s, y / s, w / s, h / s))
                    .shape(Shape::Circular(r / s))
                    .material(material()),
            );
            shapes[i * 4..i * 4 + 4].copy_from_slice(&[x + w / 2., y + h / 2., w / 2., h / 2.]);
            shapes[8 + i] = r;
        }
        if layout.panes.len() < 2 {
            shapes[4..8].copy_from_slice(&[-1e4, -1e4, 0., 0.]);
        }
        scene.update(1.);
        let bytes: Vec<u8> = shapes.iter().flat_map(|n| n.to_le_bytes()).collect();
        self.queue.write_buffer(&self.shapes, 0, &bytes);
        use wgpu::CurrentSurfaceTexture as Next;
        let mut next = self.surface.get_current_texture();
        if matches!(next, Next::Outdated) {
            self.surface.configure(&self.device, &self.config);
            next = self.surface.get_current_texture();
        }
        let target = match next {
            Next::Success(t) | Next::Suboptimal(t) => t,
            Next::Timeout | Next::Occluded | Next::Outdated => return Ok(false),
            _ => return Err("the glass surface was lost".into()),
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.renderer.render(
            &self.device,
            &self.queue,
            &mut encoder,
            &liquid_rust::Frame {
                content: &canvas.content_view,
                target: &canvas.glass_view,
                size,
                scale: layout.scale,
                content_changed: true,
            },
            &scene,
        );
        let view = target.texture.create_view(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.mask);
            pass.set_bind_group(0, &canvas.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(target);
        if self.failed.load(Ordering::Acquire) {
            return Err("the graphics device failed".into());
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

    fn handles() -> u32 {
        let mut n = 0;
        // SAFETY: the pseudo handle needs no cleanup.
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
        n
    }

    #[test]
    #[ignore = "captures the visible desktop and needs a graphics card"]
    fn native_liquid_glass_returns_after_hiding_without_leaking() {
        // SAFETY: a stock window owned by this thread and destroyed by its guard.
        let bar = Window(unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Perch glass test"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        });
        let glass = Liquid::new().unwrap();
        let place = |x| {
            let frame = Frame {
                x,
                y: 300,
                width: 300,
                height: 46,
                radius: 23,
                edge: false,
            };
            let pane = Pane {
                x: 0,
                y: 0,
                width: 300,
                height: 46,
                radius: 23,
            };
            glass.place(bar.0, frame, &[pane])
        };
        let affinity = || {
            let mut a = 0;
            // SAFETY: the window outlives the call.
            unsafe { GetWindowDisplayAffinity(bar.0, &mut a) };
            a
        };
        assert!(!place(300).unwrap());
        assert_eq!(affinity(), WDA_EXCLUDEFROMCAPTURE);
        let began = Instant::now();
        while glass.starting() && began.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(place(300).unwrap(), "the glass never drew");
        let cycle = |n| {
            for i in 0..n {
                glass.hide();
                assert_eq!(affinity(), WDA_NONE);
                std::thread::sleep(Duration::from_millis(60));
                assert!(place(300 + i).unwrap());
                std::thread::sleep(Duration::from_millis(120));
            }
        };
        cycle(10);
        let before = handles();
        cycle(40);
        let after = handles();
        println!("handles {before} -> {after}");
        assert!(after < before + 40, "handles grew from {before} to {after}");
    }
}
