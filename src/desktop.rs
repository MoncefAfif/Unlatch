//! Single-window egui integration. Draw short bands directly into the window
//! on redraw. The event loop sleeps between input, timers and jobs.
use crate::{App, paint::Painter, style};
use egui::{Context, ViewportId};
use std::{error::Error, mem::size_of, time::Instant};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetMonitorInfoW,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SetDIBitsToDevice,
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Icon, Window, WindowId},
};

pub fn run() -> Result<(), Box<dyn Error>> {
    let events = EventLoop::<Instant>::with_user_event().build()?;
    let proxy = events.create_proxy();
    let ctx = Context::default();
    ctx.set_request_repaint_callback(move |request| {
        if let Some(time) = Instant::now().checked_add(request.delay) {
            let _ = proxy.send_event(time);
        }
    });
    // Inventory work can run alongside creation of the native window.
    let mut host = Host {
        app: App::new(&ctx),
        ctx,
        surface: None,
        deadline: None,
        error: None,
    };
    events.run_app(&mut host)?;
    if let Some(error) = host.error {
        return Err(error);
    }
    Ok(())
}

struct Host {
    app: App,
    ctx: Context,
    surface: Option<Surface>,
    deadline: Option<Instant>,
    error: Option<Box<dyn Error>>,
}

struct Surface {
    window: Window,
    input: egui_winit::State,
    painter: Painter,
    shown: bool,
    monitor: Option<WorkArea>,
    check_monitor: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct WorkArea {
    origin: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    scale: f64,
}

impl WorkArea {
    fn for_window(window: &Window) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the window is live and the sized MONITORINFO is writable.
        unsafe {
            let monitor = MonitorFromWindow(handle.hwnd.get() as *mut _, MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
        }
        let r = info.rcWork;
        Some(Self {
            origin: PhysicalPosition::new(r.left, r.top),
            size: PhysicalSize::new(r.right.abs_diff(r.left), r.bottom.abs_diff(r.top)),
            scale: window.scale_factor(),
        })
    }

    fn fit(
        self,
        position: PhysicalPosition<i32>,
        size: PhysicalSize<u32>,
        frame: PhysicalSize<u32>,
    ) -> (PhysicalPosition<i32>, PhysicalSize<u32>, PhysicalSize<u32>) {
        // Work areas exclude the taskbar, but still have to fit the title bar and borders.
        let w = self.size.width.saturating_sub(frame.width).max(1);
        let h = self.size.height.saturating_sub(frame.height).max(1);
        let min = LogicalSize::new(820., 550.).to_physical::<u32>(self.scale);
        let min = PhysicalSize::new(min.width.min(w), min.height.min(h));
        let inner = PhysicalSize::new(
            size.width.clamp(min.width, w),
            size.height.clamp(min.height, h),
        );
        let left = self.origin.x;
        let top = self.origin.y;
        let pos = PhysicalPosition::new(
            position.x.clamp(left, left + (w - inner.width) as i32),
            position.y.clamp(top, top + (h - inner.height) as i32),
        );
        (pos, inner, min)
    }
}

pub(super) fn compact_zoom(size: PhysicalSize<u32>, scale: f64) -> f32 {
    let logical = size.to_logical::<f64>(scale);
    (logical.width / 770.).min(logical.height / 440.).min(1.) as f32
}

impl Surface {
    fn new(events: &ActiveEventLoop, ctx: &Context) -> Result<Self, Box<dyn Error>> {
        let icon = Icon::from_rgba(style::LOGO.to_vec(), 128, 128)?;
        let attrs = Window::default_attributes()
            .with_title("Unlatch")
            .with_window_icon(Some(icon))
            .with_inner_size(LogicalSize::new(1130., 752.))
            .with_visible(false);
        let window = events.create_window(attrs)?;
        let input = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(2048),
        );
        Ok(Self {
            window,
            input,
            painter: Painter::default(),
            shown: false,
            monitor: None,
            check_monitor: true,
        })
    }

    fn fit_monitor(&mut self, ctx: &Context) {
        let Some(area) = WorkArea::for_window(&self.window) else {
            self.window
                .set_min_inner_size(Some(LogicalSize::new(820., 550.)));
            return;
        };
        if self.monitor == Some(area) {
            return;
        }
        let current = self.window.inner_size();
        let outer = self.window.outer_size();
        let frame = PhysicalSize::new(
            outer.width.saturating_sub(current.width),
            outer.height.saturating_sub(current.height),
        );
        let origin = self.window.outer_position().unwrap_or(area.origin);
        let (position, size, minimum) = area.fit(origin, current, frame);
        self.window.set_min_inner_size(Some(minimum));
        if !self.window.is_maximized() {
            if size != current {
                let _ = self.window.request_inner_size(size);
            }
            if position != origin {
                self.window.set_outer_position(position);
            }
        }
        // Apply before egui-winit computes screen coordinates. Both pointer events
        // and painting use the same scale, including on very small work areas.
        ctx.options_mut(|options| options.zoom_factor = compact_zoom(minimum, area.scale));
        self.monitor = Some(area);
    }

    fn render(&mut self, ctx: &Context, app: &mut App) -> Result<bool, Box<dyn Error>> {
        if self.window.is_minimized() == Some(true) {
            return Ok(false);
        }
        if std::mem::take(&mut self.check_monitor) {
            self.fit_monitor(ctx);
        }
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(false);
        }
        let logical = size.to_logical::<f64>(self.window.scale_factor());
        let fit = (logical.width / 770.).min(logical.height / 440.) as f32;
        ctx.options_mut(|options| {
            options.zoom_factor = (app.library.scale() as f32 / 100.).min(fit).max(0.01);
            options.zoom_with_keyboard = false;
        });
        let size = [size.width as usize, size.height as usize];
        let mut input = self.input.take_egui_input(&self.window);
        // Keep preview images independent of cursor position and keyboard input.
        #[cfg(feature = "preview")]
        input.events.clear();
        egui_winit::update_viewport_info(
            input.viewports.entry(ViewportId::ROOT).or_default(),
            ctx,
            &self.window,
            !self.shown,
        );
        let output = ctx.run(input, |ctx| app.update(ctx));
        self.input
            .handle_platform_output(&self.window, output.platform_output);
        let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
        if !self.shown {
            self.shown = true;
            self.window.set_visible(true);
        }
        let target = WindowTarget::new(&self.window)?;
        #[cfg(feature = "preview")]
        let mut capture = Vec::new();
        self.painter.paint_bands(
            size,
            output.pixels_per_point,
            style::paper(),
            &meshes,
            output.textures_delta,
            |top, pixels| {
                target.copy_rows(size[0], top, pixels);
                // Only the opt-in screenshot generator needs a contiguous image.
                #[cfg(feature = "preview")]
                if app.frame_count == 11 {
                    capture.extend_from_slice(pixels);
                }
            },
        );
        #[cfg(feature = "preview")]
        {
            if crate::preview::capture(app, size, &capture) {
                return Ok(true);
            }
            self.window.request_redraw();
        }
        Ok(false)
    }
}

impl Host {
    fn draw(&mut self, events: &ActiveEventLoop) {
        self.deadline = None;
        if let Some(surface) = &mut self.surface {
            match surface.render(&self.ctx, &mut self.app) {
                Ok(false) => (),
                Ok(true) => events.exit(),
                Err(error) => {
                    self.error = Some(error);
                    events.exit();
                }
            }
        }
    }
}

impl ApplicationHandler<Instant> for Host {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.surface.is_none() {
            match Surface::new(events, &self.ctx) {
                Ok(surface) => self.surface = Some(surface),
                Err(error) => {
                    self.error = Some(error);
                    events.exit();
                    return;
                }
            }
        }
        self.draw(events);
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested
                if self.app.windows_busy()
                    || self.app.updating()
                    || self.app.deep.is_busy()
                    || self.app.task.as_ref().is_some_and(|t| t.writing) =>
            {
                if let Some(task) = &mut self.app.task {
                    task.close_requested = true;
                    self.ctx.request_repaint();
                }
            }
            WindowEvent::CloseRequested | WindowEvent::Destroyed => events.exit(),
            WindowEvent::RedrawRequested => self.draw(events),
            _ => {
                if let Some(s) = &mut self.surface {
                    s.check_monitor |= matches!(
                        event,
                        WindowEvent::Moved(_)
                            | WindowEvent::Resized(_)
                            | WindowEvent::ScaleFactorChanged { .. }
                    );
                    if s.input.on_window_event(&s.window, &event).repaint || s.check_monitor {
                        s.window.request_redraw();
                    }
                }
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, time: Instant) {
        self.deadline = Some(self.deadline.map_or(time, |old| old.min(time)));
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Some(time) = self.deadline {
            if time > Instant::now() {
                events.set_control_flow(ControlFlow::WaitUntil(time));
                return;
            }
            self.deadline = None;
            if let Some(surface) = &self.surface {
                surface.window.request_redraw();
            }
        }
        events.set_control_flow(ControlFlow::Wait);
    }
}

// Borrow the live window for one paint pass, including during unwinding.
struct WindowTarget<'a> {
    _window: &'a Window,
    hwnd: windows_sys::Win32::Foundation::HWND,
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
}

impl<'a> WindowTarget<'a> {
    fn new(window: &'a Window) -> Result<Self, Box<dyn Error>> {
        let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
            return Err("Expected a Windows window handle".into());
        };
        let hwnd = handle.hwnd.get() as *mut _;
        // SAFETY: called on the thread that owns this live window.
        let dc = unsafe { GetDC(hwnd) };
        if dc.is_null() {
            return Err("Windows could not open the window device context".into());
        }
        Ok(Self {
            _window: window,
            hwnd,
            dc,
        })
    }

    fn copy_rows(&self, width: usize, top: usize, pixels: &[u32]) {
        assert!(width > 0 && pixels.len().is_multiple_of(width));
        let height = pixels.len() / width;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: i32::try_from(width).expect("Windows client width"),
                biHeight: -i32::try_from(height).expect("band height"),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the buffer has exactly height rows of DWORD-aligned pixels.
        // Its top-down coordinates start at zero within each band.
        unsafe {
            SetDIBitsToDevice(
                self.dc,
                0,
                top as i32,
                width as u32,
                height as u32,
                0,
                0,
                0,
                height as u32,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
        }
    }
}

impl Drop for WindowTarget<'_> {
    fn drop(&mut self) {
        // SAFETY: release exactly the DC acquired for this window on this thread.
        unsafe { ReleaseDC(self.hwnd, self.dc) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_dpi_client_and_minimum_fit_a_secondary_monitors_work_area() {
        let monitor = WorkArea {
            origin: PhysicalPosition::new(-1920, 68),
            size: PhysicalSize::new(1920, 1012),
            scale: 2.,
        };
        let (pos, size, min) = monitor.fit(
            PhysicalPosition::new(-1200, 0),
            PhysicalSize::new(2260, 1504),
            PhysicalSize::new(32, 80),
        );
        assert_eq!(pos, monitor.origin);
        assert_eq!(size, PhysicalSize::new(1888, 932));
        assert_eq!(min, PhysicalSize::new(1640, 932));
        assert_eq!(compact_zoom(min, monitor.scale), 1.);
    }

    #[test]
    fn a_fitting_window_keeps_its_placement_and_normal_minimum() {
        let monitor = WorkArea {
            origin: PhysicalPosition::new(0, 0),
            size: PhysicalSize::new(1920, 1032),
            scale: 1.,
        };
        let pos = PhysicalPosition::new(90, 130);
        let size = PhysicalSize::new(1130, 752);
        assert_eq!(
            monitor.fit(pos, size, PhysicalSize::new(16, 40)),
            (pos, size, PhysicalSize::new(820, 550))
        );
    }
}
