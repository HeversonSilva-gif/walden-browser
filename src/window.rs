use crate::{
    Wake,
    desktop::{self, Graphics, Result},
    ui::Interface,
};
use servo::RenderingContext;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use winit::{
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::{Icon, Window},
};

pub struct Shell {
    pub gui: egui::Context,
    state: egui_winit::State,
    painter: egui_glow::Painter,
    pub gfx: Graphics,
    pub window: Rc<Window>,
    pub next: Option<Instant>,
}

pub fn icon() -> Option<Icon> {
    Icon::from_rgba(
        include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec(),
        64,
        64,
    )
    .ok()
}

impl Shell {
    pub fn new(
        events: &ActiveEventLoop,
        proxy: EventLoopProxy<Wake>,
        hidden: bool,
    ) -> Result<Self> {
        let attrs = Window::default_attributes()
            .with_title("Walden")
            .with_window_icon(icon())
            .with_active(!hidden)
            .with_visible(false)
            .with_min_inner_size(LogicalSize::new(580., 445.))
            .with_inner_size(LogicalSize::new(1220., 754.));
        let window = Rc::new(events.create_window(attrs).map_err(|e| e.to_string())?);
        let gfx = desktop::context(events, &window)?;
        let painter = egui_glow::Painter::new(gfx.glow_gl_api(), "", None, false)
            .map_err(|e| e.to_string())?;
        let gui = egui::Context::default();
        let state = egui_winit::State::new(
            gui.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            Some(painter.max_texture_side()),
        );
        gui.set_request_repaint_callback(move |r| {
            if let Some(at) = Instant::now().checked_add(r.delay) {
                let _ = proxy.send_event(Wake::Repaint(at));
            }
        });
        Ok(Self {
            window,
            gfx,
            gui,
            state,
            painter,
            next: None,
        })
    }

    pub fn schedule(&mut self, at: Instant) {
        if at <= Instant::now() {
            self.window.request_redraw();
        } else {
            self.next = Some(self.next.map_or(at, |v| v.min(at)));
        }
    }

    pub fn event(&mut self, event: &WindowEvent) {
        let response = self.state.on_window_event(&self.window, event);
        if response.repaint {
            self.window.request_redraw()
        }
    }

    pub fn paint(
        &mut self,
        ui: &mut Interface,
        snapshot: Option<&std::path::Path>,
    ) -> Option<desktop::Area> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return None;
        }
        self.gfx.make_current().ok()?;
        if size != self.gfx.size() {
            self.gfx.resize(size)
        }
        self.gfx.prepare_for_rendering();
        let input = self.state.take_egui_input(&self.window);
        let mut rect = egui::Rect::NOTHING;
        let mut output = self.gui.run_ui(input, |root| rect = ui.paint(root));
        self.state
            .handle_platform_output(&self.window, output.platform_output);
        let scale = output.pixels_per_point;
        let shapes = self.gui.tessellate(output.shapes, scale);
        let dims = [size.width, size.height];
        self.painter.clear(dims, [0.897, 0.923, 0.934, 1.]);
        self.painter
            .paint_and_update_textures(dims, scale, &shapes, &mut output.textures_delta);
        if let Some(path) = snapshot {
            if let Err(e) = desktop::snapshot(self.gfx.as_ref(), path) {
                eprintln!("Captura falhou. {e}")
            }
        }
        self.gfx.present();
        if let Some(view) = output.viewport_output.get(&egui::ViewportId::ROOT) {
            let delay = view.repaint_delay;
            if delay < Duration::from_secs(3600)
                && let Some(at) = Instant::now().checked_add(delay)
            {
                self.schedule(at)
            }
        }
        Some(desktop::Area::from_rect(rect, scale))
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if self.gfx.make_current().is_ok() {
            self.painter.destroy()
        }
    }
}
