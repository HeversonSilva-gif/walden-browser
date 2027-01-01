mod locate;
use crate::{
    Wake,
    desktop::{self, Area, Graphics, Result},
    media,
    model::{self, Id, PendingFrame, Surface, document, privado, timing, web_url},
    network::Shield,
    permissions::{self, Permissions},
    store::Link,
};
use servo::{
    EmbedderControl, JSValue, LoadStatus, NavigationRequest, PermissionFeature, PermissionRequest,
    RenderingContext, Servo, WebResourceLoad, WebResourceResponse, WebView, WebViewBuilder,
    WebViewDelegate,
};
use std::{cell::Cell, rc::Rc, time::Instant};
use url::Url;
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::{Window, WindowLevel},
};

#[derive(Clone, Debug)]
pub enum Capture {
    Note(std::time::Instant, Option<u64>),
    Favorite(u64),
    Session(u64, usize),
    Inspect(u64, u32, u64),
    Sample(Option<u64>),
}

// Features expostas a decisão persistida, na ordem do contrato do núcleo
// (core/permissoes.blood): 1 câmera, 2 microfone, 3 notificações,
// 4 geolocalização. Qualquer outra feature do motor não tem decisão.
fn feature_of(feature: PermissionFeature) -> Option<u32> {
    match feature {
        PermissionFeature::Camera => Some(1),
        PermissionFeature::Microphone => Some(2),
        PermissionFeature::Notifications => Some(3),
        PermissionFeature::Geolocation => Some(4),
        _ => None,
    }
}

struct Delegate {
    id: Id,
    instance: u64,
    // Marca do host, decidida pelo modelo antes do primeiro carregamento.
    // O motor 0.9.0 não expõe uma opção privada no WebViewBuilder (a lista
    // completa de métodos foi verificada na fonte publicada) — a marca
    // governa as decisões do delegate e do host; o jar HTTP privado do
    // create_http_states depende do patch reproduzível do motor, declarado
    // como pendência no corpo do PR e em VALIDACAO.md.
    private: bool,
    notices: Cell<Option<document::News>>,
    events: EventLoopProxy<Wake>,
    shield: Rc<Shield>,
    permissions: Rc<Permissions>,
    // Dispensas de segunda tentativa de download, compartilhadas com o
    // display (src/app.rs): valem até o Walden fechar.
    waivers: Rc<model::download::Waivers>,
    blocked: Cell<u32>,
    frames: Cell<u64>,
    frame_generation: Cell<u64>,
    generation: Cell<u64>,
}

impl Delegate {
    fn notice(&self, mark: impl FnOnce(&mut document::News)) {
        let batch = self.notices.get();
        let mut news = batch.unwrap_or_default();
        mark(&mut news);
        self.notices.set(Some(news));
        if batch.is_none() {
            let _ = self
                .events
                .send_event(Wake::Document(self.id, self.instance));
        }
    }

    fn requested(&self) {
        // Invalidate JS callbacks synchronously, before Servo sends Started.
        self.generation.set(document::token());
        if self.notices.get().is_some_and(|n| n.crashed == 0) {
            self.notices.set(None);
        }
    }
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.frames.set(self.frames.get().saturating_add(1));
        self.frame_generation.set(self.generation.get());
    }
    fn notify_page_title_changed(&self, _: WebView, _: Option<String>) {
        self.notice(|n| n.title = 1)
    }
    fn notify_favicon_changed(&self, _: WebView) {
        self.notice(|n| n.favicon = 1)
    }
    fn notify_history_changed(&self, _: WebView, _: Vec<Url>, _: usize) {
        self.notice(|n| n.history = 1)
    }
    fn notify_url_changed(&self, _: WebView, _: Url) {
        self.generation.set(document::token());
        self.notice(|n| n.location = 1);
    }
    fn notify_load_status_changed(&self, _: WebView, status: LoadStatus) {
        let started = matches!(status, LoadStatus::Started);
        if started {
            self.generation.set(document::token());
        }
        self.notice(|n| {
            n.status = 1;
            n.started |= u32::from(started);
        });
    }
    fn notify_crashed(&self, _: WebView, _: String, _: Option<String>) {
        self.generation.set(document::token());
        self.notice(|n| n.crashed = 1);
    }
    fn request_permission(&self, view: WebView, request: PermissionRequest) {
        // A decisão é da regra, chaveada pela origem exata da página
        // (esquema://host:porta); o plano puro (src/permissions.rs) cobre
        // a negação incondicional das features não expostas e o registro
        // da primeira negação. Página sem origem web nunca é permitida.
        let feature = feature_of(request.feature());
        let origin = view
            .url()
            .filter(web_url)
            .map(|url| url.origin().ascii_serialization());
        let saved = match (&feature, &origin) {
            (Some(feature), Some(origin)) => self.permissions.state(origin, *feature),
            _ => 0,
        };
        match permissions::plan(feature, origin, saved) {
            permissions::Plan::Allow => request.allow(),
            permissions::Plan::DenyAndRecord { origin, feature } => {
                request.deny();
                // A primeira negação fica registrada para o painel
                // Permissões: o host persiste a decisão e espelha de
                // volta neste handle.
                let _ = self.events.send_event(Wake::Permission(
                    self.id,
                    self.instance,
                    feature,
                    origin,
                ));
            }
            permissions::Plan::Deny | permissions::Plan::DenyUnexposed => request.deny(),
        }
    }
    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        if web_url(&request.url) || request.url.as_str() == "about:blank" {
            request.allow()
        } else {
            request.deny()
        }
    }
    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        // O seletor de arquivos é o único controle do motor que expõe o
        // sistema de arquivos ao conteúdo. Em aba privada a decisão é da
        // regra (tipo DOWNLOAD) e a recusa é do delegate: o pedido recebe
        // dismiss e fica registrado — nunca sem resposta. Nas demais abas o
        // controle segue sem resposta, como em toda a pilha anterior.
        if let EmbedderControl::FilePicker(picker) = control
            && self.private
            && privado::decide(privado::KIND_DOWNLOAD, true).allow == 0
        {
            picker.dismiss();
            eprintln!("walden: seletor de arquivos recusado em aba privada");
        }
    }
    fn load_web_resource(&self, view: WebView, load: WebResourceLoad) {
        // The main request is the boundary for this document, including
        // reloads where Servo may omit the Started notification altogether.
        if load.request().is_for_main_frame {
            self.blocked.set(0);
        }
        // O consentimento da navegação suspeita de download é decisão da
        // regra (walden_download_v1): o host passa só os fatos numéricos
        // do pedido. A decisão roda aqui, e não em request_navigation,
        // porque no motor 0.9.0 o NavigationRequest expõe apenas a url (e
        // dispara também para quadros internos) — o fato de quadro
        // principal só existe no WebResourceRequest. Sub-quadro passa
        // intacto; esquema não web segue o comportamento existente.
        let request = load.request();
        let url = request.url.as_url();
        let web = u32::from(web_url(url));
        let sinal = u32::from(model::download::signal(url));
        let decision = model::download::decide(web, u32::from(request.is_for_main_frame), sinal);
        if request.is_for_main_frame
            && web == 1
            && decision.allow == 0
            && decision.reason == model::download::MOTIVO_DOWNLOAD
        {
            // A segunda tentativa do mesmo endereço é a saída do deny por
            // padrão: a dispensa foi registrada na primeira recusa, e o
            // aviso na tela acompanha o carregamento que passa. A dispensa
            // NÃO é consumida — vale até o Walden fechar, para que o
            // recarregar do endereço liberado volte a passar. O Walden
            // segue sem ler ou salvar byte nenhum.
            if self.waivers.pending(url.as_str()) {
                let _ = self.events.send_event(Wake::Refused(
                    self.id,
                    self.instance,
                    "Extensão de download: abrindo por ser a segunda tentativa — o Walden não salva arquivos."
                        .into(),
                ));
            } else {
                self.waivers.record(url.as_str());
                // A recusa é do delegate: o motor recebe 204 (sem conteúdo) e
                // fica na página atual — e a mudança pendente da navegação é
                // encerrada, de modo que a próxima navegação não seja descartada
                // enquanto houver uma pendente. O cancel() não encerrava a
                // navegação dentro do motor: a aba deixava de navegar depois da
                // primeira recusa. Nenhum byte é lido ou salvo.
                let mut response = WebResourceResponse::new(url.clone());
                response.status_code = http::StatusCode::NO_CONTENT;
                load.intercept(response).finish();
                let _ = self.events.send_event(Wake::Refused(
                    self.id,
                    self.instance,
                    "Downloads indisponíveis nesta versão.".into(),
                ));
                return;
            }
        }
        let before = self.blocked.get();
        self.shield.respond(view.url(), load, &self.blocked);
        if self.blocked.get() != before {
            // A later script or image need not produce another lifecycle
            // notification. Coalesce with any pending UI update.
            self.notice(|n| n.blocked = 1);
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
    menu: Cell<Option<(u64, std::time::Instant)>>,
    pub pip_ticket: Option<u64>,
    pub pip_hidden: bool,
    pub area: Area,
    pub cursor: PhysicalPosition<f64>,
    pub visible: bool,
    pub resume: Option<Link>,
    pub ready: bool,
    pub ready_generation: u64,
    pub hidden_test: bool,
    redraw: Cell<bool>,
    last_draw: Cell<Option<(Instant, u64)>>,
    pub draws: Cell<u64>,
    pub probe: timing::Probe,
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
        permissions: Rc<Permissions>,
        waivers: Rc<model::download::Waivers>,
        private: bool,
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
            instance: document::token(),
            private,
            notices: Cell::new(None),
            events: proxy,
            shield,
            permissions,
            waivers,
            blocked: Cell::new(0),
            frames: Cell::new(0),
            frame_generation: Cell::new(0),
            generation: Cell::new(document::token()),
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
            menu: Cell::new(None),
            pip_ticket: None,
            pip_hidden: false,
            area: Area::default(),
            shared: shared.is_some(),
            cursor: PhysicalPosition::default(),
            visible: false,
            resume: None,
            ready: false,
            ready_generation: 0,
            hidden_test,
            redraw: Cell::new(false),
            last_draw: Cell::new(None),
            draws: Cell::new(0),
            probe: Default::default(),
        })
    }
    pub fn frames(&self) -> u64 {
        self.delegate.frames.get()
    }

    pub fn instance(&self) -> u64 {
        self.delegate.instance
    }
    pub fn can_sample(&self, link: &Link) -> bool {
        self.ready && matches!(self.view.load_status(), LoadStatus::Complete) && self.at_link(link)
    }
    pub fn at_link(&self, link: &Link) -> bool {
        self.view
            .url()
            .is_some_and(|url| web_url(&url) && url.as_str() == link.url)
    }
    pub fn updates(
        &self,
        posted: u64,
        previous: &str,
        have_icon: bool,
        known: bool,
    ) -> Option<(document::Update, Option<Url>)> {
        let news = self.delegate.notices.get()?;
        // Observe one location for the decision and its application. Only
        // the host parses the URL. The DLL sees equality and lifecycle facts.
        let location = self.view.url();
        let unpublished = location.is_none();
        let url = location.filter(web_url);
        let view = document::Snapshot {
            posted,
            current: self.delegate.instance,
            generation: self.generation(),
            tab: self.delegate.id,
            complete: matches!(self.view.load_status(), LoadStatus::Complete).into(),
            ready: self.ready.into(),
            resume: self.resume.is_some().into(),
            different_page: self
                .resume
                .as_ref()
                .is_some_and(|link| url.as_ref().is_none_or(|u| u.as_str() != link.url))
                .into(),
            changed: url.as_ref().is_some_and(|u| u.as_str() != previous).into(),
            unpublished: unpublished.into(),
            opaque: (!unpublished && url.is_none()).into(),
            floating: self.pip.is_some().into(),
            have_icon: have_icon.into(),
        };
        let plan = document::update(view, news, known);
        if plan.consume == 0 {
            return None;
        }
        self.delegate.notices.set(None);
        Some((plan, url))
    }
    pub fn generation(&self) -> u64 {
        self.delegate.generation.get()
    }
    pub fn blocked(&self) -> u32 {
        self.delegate.blocked.get()
    }
    pub fn load(&mut self, url: Url, resume: Option<Link>) {
        self.ready = false;
        self.resume = resume;
        self.delegate.requested();
        self.view.load(url);
    }
    pub fn history(&mut self, back: bool) {
        // Invalidate pending borrows before the first asynchronous notice.
        // Fragment history need not trigger another load notification.
        self.delegate.requested();
        if back {
            self.view.go_back(1);
        } else {
            self.view.go_forward(1);
        }
    }
    pub fn reload(&mut self) {
        self.ready = false;
        self.delegate.requested();
        self.view.reload();
    }
    pub fn surface(&self) -> Surface {
        let size = match &self.pip {
            Some(window) if !self.pip_hidden => window.inner_size(),
            _ => Default::default(),
        };
        Surface {
            id: self.delegate.id,
            visible: self.visible.into(),
            floating: self.pip.is_some().into(),
            hidden: self.pip_hidden.into(),
            width: size.width,
            height: size.height,
            area: self.area,
            ..Default::default()
        }
    }
    pub fn place(&mut self, row: &Surface, radius: i32) {
        self.visible = row.live != 0;
        if row.hide != 0 {
            self.menu.set(None);
            self.window.set_visible(false);
            self.view.set_focused(false);
            self.view.hide();
        }
        if row.place != 0 {
            row.area
                .place(&self.window, if row.floating != 0 { 0 } else { radius });
            self.view
                .set_hidpi_scale_factor(euclid::Scale::new(self.window.scale_factor() as f32));
            self.area = row.area;
        }
        if row.resize != 0 {
            let _ = self.gfx.make_current();
            self.view.resize(row.area.size());
            self.repaint();
        }
        if row.expose != 0 {
            self.last_draw.set(None);
        }
        if row.show != 0 {
            self.view.show();
            self.window.set_visible(!self.hidden_test);
            self.window.request_redraw();
        }
    }
    pub fn repaint(&self) {
        self.redraw.set(true);
    }

    pub fn pending_frame(&self, now: Instant) -> Option<PendingFrame> {
        let received = self.frames();
        let (last, submitted) = self.last_draw.get().unwrap_or((now, 0));
        let redraw = self.redraw.get();
        if received == 0 || (received == submitted && !redraw) {
            return None;
        }
        let focused = self
            .pip
            .as_ref()
            .is_some_and(|w| w.has_focus() || self.window.has_focus());
        Some(PendingFrame {
            id: self.delegate.id,
            probe: self.probe,
            redraw: redraw.into(),
            received,
            submitted,
            elapsed_ns: now.saturating_duration_since(last).as_nanos() as u64,
            floating: self.pip.is_some().into(),
            focused: focused.into(),
            ..Default::default()
        })
    }
    pub fn observed_paint(
        &mut self,
        frame: &PendingFrame,
        now: Instant,
        recorder: Option<&mut timing::Recorder>,
    ) {
        if frame.paint == 0 {
            if self.visible && self.pip.is_some() && self.probe.seen == frame.probe.seen {
                self.probe.deferred_ms = frame.probe.deferred_ms;
            }
            return;
        }
        let before = recorder.map(|rec| (rec, self.frames(), self.delegate.frame_generation.get()));
        let submitted = self.paint(None);
        let Some((rec, frames, generation)) = before else {
            return;
        };
        if !self.visible || self.pip.is_some() != (frame.floating != 0) {
            rec.signal(timing::CANCEL, frame.id, 0);
        } else if !submitted {
            rec.signal(timing::FAILED, frame.id, 0);
        } else if frame.floating != 0 {
            self.probe.submitted(rec, frame, frames, now);
        } else if generation == self.generation() {
            rec.signal(timing::FRAME, frame.id, generation);
        }
    }

    pub fn paint(&self, image: Option<&std::path::Path>) -> bool {
        let frames = self.frames();
        if !self.visible || frames == 0 || self.gfx.make_current().is_err() {
            return false;
        }
        // Snapshot before painting so a notification during paint stays pending.
        self.redraw.set(false);
        self.last_draw.set(Some((Instant::now(), frames)));
        self.draws.set(self.draws.get() + 1);
        self.view.paint();
        if let Some(path) = image {
            let _ = desktop::snapshot(self.gfx.as_ref(), path);
        }
        if self.shared {
            desktop::copy_frame(&self.window, self.gfx.as_ref());
        }
        self.gfx.present();
        true
    }
    // A captura imediata do quadro visível — o mesmo caminho do snapshot
    // (pinta e lê o quadro antes de apresentar), para a exportação como
    // imagem: o quadro vem do momento do pedido, e nada aqui espera a
    // prontidão do documento (um quadro cancelado pelo escudo nunca
    // terminaria a espera).
    pub fn capture_frame(&self) -> Option<image::RgbaImage> {
        let frames = self.frames();
        if !self.visible || frames == 0 || self.gfx.make_current().is_err() {
            return None;
        }
        self.view.paint();
        desktop::frame(self.gfx.as_ref())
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
    pub fn take_context(&self, ticket: u64) -> Option<u64> {
        let (expected, start) = self.menu.get()?;
        if ticket != expected {
            return None;
        }
        self.menu.set(None);
        Some(start.elapsed().as_nanos() as u64)
    }

    pub fn context(&self, at: PhysicalPosition<f64>) {
        let ticket = document::token();
        self.menu.set(Some((ticket, std::time::Instant::now())));
        let scale = self.view.device_pixels_per_css_pixel().get() as f64;
        self.query(
            media::video_at(at.x / scale, at.y / scale, ticket),
            move |id, generation, result| {
                let index = match result {
                    JSValue::Number(v)
                        if (0.0..=u32::MAX as f64).contains(&v) && v.fract() == 0. =>
                    {
                        Some(v as u32)
                    }
                    _ => None,
                };
                Wake::Context(id, generation, ticket, at, index)
            },
        );
    }
    pub fn capture(&self, mut link: Link, kind: Capture) {
        let mut kind = kind;
        let script = match &kind {
            Capture::Inspect(..) => media::inspect(),
            Capture::Note(_, hit) | Capture::Sample(hit) => media::position(*hit),
            _ => media::position(None),
        };
        self.query(script, move |id, generation, v| {
            if let JSValue::Array(fields) = v
                && let [
                    JSValue::Number(y),
                    JSValue::Number(t),
                    JSValue::Number(index),
                    extra @ ..,
                ] = fields.as_slice()
                && y.is_finite()
                && t.is_finite()
                && index.is_finite()
            {
                link.scroll = *y as u32;
                link.seconds = (*t >= 0.).then_some(*t);
                link.video =
                    (*t >= 0. && (0.0..=u32::MAX as f64).contains(index) && index.fract() == 0.)
                        .then_some(*index as u32);
                if let (Capture::Inspect(_, risk, _), [JSValue::Number(flags)]) = (&mut kind, extra)
                    && (0.0..=7.0).contains(flags)
                    && flags.fract() == 0.0
                {
                    *risk = *flags as u32;
                }
            }
            Wake::Captured(id, generation, kind, link)
        });
    }
    pub fn selection(&self, rev: u64) {
        // A hora é a do pedido, não da resposta: o carimbo viaja junto do
        // ticket e a janela de validação mede a demora real no gate — uma
        // resposta atrasada da página é recusada, não revalidada com
        // carimbo novo.
        let now_ns = model::clock_ns();
        self.query(
            "String(window.getSelection() || '').trim().slice(0, 6000)",
            move |id, generation, v| {
                let s = if let JSValue::String(s) = v {
                    s.chars().take(6000).collect()
                } else {
                    String::new()
                };
                Wake::Selection(id, generation, rev, now_ns, s)
            },
        )
    }
    pub fn begin_pip(&self, hit: u64, ticket: u64, pedido_ns: u64) {
        // Uma aba privada não pede vídeo flutuante ao motor: o delegate
        // recusa antes de qualquer script — a decisão é da regra (tipo PIP,
        // consultada pelo host), aplicada também aqui na página.
        if self.delegate.private {
            return;
        }
        // A hora é a do pedido (a escolha do menu), não da resposta: o
        // carimbo viaja junto do ticket e a janela de validação mede a
        // demora real no gate.
        self.query(media::float(hit, ticket), move |id, generation, v| {
            Wake::Float(
                id,
                generation,
                ticket,
                pedido_ns,
                matches!(v, JSValue::Boolean(true)),
            )
        });
    }

    pub fn player_bounds(&self) -> Option<Area> {
        let window = self.pip.as_ref().filter(|_| !self.pip_hidden)?;
        let at = window.outer_position().ok()?;
        let size = window.outer_size();
        Some(Area {
            x: at.x,
            y: at.y,
            w: size.width,
            h: size.height,
        })
    }
    pub fn open_pip(
        &mut self,
        events: &ActiveEventLoop,
        parent: &Window,
        number: u32,
        mask_title: bool,
        occupied: &[Area],
    ) -> Result<()> {
        if self.pip.is_some() || self.delegate.private {
            return Ok(());
        }
        let title = if mask_title {
            "Vídeo".to_owned()
        } else {
            self.view
                .page_title()
                .unwrap_or_default()
                .chars()
                .take(72)
                .collect()
        };
        let attrs = Window::default_attributes()
            .with_title(format!("Walden  ·  {title}"))
            .with_window_icon(crate::window::icon())
            .with_visible(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(416., 234.))
            .with_min_inner_size(LogicalSize::new(195., 110.));
        let floating = events.create_window(attrs).map_err(|e| e.to_string())?;
        if let Some(work) = desktop::work_area(parent) {
            let size = floating.outer_size();
            let (x, y) = model::pip_position(work, (size.width, size.height), number, occupied);
            floating.set_outer_position(PhysicalPosition::new(x, y));
        }
        desktop::attach(&self.window, &floating)?;
        self.area = Area::default();
        floating.set_visible(!self.hidden_test);
        self.pip = Some(floating);
        Ok(())
    }
    pub fn return_pip(&mut self, parent: &Window) -> Result<()> {
        if self.pip.is_some() {
            desktop::attach(&self.window, parent)?;
            self.pip = None;
            self.pip_hidden = false;
            self.area = Area::default();
        }
        if let Some(ticket) = self.pip_ticket.take() {
            self.script(media::restore(ticket));
        }
        Ok(())
    }
}
