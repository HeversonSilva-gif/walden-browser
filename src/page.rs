use crate::{
    Wake,
    desktop::{self, Area, Graphics, Result},
    media,
    model::{Id, web_url},
    network::Shield,
    store::Link,
};
use servo::{
    JSValue, LoadStatus, NavigationRequest, PermissionRequest, RenderingContext, Servo,
    WebResourceLoad, WebView, WebViewBuilder, WebViewDelegate,
};
use std::{cell::Cell, rc::Rc};
use url::Url;
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::{Window, WindowLevel},
};

#[derive(Clone, Debug)]
pub enum Capture {
    Note(std::time::Instant),
    Favorite,
    Session(usize, usize),
    Sample,
}

struct Delegate {
    id: Id,
    changed_pending: Cell<bool>,
    dirty: Cell<bool>,
    events: EventLoopProxy<Wake>,
    shield: Rc<Shield>,
    blocked: Cell<u32>,
    frames: Cell<u64>,
    generation: Cell<u64>,
}

impl Delegate {
    fn changed(&self) {
        if !self.changed_pending.replace(true) {
            let _ = self.events.send_event(Wake::Changed(self.id));
        }
    }
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.frames.set(self.frames.get().saturating_add(1));
        self.dirty.set(true);
    }
    fn notify_page_title_changed(&self, _: WebView, _: Option<String>) {
        self.changed()
    }
    fn notify_favicon_changed(&self, _: WebView) {
        self.changed()
    }
    fn notify_history_changed(&self, _: WebView, _: Vec<Url>, _: usize) {
        self.changed()
    }
    fn notify_url_changed(&self, _: WebView, _: Url) {
        self.generation.set(self.generation.get().wrapping_add(1));
        let _ = self.events.send_event(Wake::Navigation(self.id));
    }
    fn notify_load_status_changed(&self, _: WebView, status: LoadStatus) {
        if matches!(status, LoadStatus::Started) {
            // This notification can arrive after the document's first
            // subresources. It must not erase blocks already counted.
            self.generation.set(self.generation.get().wrapping_add(1));
            let _ = self.events.send_event(Wake::Navigation(self.id));
        }
        self.changed();
    }
    fn notify_crashed(&self, _: WebView, _: String, _: Option<String>) {
        let _ = self.events.send_event(Wake::Failed(self.id));
    }
    fn request_permission(&self, _: WebView, request: PermissionRequest) {
        request.deny()
    }
    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        if web_url(&request.url) || request.url.as_str() == "about:blank" {
            request.allow()
        } else {
            request.deny()
        }
    }
    fn load_web_resource(&self, view: WebView, load: WebResourceLoad) {
        // The main request is the boundary for this document, including
        // reloads where Servo may omit the Started notification altogether.
        if load.request().is_for_main_frame {
            self.blocked.set(0);
        }
        let before = self.blocked.get();
        self.shield.respond(view.url(), load, &self.blocked);
        if self.blocked.get() != before {
            // A later script or image need not produce another lifecycle
            // notification. Coalesce with any pending UI update.
            self.changed();
        }
    }
}

pub struct Page {
    pub view: WebView,
    pub gfx: Rc<dyn RenderingContext>,
    shared: bool,
    delegate: Rc<Delegate>,
    pub window: Rc<Window>,
    pub pip: Option<Window>,
    pub pip_hidden: bool,
    pub area: Area,
    pub cursor: PhysicalPosition<f64>,
    pub visible: bool,
    pub resume: Option<Link>,
    pub ready: bool,
    pub hidden_test: bool,
    last_draw: Cell<std::time::Instant>,
    pub draws: Cell<u64>,
}

impl Page {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        events: &ActiveEventLoop,
        parent: &Window,
        proxy: EventLoopProxy<Wake>,
        servo: &Servo,
        id: Id,
        url: Url,
        area: Area,
        shield: Rc<Shield>,
        hidden_test: bool,
        shared: Option<&Graphics>,
    ) -> Result<Self> {
        let window = Rc::new(desktop::child(events, parent, area)?);
        let gfx: Rc<dyn RenderingContext> = if let Some(parent) = shared {
            parent
                .make_current()
                .map_err(|e| format!("OpenGL indisponível. {e:?}"))?;
            Rc::new(parent.offscreen_context(area.size()))
        } else {
            desktop::context(events, &window)?
        };
        let delegate = Rc::new(Delegate {
            id,
            changed_pending: Cell::new(false),
            dirty: Cell::new(false),
            events: proxy,
            shield,
            blocked: Cell::new(0),
            frames: Cell::new(0),
            generation: Cell::new(0),
        });
        let view = WebViewBuilder::new(servo, gfx.clone())
            .url(url)
            .hidpi_scale_factor(euclid::Scale::new(window.scale_factor() as f32))
            .delegate(delegate.clone())
            .build();
        Ok(Self {
            window,
            gfx,
            view,
            delegate,
            pip: None,
            pip_hidden: false,
            area: Area::default(),
            shared: shared.is_some(),
            cursor: PhysicalPosition::default(),
            visible: false,
            resume: None,
            ready: false,
            hidden_test,
            last_draw: Cell::new(std::time::Instant::now()),
            draws: Cell::new(0),
        })
    }
    pub fn frames(&self) -> u64 {
        self.delegate.frames.get()
    }
    pub fn acknowledge(&self) {
        self.delegate.changed_pending.set(false);
    }
    pub fn generation(&self) -> u64 {
        self.delegate.generation.get()
    }
    pub fn blocked(&self) -> u32 {
        self.delegate.blocked.get()
    }
    pub fn reload(&mut self) {
        self.ready = false;
        self.delegate
            .generation
            .set(self.generation().wrapping_add(1));
        self.view.reload();
    }
    pub fn set_area(&mut self, area: Area, visible: bool, radius: i32) {
        if !visible {
            if self.visible {
                self.window.set_visible(false);
                self.view.set_focused(false);
                self.view.hide();
                self.visible = false;
            }
            return;
        }
        let was = self.visible;
        if !was || self.area != area {
            let _ = self.gfx.make_current();
            area.place(&self.window, radius);
            self.view
                .set_hidpi_scale_factor(euclid::Scale::new(self.window.scale_factor() as f32));
            self.view.resize(area.size());
            self.area = area;
        }
        if !was {
            self.view.show();
            self.visible = true;
            self.repaint();
            self.window.set_visible(!self.hidden_test);
            self.window.request_redraw();
        }
    }
    pub fn repaint(&self) {
        self.delegate.dirty.set(true)
    }

    // Servo can deliver frames faster than the monitor, including to windows
    // without WM_PAINT. Coalesce notifications, then drain the latest frame.
    pub fn draw_due(&self, now: std::time::Instant, videos: u32) -> Option<std::time::Instant> {
        if !self.visible || self.frames() == 0 || !self.delegate.dirty.get() {
            return None;
        }
        let focused = self.pip.as_ref().is_some_and(|w| w.has_focus()) || self.window.has_focus();
        let at =
            self.last_draw.get() + crate::model::frame_period(videos, self.pip.is_some(), focused);
        if now < at {
            return Some(at);
        }
        self.paint(None);
        None
    }
    pub fn paint(&self, image: Option<&std::path::Path>) {
        if !self.visible || self.frames() == 0 {
            return;
        }
        if self.gfx.make_current().is_err() {
            return;
        }
        self.delegate.dirty.set(false);
        self.draws.set(self.draws.get() + 1);
        self.last_draw.set(std::time::Instant::now());
        self.view.paint();
        if let Some(path) = image {
            let _ = desktop::snapshot(self.gfx.as_ref(), path);
        }
        if self.shared {
            desktop::copy_frame(&self.window, self.gfx.as_ref());
        }
        self.gfx.present();
    }
    pub fn script(&self, script: impl ToString) {
        self.view.evaluate_javascript(script, |_| {});
    }
    fn query(
        &self,
        script: impl ToString,
        callback: impl FnOnce(Id, u64, JSValue) -> Wake + 'static,
    ) {
        let events = self.delegate.events.clone();
        let id = self.delegate.id;
        let generation = self.generation();
        self.view.evaluate_javascript(script, move |v| {
            let _ = events.send_event(callback(id, generation, v.unwrap_or(JSValue::Undefined)));
        });
    }
    pub fn context(&self, at: PhysicalPosition<f64>) {
        let scale = self.view.device_pixels_per_css_pixel().get() as f64;
        self.query(
            media::video_at(at.x / scale, at.y / scale),
            move |id, generation, result| {
                let index = match result {
                    JSValue::Number(v) if v >= 0. => Some(v as u32),
                    _ => None,
                };
                Wake::Context(id, generation, at, index)
            },
        );
    }
    pub fn capture(&self, mut link: Link, kind: Capture, index: Option<u32>) {
        self.query(media::position(index), move |id, generation, v| {
            if let JSValue::Array(fields) = v {
                if let Some(JSValue::Number(y)) = fields.first() {
                    link.scroll = *y as u32;
                }
                if let Some(JSValue::Number(t)) = fields
                    .get(1)
                    .filter(|v| matches!(v,JSValue::Number(t) if t.is_finite() && *t>=0.))
                {
                    link.seconds = Some(*t);
                }
            }
            Wake::Captured(id, generation, kind, link)
        });
    }
    pub fn selection(&self, rev: u64) {
        self.query(
            "String(window.getSelection() || '').trim().slice(0, 6000)",
            move |id, generation, v| {
                let s = if let JSValue::String(s) = v {
                    s.chars().take(6000).collect()
                } else {
                    String::new()
                };
                Wake::Selection(id, generation, rev, s)
            },
        )
    }
    pub fn begin_pip(&self, index: u32) {
        self.query(media::float(index), |id, generation, v| {
            Wake::Float(id, generation, matches!(v, JSValue::Boolean(true)))
        });
    }

    pub fn open_pip(
        &mut self,
        events: &ActiveEventLoop,
        parent: &Window,
        number: u32,
    ) -> Result<()> {
        if self.pip.is_some() {
            return Ok(());
        }
        let title = self
            .view
            .page_title()
            .unwrap_or_default()
            .chars()
            .take(72)
            .collect::<String>();
        let attrs = Window::default_attributes()
            .with_title(format!("Walden  ·  {title}"))
            .with_window_icon(crate::window::icon())
            .with_visible(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(416., 234.))
            .with_min_inner_size(LogicalSize::new(195., 110.));
        let floating = events.create_window(attrs).map_err(|e| e.to_string())?;
        if let Some(monitor) = parent.current_monitor() {
            let origin = monitor.position();
            let size = monitor.size();
            let offset = 24 * (number % 8) as i32;
            floating.set_outer_position(PhysicalPosition::new(
                origin.x
                    + (size.width as i32 - floating.outer_size().width as i32 - 50 - offset).max(0),
                origin.y
                    + (size.height as i32 - floating.outer_size().height as i32 - 90 - offset)
                        .max(0),
            ));
        }
        desktop::attach(&self.window, &floating)?;
        self.area = Area::default();
        floating.set_visible(!self.hidden_test);
        self.pip = Some(floating);
        self.sync_pip();
        Ok(())
    }
    pub fn sync_pip(&mut self) {
        if !self.pip_hidden
            && let Some(pip) = &self.pip
        {
            let size = pip.inner_size();
            if size.width > 0 && size.height > 0 {
                self.set_area(
                    Area {
                        x: 0,
                        y: 0,
                        w: size.width,
                        h: size.height,
                    },
                    true,
                    0,
                );
            }
        }
    }
    pub fn return_pip(&mut self, parent: &Window) -> Result<()> {
        if self.pip.is_some() {
            desktop::attach(&self.window, parent)?;
            self.pip = None;
            self.pip_hidden = false;
            self.area = Area::default();
        }
        self.script(media::RESTORE);
        Ok(())
    }
}
