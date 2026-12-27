//! Single-window egui integration. Keep one software surface and copy it to
//! Windows on redraw. The event loop sleeps between input, timers and jobs.
use crate::{App, paint::Painter, style};
use egui::{Context, ViewportId};
use std::{error::Error, mem::size_of, time::Instant};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, ReleaseDC, SetDIBitsToDevice,
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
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
}

impl Surface {
    fn new(events: &ActiveEventLoop, ctx: &Context) -> Result<Self, Box<dyn Error>> {
        let icon = Icon::from_rgba(style::LOGO.to_vec(), 128, 128)?;
        let attrs = Window::default_attributes()
            .with_title("Unlatch")
            .with_window_icon(Some(icon))
            .with_inner_size(LogicalSize::new(1130., 752.))
            .with_min_inner_size(LogicalSize::new(820., 550.))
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
        })
    }

    fn render(&mut self, ctx: &Context, app: &mut App) -> Result<bool, Box<dyn Error>> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 || self.window.is_minimized() == Some(true) {
            return Ok(false);
        }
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
        let pixels = self.painter.paint(
            size,
            output.pixels_per_point,
            style::PAPER,
            &meshes,
            output.textures_delta,
        );
        if !self.shown {
            self.shown = true;
            self.window.set_visible(true);
        }
        present(&self.window, size, pixels)?;
        #[cfg(feature = "preview")]
        {
            if crate::preview::capture(app, size, pixels) {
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
            WindowEvent::CloseRequested | WindowEvent::Destroyed => events.exit(),
            WindowEvent::RedrawRequested => self.draw(events),
            _ => {
                if let Some(s) = &mut self.surface
                    && s.input.on_window_event(&s.window, &event).repaint
                {
                    s.window.request_redraw();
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

fn present(
    window: &Window,
    [width, height]: [usize; 2],
    pixels: &[u32],
) -> Result<(), Box<dyn Error>> {
    let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
        return Err("Expected a Windows window handle".into());
    };
    if width.checked_mul(height) != Some(pixels.len()) {
        return Err("Invalid display surface size".into());
    }
    let hwnd = handle.hwnd.get() as *mut _;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: i32::try_from(width)?,
            biHeight: -i32::try_from(height)?,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: called on the owning thread with a live window. Each 32-bit row
    // is DWORD-aligned. The negative height describes the top-down pixel slice.
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return Err("Windows could not open the window device context".into());
        }
        SetDIBitsToDevice(
            dc,
            0,
            0,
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
        ReleaseDC(hwnd, dc);
    }
    Ok(())
}
