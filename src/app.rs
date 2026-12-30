use crate::{
    Wake, Waker, agent,
    desktop::{self, Area, Result},
    input, media,
    model::{self, Action, Id, Panel, domain, op, page_security, suspension, timing},
    network::Shield,
    page::{Capture, Page},
    smoke::Smoke,
    store::{Link, Research, Storage},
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
mod leaving;
mod locate;
mod tiles;

struct PendingSession {
    plan: domain::Save,
    rows: Vec<domain::SessionRow>,
    label: String,
    pages: Vec<Link>,
    started: Instant,
}

// Commands can nest: an activation can wake a tab, load a page and place a
// child. Perform each native effect once at the boundary of the input event.
#[derive(Default)]
struct Pending {
    layout: bool,
    focus: Option<Id>,
    spin: bool,
    redraw: bool,
}

pub struct Browser {
    pending: Pending,
    // The native children and Servo must drop before the parent window.
    pub views: HashMap<Id, Page>,
    servo: Option<Servo>,
    pub ui: Interface,
    pub shell: Shell,
    shield: Rc<Shield>,
    waker: Waker,
    area: Area,
    modifiers: ModifiersState,
    pending_session: Option<PendingSession>,
    destination: Option<leaving::Destination>,
    departing: Vec<model::leaving::Snapshot>,
    pending_favorites: HashMap<(u32, String), (Id, u64)>,
    pub test: Option<Smoke>,
    testing: bool,
    pub failure: Option<String>,
    pub restart: Option<PathBuf>,
    main_hidden: bool,
    tile_history: [Option<tiles::Last>; 3],
    surfaces: Vec<model::Surface>,
    pending_frames: Vec<model::PendingFrame>,
    grants: Vec<(String, u32, bool)>,
    pending_permission: Option<(Id, u32, String, servo::PermissionRequest)>,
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
            pending: Pending::default(),
            views: HashMap::new(),
            servo: None,
            shell,
            ui,
            shield,
            waker: Waker(proxy, Arc::new(AtomicBool::new(false))),
            area,
            modifiers: Default::default(),
            pending_session: None,
            destination: None,
            departing: Vec::new(),
            pending_favorites: HashMap::new(),
            testing: test.is_some(),
            test,
            failure: None,
            restart: None,
            main_hidden: false,
            tile_history: Default::default(),
            surfaces: Vec::new(),
            pending_frames: Vec::new(),
            grants: Vec::new(),
            pending_permission: None,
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
            // Each URL owns a separate native surface. Make it visible to
            // Servo before selecting the next address in the launch list.
            self.flush();
        }
    }
    fn spin(&self) {
        if let Some(s) = &self.servo {
            s.spin_event_loop()
        }
    }
    pub(crate) fn render(&mut self, events: &ActiveEventLoop) {
        // Hidden-frame counts are cumulative. Collect them at presentation
        // of the report, on reveal and on removal, never on every Servo wake.
        if self.ui.model.show(Panel::Resources)
            && let Some(rec) = self.ui.model.timing.active.as_mut()
        {
            for page in self.views.values_mut().filter(|p| !p.visible) {
                page.probe.hidden(page.frames(), rec);
            }
        }
        if let Some(area) = self.shell.paint(&mut self.ui, None) {
            let moved = self.area != area;
            self.area = area;
            if let Some(c) = self.ui.command.take() {
                self.perform(events, c)
            }
            if moved {
                self.pending.layout = true;
            }
        }
    }
    pub fn close(&mut self) {
        self.ui.discard_context();
        self.finish_session(false);
        self.ui.journal_action(168, 0);
        for page in self.views.values_mut() {
            if page.pip.is_some() {
                let _ = page.return_pip(&self.shell.window);
            }
        }
        self.views.clear();
        self.spin();
        self.servo.take();
    }
    pub fn flush(&mut self) {
        if !self.ui.model.show(Panel::InPage)
            && (self.ui.model.find.state.owner != 0 || !self.ui.model.find.query.is_empty())
        {
            self.clear_find();
        }
        let pending = std::mem::take(&mut self.pending);
        if pending.layout {
            self.sync();
        }
        if let Some(id) = pending.focus {
            if let Some(page) = self.views.get(&id).filter(|p| p.visible && p.pip.is_none()) {
                if !self.testing {
                    desktop::focus(&page.window);
                }
                page.view.set_focused(true);
            } else if !self.testing && !self.main_hidden {
                desktop::focus(&self.shell.window);
            }
        }
        if pending.spin {
            self.spin();
        }
        if pending.redraw {
            self.shell.window.request_redraw();
        }
    }

    fn sync(&mut self) {
        self.surfaces.clear();
        for (id, page) in &self.views {
            let info = self.ui.pages.get(id);
            let cover = info.is_some_and(|info| page_security::cover(info.failed || info.cert, info.asking));
            page.set_cover(cover);
        }
        self.surfaces.extend(self.views.values().map(Page::surface));
        let corner = self
            .ui
            .model
            .place(self.main_hidden, self.area, &mut self.surfaces);
        let radius = (corner as f64 * self.shell.window.scale_factor()).round() as i32;
        self.surfaces.retain(|row| {
            if (row.hide != 0 || row.place != 0)
                && let Some(page) = self.views.get_mut(&row.id)
            {
                if let Some(rec) = self.ui.model.timing.active.as_mut() {
                    if row.show != 0 {
                        page.probe.hidden(page.frames(), rec);
                    }
                    if row.hide != 0 || (row.floating != 0 && row.place != 0) {
                        page.probe.reset(page.frames());
                        rec.signal(timing::CANCEL, row.id, 0);
                    }
                }
                page.place(row, radius);
            }
            row.live != 0
        });
    }

    pub(crate) fn link(&self, id: Id) -> Option<Link> {
        self.link_in_space(id, self.ui.model.tab(id)?.space)
    }

    fn link_in_space(&self, id: Id, space: u32) -> Option<Link> {
        let page = self.ui.pages.get(&id)?;
        if page.url.is_empty() || page.url == "about:blank" {
            return None;
        }
        Some(Link {
            title: page.label().to_owned(),
            url: page.url.clone(),
            space,
            scroll: page.position,
            seconds: page.seconds,
            video: page.video,
        })
    }

    fn open_link(&mut self, events: &ActiveEventLoop, link: Link) {
        let previous = self.ui.model.active();
        self.act(events, Action(op::NEW, 0));
        if self.ui.model.active() != previous {
            self.display(events, timing::OPEN, Some(link));
        } else {
            self.ui.toast("Não foi possível criar uma nova aba.");
            self.pending.redraw = true;
        }
    }

    fn display(&mut self, events: &ActiveEventLoop, kind: u32, link: Option<Link>) {
        let id = self.ui.model.active();
        let current = self.ui.active();
        let view = self.views.get(&id);
        let scale = self.shell.window.scale_factor();
        let (scroll, seconds) = link
            .as_ref()
            .map_or((current.position, current.seconds), |p| {
                (p.scroll, p.seconds)
            });
        let load = domain::activate(
            &self.ui.model,
            domain::Activation {
                kind,
                rail_start: self.ui.rail_start as u64,
                width: (self.area.w as f64 / scale) as u32,
                height: (self.area.h as f64 / scale) as f32,
                views: self.views.len() as u64,
                generation: view.map_or(0, Page::generation),
                completed: view.map_or(0, |p| p.ready_generation),
                floating: view.is_some_and(|p| p.pip.is_some()).into(),
                home: (current.url.is_empty() || current.url == "about:blank").into(),
                failed: current.failed.into(),
                testing: self.testing.into(),
                hidden: self.main_hidden.into(),
                timed: seconds.is_some().into(),
                scroll,
            },
        );
        self.ui.rail_start = load.rail_start as usize;
        if load.focus_page != 0 {
            self.pending.focus = Some(id);
        } else if load.focus_shell != 0 {
            self.pending.focus = Some(0);
        }
        let request = if load.reload != 0 || load.new_tab != 0 {
            let Some(link) = link.or_else(|| self.link(id)) else {
                return;
            };
            let Ok(url) = Url::parse(&link.url) else {
                return;
            };
            if !model::web_url(&url) {
                self.ui.toast("O Walden abre endereços HTTP e HTTPS.");
                return;
            }
            if load.new_tab != 0 {
                return self.open_link(events, link);
            }
            Some((link, url))
        } else {
            None
        };
        if let Some(rec) = self.ui.model.timing.active.as_mut() {
            rec.signal(load.measure, load.subject, load.generation);
        }
        let Some((link, url)) = request else {
            return;
        };
        self.forget_permission(Some(id));
        self.revoke(id, false);
        self.ui.editor = Default::default();
        self.ui.home_query.clear();
        let resume = (load.resume != 0).then(|| link.clone());
        self.ui.pages.insert(
            id,
            Info {
                loading: true,
                ..link.into()
            },
        );
        if let Some(page) = self.views.get_mut(&id) {
            page.load(url, resume);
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
                        ignore_certificate_errors: false,
                        ..Default::default()
                    })
                    .preferences(prefs)
                    .event_loop_waker(Box::new(self.waker.clone()))
                    .build()
            });
            let shared = (load.share_graphics != 0).then_some(&self.shell.gfx);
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
                    if let Some(rec) = self.ui.model.timing.active.as_mut() {
                        rec.signal(timing::FAILED, id, 0);
                    }
                    if let Some(info) = self.ui.pages.get_mut(&id) {
                        info.failed = true;
                        info.loading = false;
                    }
                    self.ui.toast(e);
                }
            }
        }
        self.pending.layout = true;
        self.pending.focus = Some(id);
        self.pending.spin = true;
        self.pending.redraw = true;
    }

    fn changed(&mut self, id: Id, instance: u64) {
        let (Some(page), Some(previous)) = (self.views.get(&id), self.ui.pages.get(&id)) else {
            return;
        };
        let Some((plan, location)) = page.updates(instance, &previous.url, previous.icon.is_some())
        else {
            return;
        };
        let signal = plan.signal;
        if let Some(rec) = self.ui.model.timing.active.as_mut() {
            rec.document(signal);
        }
        self.ui.model.journal_dirty |= plan.journal != 0;
        if signal.revoke != 0 {
            self.revoke(id, signal.failed != 0);
        }
        if signal.failed != 0 {
            if let Some(info) = self.ui.pages.get_mut(&id) {
                info.failed = true;
                info.loading = false;
            }
            self.pending.redraw = true;
            return;
        }
        if plan.close_video != 0 {
            self.return_pip(id);
        }
        let Some(page) = self.views.get_mut(&id) else {
            return;
        };
        let Some(info) = self.ui.pages.get_mut(&id) else {
            return;
        };
        if info.cert && info.cert_from_gen == 0 {
            info.cert_from_gen = page.generation();
        }
        if info.cert && !info.cert_wait && signal.revoke != 0 {
            info.cert_nav = page.generation();
            info.cert_load = false;
            info.cert_restored = false;
        }
        if signal.blank != 0 {
            *info = Info {
                url: "about:blank".into(),
                ..Default::default()
            };
        } else if plan.url != 0
            && let Some(url) = location
        {
            if plan.reset_position != 0 {
                info.title.clear();
                (info.position, info.seconds, info.video) = (0, None, None);
            }
            info.url = url.into();
        }
        if plan.title != 0
            && let Some(title) = page.view.page_title()
        {
            info.title = title.chars().take(220).collect()
        }
        if plan.load != 0 {
            page.ready = signal.ready != 0;
            page.ready_generation = plan.ready_generation;
            info.loading = !page.ready;
            if info.loading && info.background.is_some() {
                info.background = Some(Instant::now());
            }
        }
        let complete = matches!(page.view.load_status(), LoadStatus::Complete);
        if info.cert_wait || info.cert && signal.revoke != 0 {
            let current = page.generation();
            info.cert_load |= page_security::cert_loaded(complete, page.load_generation(), current, info.cert_from_gen);
            info.cert_restored |= page_security::cert_restored(info.cert_load, page.trip_done(), current, info.cert_from_gen);
            info.cert_nav = page_security::cert_adopt(info.cert_nav, current, info.cert_load || info.cert_restored);
        }
        let arrived = page_security::cert_finished(
            info.cert_nav,
            page.generation(),
            complete,
            info.cert_load,
            info.cert_restored,
        );
        info.cert_wait = page_security::cert_wait(info.cert_wait, info.cert, signal.revoke != 0, arrived);
        let https = page.view.url().is_some_and(|url| url.scheme() == "https");
        let finished = !info.cert_wait;
        let cert = page.cert_seen(page_security::cert_latch(info.cert, finished));
        if !cert && info.cert {
            info.cert = false;
            info.failed = false;
            info.cert_wait = false;
            info.cert_load = false;
            info.cert_restored = false;
            info.cert_nav = 0;
            page.clear_trip();
            page.ready = page_security::cert_restore_ready(page.ready, true, complete);
            if page.ready { page.ready_generation = page.generation(); }
        }
        let tls = page_security::tls(https || cert, !cert, false);
        if tls.action != 0 {
            if tls.keep_origin != 0 && let Some(url) = page.view.url().filter(model::web_url) {
                info.url = url.into();
            }
            info.failed = true;
            info.cert = true;
            if info.cert_from_gen == 0 {
                info.cert_from_gen = page.generation();
            }
            info.loading = false;
            page.ready = page_security::cert_page_ready(page.ready, true);
            info.asking = false;
            info.permission_origin.clear();
            info.permission_feature = 0;
            page.deny_permission();
            self.pending.layout = true;
            self.pending.redraw = true;
            drop((page, info));
            self.forget_permission(Some(id));
            self.return_pip(id);
            return;
        }
        if plan.history != 0 {
            info.back = page.view.can_go_back();
            info.forward = page.view.can_go_forward();
        }
        if plan.forget_resume != 0 {
            page.resume = None;
        }
        if plan.seek != 0
            && let Some(link) = page.resume.take()
        {
            (info.position, info.seconds, info.video) = (link.scroll, link.seconds, link.video);
            page.script(media::seek(link.scroll, link.seconds, link.video))
        }
        if plan.read_blocks != 0 {
            info.blocked = page.blocked();
        }
        if plan.forget_icon != 0 {
            info.icon = None;
        }
        if plan.read_icon != 0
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
        self.pending.redraw = true;
    }

    fn release_players(&mut self) {
        self.ui.model.players.retain(|item| {
            if item.expired == 0 {
                return true;
            }
            if let Some(page) = self.views.get(&item.id) {
                page.script(media::restore(item.ticket));
            }
            false
        });
        self.pending.spin = true;
    }

    fn forget_permission(&mut self, id: Option<Id>) {
        if let Some((owner, _, _, request)) = self.pending_permission.take_if(|(owner, _, _, _)| {
            id.is_none_or(|want| *owner == want)
        }) {
            request.deny();
            if let Some(info) = self.ui.pages.get_mut(&owner) {
                info.asking = false;
                info.permission_origin.clear();
                info.permission_feature = 0;
            }
        }
        match id {
            Some(id) => {
                if let Some(page) = self.views.get(&id) {
                    page.deny_permission();
                }
            }
            None => self.views.values().for_each(Page::deny_permission),
        }
    }

    fn permission(&mut self, id: Id, instance: u64) {
        let Some(page) = self.views.get(&id) else { return };
        let Some((feature, origin, request)) = page.take_permission() else { return };
        let blocked = self.ui.pages.get(&id).is_some_and(|info| info.failed || info.cert);
        if page_security::gate(page.instance() == instance, self.ui.model.active() == id, blocked) {
            request.deny();
            return;
        }
        match page_security::permission(&origin, feature, &self.grants).action {
            page_security::ALLOW => request.allow(),
            page_security::ASK => {
                if self.pending_permission.is_some() {
                    request.deny();
                    return;
                }
                self.return_pip(id);
                if let Some(info) = self.ui.pages.get_mut(&id) {
                    info.asking = true;
                    info.permission_origin = origin.clone();
                    info.permission_feature = feature;
                }
                self.pending_permission = Some((id, feature, origin, request));
                self.pending.layout = true;
                self.pending.redraw = true;
            }
            _ => request.deny(),
        }
    }

    fn answer_permission(&mut self, allow: bool) {
        let Some((id, feature, origin, request)) = self.pending_permission.take() else { return };
        let decision = page_security::answer(&origin, feature, allow);
        let granted = decision.action == page_security::ALLOW;
        if granted { request.allow() } else { request.deny() }
        if page_security::remember(decision.action) {
            self.grants.retain(|(stored, kind, _)| stored != &origin || *kind != feature);
            self.grants.push((origin, feature, granted));
        }
        if let Some(info) = self.ui.pages.get_mut(&id) {
            info.asking = false;
            info.permission_origin.clear();
            info.permission_feature = 0;
        }
        self.pending.layout = true;
        self.pending.redraw = true;
    }

    fn revoke(&mut self, id: Id, crashed: bool) {
        self.forget_permission(Some(id));
        let effects = self.ui.model.dispatch(
            Action(op::REVOKE, id),
            domain::ActionFacts {
                model_only: 1,
                crash: crashed.into(),
                ..Default::default()
            },
        );
        self.release_document(&effects);
    }

    fn release_document(&mut self, effects: &model::Effects) {
        if effects.revoke != 0 || effects.switched != 0 {
            self.ui.discard_context();
        }
        let id = effects.retired;
        if id == 0 {
            return;
        }
        if effects.clear_find != 0 {
            self.clear_find();
        }
        self.pending_favorites.retain(|_, (owner, _)| *owner != id);
        if effects.retire_players != 0 {
            self.release_players();
        }
        if effects.drop_view != 0
            && let Some(mut p) = self.views.remove(&id)
        {
            if let Some(rec) = self.ui.model.timing.active.as_mut() {
                if !p.visible {
                    p.probe.hidden(p.frames(), rec);
                }
                rec.signal(timing::CANCEL, id, 0);
            }
            if p.pip.is_some() {
                let _ = p.return_pip(&self.shell.window);
            }
        }
    }

    fn reply(&self, id: Id, generation: u64) -> domain::Reply {
        let page = self.views.get(&id);
        domain::Reply {
            id,
            live: page.is_some().into(),
            visible: page.is_some_and(|p| p.visible).into(),
            player: page.is_some_and(|p| p.pip.is_some()).into(),
            generation,
            current_generation: page.map_or(0, Page::generation),
        }
    }

    pub fn act(&mut self, events: &ActiveEventLoop, action: Action) {
        self.act_from(events, action, None);
    }

    fn act_from(&mut self, events: &ActiveEventLoop, action: Action, hit: Option<u64>) {
        let previous = if let Action(op::CLOSE, id) = action {
            self.link(id)
        } else {
            None
        };
        let effects = self.ui.act(action, self.testing, previous.is_some());
        if effects.accepted == 0 {
            if effects.warn_panel != 0 {
                self.ui
                    .toast("Pressione Esc para sair da apresentação e usar este painel.");
                self.pending.redraw = true;
            }
            return;
        }

        let id = self.ui.model.active();
        self.ui.pending_delete = None;
        self.ui.updates.confirm = false;
        if effects.reveal != 0 {
            self.ui.rail_start = (effects.reveal - 1) as usize;
        }
        if effects.erased != 0 {
            self.ui.closed.remove(&effects.erased);
        }
        if effects.remember != 0
            && let Some(link) = previous
        {
            self.ui.closed.insert(effects.remember, link);
        }
        if effects.restored != 0
            && let Some(link) = self.ui.closed.remove(&effects.restored)
        {
            self.ui.pages.insert(id, link.into());
        }
        self.release_document(&effects);
        if effects.drop_page != 0 {
            self.ui.pages.remove(&effects.drop_page);
        }
        if effects.present != 0 {
            self.ui.message = None;
            for (key, page) in &self.views {
                if let Some(win) = &page.pip {
                    if effects.mask_titles != 0 {
                        win.set_title("Walden  ·  Vídeo")
                    } else {
                        win.set_title(&format!("Walden  ·  {}", self.ui.pages[key].label()))
                    }
                }
            }
        }
        if effects.focus_shell != 0 {
            self.pending.focus = Some(0);
        }
        if effects.save_expansion != 0 {
            self.ui.storage.profile.expanded = self.ui.model.session.expanded != 0;
            self.ui.save();
        }
        if effects.fullscreen_changed != 0 {
            self.shell.window.set_fullscreen(
                (self.ui.model.session.focus != 0).then_some(Fullscreen::Borderless(None)),
            );
        }
        if effects.switched != 0 {
            self.forget_permission(None);
            self.ui.pages.entry(id).or_default();
        }
        if effects.capture_note != 0 && !self.ui.keep_note() {
            self.capture_note(id, hit);
        }
        if effects.switched != 0 {
            self.display(events, timing::SWITCH, None);
        }
        self.pending.layout = true;
        self.pending.spin = true;
        self.pending.redraw = true;
    }

    pub fn perform(&mut self, events: &ActiveEventLoop, cmd: Command) {
        let id = self.ui.model.active();
        let new_tab = matches!(&cmd, Command::Open(_));
        match cmd {
            Command::Control(code @ 130..=132, _) => {
                if self.ui.model.show(Panel::Resources) && self.ui.model.timing.configure(code) {
                    for page in self.views.values_mut() {
                        if self.ui.model.timing.active.is_some() {
                            page.probe.reset(page.frames());
                        } else {
                            page.probe = Default::default();
                        }
                    }
                }
            }
            Command::Control(code @ 160..=166, answer) => {
                self.ui.journal_action(code, answer);
                self.pending.redraw = true;
            }
            Command::Control(code @ 170..=171, _) => {
                self.answer_permission(code == 170);
            }
            Command::Control(code @ 140..=143, space) => return self.arrange_players(code, space),
            Command::Inspect(kind, id, ticket) => self.gesture(events, kind, id, ticket),
            Command::Act(Action(op::SLEEP, id)) => self.gesture(events, 1, id, 0),
            Command::Act(Action(op::CLOSE, tab)) => self.before_leaving(events, 92, tab, None),
            Command::Act(action) => self.act(events, action),
            Command::Go(text) | Command::Open(text) => {
                let url = match model::destination(&text) {
                    Ok(url) => url,
                    Err(reason) => {
                        self.ui.toast(reason);
                        self.pending.redraw = true;
                        return;
                    }
                };
                let link = Link {
                    title: String::new(),
                    url: url.into(),
                    space: self.ui.model.session.space,
                    scroll: 0,
                    seconds: None,
                    video: None,
                };
                if new_tab {
                    self.open_link(events, link)
                } else {
                    self.before_leaving(events, 96, id, Some(leaving::Destination::Address(link)))
                }
            }
            Command::Control(kind @ 111..=117, _) => self.find_action(kind),
            Command::Control(verb @ 93..=95, _) => self.before_leaving(events, verb, id, None),
            Command::Control(op::ZOOM, direction) => {
                if let Some(p) = self.views.get(&id) {
                    p.view
                        .set_page_zoom(domain::zoom(p.view.page_zoom(), direction));
                }
            }
            Command::Control(op::VIDEO, t) => self.return_pip(t),
            Command::TabMenu(t, point) => {
                let items = domain::menu(
                    &self.ui.model,
                    domain::MenuFacts {
                        tab_menu: t,
                        live: self.views.contains_key(&t).into(),
                        ..Default::default()
                    },
                );
                let scale = self.shell.window.scale_factor();
                let at = PhysicalPosition::new(point.x as f64 * scale, point.y as f64 * scale);
                if let Some(code) = desktop::menu(&self.shell.window, at, &items)
                    && let Some(cmd) = self.ui.route(model::visual::Route { code, arg: t }, point)
                {
                    self.perform(events, cmd);
                }
            }
            cmd => self.panel_action(events, cmd),
        }
        self.pending.spin = true;
        self.pending.redraw = true;
    }
}
