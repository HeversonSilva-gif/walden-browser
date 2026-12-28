use crate::{
    Wake, Waker, agent,
    desktop::{self, Area, Menu, Result},
    input, media,
    model::{self, Action, Id, Panel},
    network::Shield,
    page::{Capture, Page},
    smoke::Smoke,
    store::{Link, Note, Research, Storage},
    ui::{Command, Info, Interface},
    window::Shell,
};
use servo::{LoadStatus, Servo, ServoBuilder};
use std::{
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use url::Url;
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Fullscreen, WindowId},
};

mod actions;
mod events;

pub struct Browser {
    // The native children and Servo must drop before the parent window.
    pub views: HashMap<Id, Page>,
    servo: Option<Servo>,
    pub ui: Interface,
    pub shell: Shell,
    shield: Rc<Shield>,
    waker: Waker,
    area: Area,
    modifiers: ModifiersState,
    closed: Vec<Link>,
    rev: u64,
    pending_session: Option<(usize, Research, usize)>,
    save_serial: usize,
    pub test: Option<Smoke>,
    testing: bool,
    pub failure: Option<String>,
    pub restart: Option<PathBuf>,
    main_hidden: bool,
}

impl Browser {
    pub fn new(events: &ActiveEventLoop, proxy: EventLoopProxy<Wake>) -> Result<Self> {
        let test = Smoke::from_args()?;
        let folder = if test.is_some() {
            None
        } else {
            Some(
                PathBuf::from(
                    std::env::var_os("LOCALAPPDATA").ok_or("Pasta de dados indisponível")?,
                )
                .join("Walden")
                .join("Nevoa"),
            )
        };
        let storage = Storage::open(folder);
        let shield = Shield::new(storage.profile.exceptions.clone());
        let mut shell = Shell::new(events, proxy.clone(), test.is_some())?;
        let mut ui = Interface::new(&shell.gui, storage);
        if test.as_ref().is_some_and(|t| !t.install) {
            ui.updates = crate::updates::Updates::detect(false, 0);
        }
        if test.is_none() && ui.storage.error.is_none() {
            let profile = &ui.storage.profile;
            ui.updates =
                crate::updates::Updates::detect(!profile.manual_updates, profile.last_update_check);
            if let Some(report) = &ui.updates.report {
                ui.toast(report.detail.clone());
            }
        }
        let area = shell
            .paint(&mut ui, None)
            .ok_or("Não foi possível iniciar a janela")?;
        let mut app = Self {
            views: HashMap::new(),
            servo: None,
            shell,
            ui,
            shield,
            waker: Waker(proxy, Arc::new(AtomicBool::new(false))),
            area,
            modifiers: Default::default(),
            closed: vec![],
            rev: 0,
            pending_session: None,
            save_serial: 0,
            testing: test.is_some(),
            test,
            failure: None,
            restart: None,
            main_hidden: false,
        };
        if app.test.is_none() {
            app.shell.window.set_visible(true);
            app.open_arguments(events, std::env::args().skip(1));
        }
        app.shell.window.request_redraw();
        Ok(app)
    }
    pub(crate) fn open_arguments(
        &mut self,
        events: &ActiveEventLoop,
        args: impl IntoIterator<Item = String>,
    ) {
        for (index, arg) in args.into_iter().filter(|s| !s.starts_with('-')).enumerate() {
            self.perform(
                events,
                if index == 0 {
                    Command::Go(arg)
                } else {
                    Command::Open(arg)
                },
            );
        }
    }
    fn spin(&self) {
        if let Some(s) = &self.servo {
            s.spin_event_loop()
        }
    }
    pub(crate) fn render(&mut self, events: &ActiveEventLoop) {
        if let Some(area) = self.shell.paint(&mut self.ui, None) {
            let moved = self.area != area;
            self.area = area;
            if let Some(c) = self.ui.command.take() {
                self.perform(events, c)
            }
            if moved {
                self.sync();
            }
        }
    }
    pub fn close(&mut self) {
        for page in self.views.values_mut() {
            if page.pip.is_some() {
                let _ = page.return_pip(&self.shell.window);
            }
        }
        self.views.clear();
        self.spin();
        self.servo.take();
    }
    fn sync(&mut self) {
        let current = self.ui.model.active();
        let r = if self.ui.model.session.focus == 0 {
            (13. * self.shell.window.scale_factor()).round() as i32
        } else {
            0
        };
        for (id, page) in &mut self.views {
            let pip = page.pip.is_some();
            let draw = model::should_draw(*id == current, self.main_hidden, pip, page.pip_hidden);
            if pip && draw {
                page.sync_pip();
            } else {
                page.set_area(self.area, draw, r)
            }
        }
    }

    fn link(&self, id: Id) -> Option<Link> {
        let page = self.ui.pages.get(&id)?;
        if page.url.is_empty() {
            return None;
        }
        Some(Link {
            title: page.label().to_owned(),
            url: page.url.clone(),
            space: self.ui.model.tab(id)?.space,
            scroll: page.position,
            seconds: page.seconds,
        })
    }

    fn go(&mut self, events: &ActiveEventLoop, link: Link) {
        let id = self.ui.model.active();
        let Ok(url) = Url::parse(&link.url) else {
            return;
        };
        if !model::web_url(&url) {
            self.ui.toast("O Walden abre endereços HTTP e HTTPS.");
            return;
        }
        if self.views.get(&id).is_some_and(|p| p.pip.is_some()) {
            self.act(events, Action::New);
            return self.go(events, link);
        }
        self.revoke(id);
        self.ui.home_focus = false;
        self.ui.address_editing = false;
        self.ui.address_focus = false;
        self.ui.home_query.clear();
        self.ui.pages.insert(
            id,
            Info {
                title: link.title.clone(),
                url: link.url.clone(),
                loading: true,
                ..Default::default()
            },
        );
        let resume = if link.scroll > 0 || link.seconds.is_some() {
            Some(link)
        } else {
            None
        };
        if let Some(page) = self.views.get_mut(&id) {
            page.resume = resume;
            page.ready = false;
            page.view.load(url);
        } else {
            let servo = self.servo.get_or_insert_with(|| {
                // Bound per-process pools as well as each WebRender context.
                // A group of PiPs must leave cores available for input and playback.
                let prefs = servo::Preferences {
                    layout_threads: 2,
                    thread_pool_async_runtime_workers_max: 2,
                    thread_pool_canvas_workers: 1,
                    thread_pool_workers_max: 2,
                    thread_pool_fallback_workers: 2,
                    thread_pool_webrender_workers_max: 1,
                    ..Default::default()
                };
                ServoBuilder::default()
                    .opts(servo::Opts {
                        multiprocess: true,
                        temporary_storage: true,
                        ..Default::default()
                    })
                    .preferences(prefs)
                    .event_loop_waker(Box::new(self.waker.clone()))
                    .build()
            });
            let shared = (self.views.len() >= 4).then_some(&self.shell.gfx);
            match Page::new(
                events,
                &self.shell.window,
                self.waker.0.clone(),
                servo,
                id,
                url,
                self.area,
                self.shield.clone(),
                self.testing,
                shared,
            ) {
                Ok(mut page) => {
                    page.resume = resume;
                    self.views.insert(id, page);
                }
                Err(e) => {
                    if let Some(info) = self.ui.pages.get_mut(&id) {
                        info.failed = true;
                        info.loading = false;
                    }
                    self.ui.toast(e);
                }
            }
        }
        self.sync();
        if let Some(page) = self.views.get(&id) {
            if !self.testing {
                desktop::focus(&page.window);
            }
            page.view.set_focused(true);
        }
        self.spin();
        self.shell.window.request_redraw();
    }

    fn changed(&mut self, id: Id) {
        let Some(page) = self.views.get_mut(&id) else {
            return;
        };
        let Some(info) = self.ui.pages.get_mut(&id) else {
            return;
        };
        if let Some(url) = page.view.url().filter(model::web_url) {
            info.url = url.to_string()
        }
        if let Some(title) = page.view.page_title() {
            info.title = title.chars().take(220).collect()
        }
        info.back = page.view.can_go_back();
        info.forward = page.view.can_go_forward();
        info.loading = !matches!(page.view.load_status(), LoadStatus::Complete);
        if info.loading {
            page.ready = false;
        }
        if !info.loading && !page.ready {
            page.ready = true;
            if let Some(link) = page.resume.take() {
                page.script(media::seek(link.scroll, link.seconds))
            }
        }
        info.blocked = page.blocked();
        if info.icon.is_none()
            && let Some(icon) = page.view.favicon()
        {
            let dims = [icon.width as usize, icon.height as usize];
            if dims[0] <= 512
                && dims[1] <= 512
                && dims[0] > 0
                && dims[1] > 0
                && icon.data().len() == dims[0] * dims[1] * 4
            {
                let mut pixels = icon.data().to_vec();
                if matches!(icon.format, servo::PixelFormat::BGRA8) {
                    for pixel in pixels.chunks_exact_mut(4) {
                        pixel.swap(0, 2)
                    }
                }
                info.icon = Some(self.shell.gui.load_texture(
                    format!("favicon-{id}"),
                    egui::ColorImage::from_rgba_unmultiplied(dims, &pixels),
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
        self.shell.window.request_redraw();
    }

    fn revoke(&mut self, id: Id) {
        self.ui.model.apply(Action::Revoke(id));
        if self.ui.model.active() == id {
            self.ui.discard_context();
            self.rev = self.rev.wrapping_add(1);
        }
    }

    fn remove_view(&mut self, id: Id) {
        if let Some(mut p) = self.views.remove(&id)
            && p.pip.is_some()
        {
            let _ = p.return_pip(&self.shell.window);
        }
    }

    pub fn act(&mut self, events: &ActiveEventLoop, action: Action) {
        let old = self.ui.model.active();
        let old_space = self.ui.model.session.space;
        let was_focus = self.ui.model.session.focus != 0;
        let previous = if let Action::Close(id) = action {
            self.link(id)
        } else {
            None
        };
        if !self.ui.model.apply(action) {
            if matches!(action, Action::Panel(_)) && self.ui.model.session.presentation != 0 {
                self.ui
                    .toast("Pressione Esc para sair da apresentação e usar este painel.");
                self.shell.window.request_redraw();
            }
            return;
        }
        let id = self.ui.model.active();
        self.ui.pending_delete = None;
        self.ui.updates.confirm = false;
        self.ui.switch_draft(old_space);
        match action {
            Action::Close(t) => {
                if let Some(link) = previous {
                    self.closed.push(link);
                    if self.closed.len() > 24 {
                        self.closed.remove(0);
                    }
                }
                self.remove_view(t);
                self.ui.pages.remove(&t);
            }
            Action::Sleep(t) => self.remove_view(t),
            Action::Present => {
                self.revoke(id);
                self.ui.address_editing = false;
                self.ui.address_focus = false;
                self.ui.home_query.clear();
                self.ui.search.clear();
                self.ui.message = None;
                for (key, p) in &self.views {
                    if let Some(win) = &p.pip {
                        if self.ui.model.session.presentation != 0 {
                            win.set_title("Walden  ·  Vídeo")
                        } else {
                            win.set_title(&format!("Walden  ·  {}", self.ui.pages[key].label()))
                        }
                    }
                }
            }
            Action::Panel(p) => {
                if !self.ui.model.show(Panel::Agent) {
                    self.revoke(id)
                }
                self.ui.search.clear();
                self.ui.note_focus = p == Panel::Notes;
                self.ui.search_focus = matches!(p, Panel::Search | Panel::Bookmarks);
                if !self.testing {
                    desktop::focus(&self.shell.window)
                }
                if self.ui.model.show(Panel::Notes) && self.ui.note.is_empty() {
                    let index = self.ui.note_index.take();
                    self.capture_note(id, index);
                }
            }
            Action::Expand(expanded) => {
                self.ui.storage.profile.expanded = expanded;
                self.ui.save();
            }
            Action::Space(_) | Action::Select(_) => {
                self.ui.model.apply(Action::Panel(Panel::None));
            }
            _ => {}
        }
        if !self.ui.model.show(Panel::Agent)
            && (self.ui.busy || !self.ui.selection.is_empty() || !self.ui.answer.is_empty())
        {
            self.revoke(id)
        }
        if was_focus != (self.ui.model.session.focus != 0) && !self.testing {
            self.shell.window.set_fullscreen(if was_focus {
                None
            } else {
                Some(Fullscreen::Borderless(None))
            });
        }
        if old != id {
            self.rev = self.rev.wrapping_add(1);
            self.ui.discard_context();
            self.ui.pages.entry(id).or_default();
            self.ui.address_editing = false;
            self.ui.address_focus = false;
            self.ui.home_query.clear();
            self.ui.home_focus = self.ui.home();
            if self.ui.model.show(Panel::Notes) && self.ui.note.is_empty() {
                self.capture_note(id, None);
            }
            let index = self
                .ui
                .model
                .current()
                .position(|t| t.id == id)
                .unwrap_or(0);
            let visible = ((self.area.h as f64 / self.shell.window.scale_factor() - 265.) / 36.)
                .max(1.) as usize;
            if index < self.ui.rail_start || index >= self.ui.rail_start + visible {
                self.ui.rail_start = index.saturating_sub(visible - 1);
            }
            if !self.ui.home()
                && !self.views.contains_key(&id)
                && !self.ui.active().failed
                && let Some(link) = self.link(id)
            {
                self.go(events, link)
            }
            if !self.testing {
                if let Some(page) = self.views.get(&id).filter(|p| p.pip.is_none()) {
                    desktop::focus(&page.window)
                } else {
                    desktop::focus(&self.shell.window)
                }
            }
        }
        self.sync();
        self.spin();
        self.shell.window.request_redraw();
    }

    pub fn perform(&mut self, events: &ActiveEventLoop, cmd: Command) {
        let id = self.ui.model.active();
        if matches!(cmd, Command::Open(_)) {
            self.act(events, Action::New);
        }
        match cmd {
            Command::Act(action) => self.act(events, action),
            Command::Go(text) | Command::Open(text) => {
                let Some(url) = model::destination(&text) else {
                    self.ui.toast("Endereço inválido ou não permitido.");
                    self.shell.window.request_redraw();
                    return;
                };
                self.go(
                    events,
                    Link {
                        title: String::new(),
                        url: url.to_string(),
                        space: self.ui.model.session.space,
                        scroll: 0,
                        seconds: None,
                    },
                )
            }
            Command::Reload => {
                self.revoke(id);
                if let Some(p) = self.views.get_mut(&id) {
                    if p.pip.is_none() {
                        p.reload();
                    }
                } else if let Some(link) = self.link(id) {
                    self.go(events, link)
                }
            }
            Command::History(delta) => {
                if let Some(p) = self.views.get(&id).filter(|p| p.pip.is_none()) {
                    if delta < 0 && p.view.can_go_back() {
                        p.view.go_back(1);
                    }
                    if delta > 0 && p.view.can_go_forward() {
                        p.view.go_forward(1);
                    }
                }
            }
            Command::Zoom(amount) => {
                if let Some(p) = self.views.get(&id) {
                    let zoom = if amount == 0. {
                        1.
                    } else {
                        (p.view.page_zoom() + amount).clamp(0.4, 3.)
                    };
                    p.view.set_page_zoom(zoom);
                }
            }
            Command::ReturnVideo(t) => self.return_pip(t),
            Command::UndoClose => {
                if let Some(i) = self
                    .closed
                    .iter()
                    .rposition(|l| l.space == self.ui.model.session.space)
                {
                    let link = self.closed.remove(i);
                    self.act(events, Action::New);
                    self.go(events, link)
                }
            }
            Command::Follow(link) => {
                let exists = self
                    .ui
                    .model
                    .current()
                    .find(|t| self.ui.pages[&t.id].url == link.url)
                    .map(|t| t.id);
                if let Some(t) = exists {
                    self.act(events, Action::Select(t));
                    if let Some(p) = self.views.get(&t) {
                        p.script(media::seek(link.scroll, link.seconds));
                    }
                } else {
                    self.act(events, Action::New);
                    self.go(events, link)
                }
            }
            Command::TabMenu(t, point) => {
                let mut items = vec![(Menu::Close, "Fechar aba")];
                if self.views.get(&t).is_some_and(|v| v.pip.is_some()) {
                    items.insert(0, (Menu::Return, "Voltar vídeo à aba"));
                } else if t != id && self.views.contains_key(&t) {
                    items.push((Menu::Sleep, "Suspender e recarregar ao voltar"))
                }
                if self
                    .closed
                    .iter()
                    .any(|l| l.space == self.ui.model.session.space)
                {
                    items.push((Menu::Reopen, "Reabrir última aba fechada"))
                }
                let scale = self.shell.window.scale_factor();
                match desktop::menu(
                    &self.shell.window,
                    PhysicalPosition::new(point.x as f64 * scale, point.y as f64 * scale),
                    &items,
                ) {
                    Some(Menu::Close) => self.act(events, Action::Close(t)),
                    Some(Menu::Return) => self.return_pip(t),
                    Some(Menu::Sleep) => self.act(events, Action::Sleep(t)),
                    Some(Menu::Reopen) => self.perform(events, Command::UndoClose),
                    _ => {}
                }
            }
            cmd => self.panel_action(events, cmd),
        }
        self.spin();
        self.shell.window.request_redraw();
    }
}
