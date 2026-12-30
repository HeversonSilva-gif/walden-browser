use crate::{
    art::*,
    model::{Action, Effects, Id, Model, Panel, domain, visual},
    store::{Link, Storage},
};
use egui::{Align2, Context, Rect, Ui, vec2};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Info {
    pub title: String,
    pub url: String,
    pub icon: Option<egui::TextureHandle>,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub failed: bool,
    pub cert: bool,
    pub(crate) cert_wait: bool,
    pub(crate) cert_nav: u64,
    pub(crate) cert_from_gen: u64,
    pub(crate) cert_load: bool,
    pub(crate) cert_restored: bool,
    pub asking: bool,
    pub permission_origin: String,
    pub permission_feature: u32,
    pub position: u32,
    pub seconds: Option<f64>,
    pub video: Option<u32>,
    pub blocked: u32,
    pub(crate) background: Option<Instant>,
}

impl From<Link> for Info {
    fn from(link: Link) -> Self {
        Self {
            title: link.title,
            url: link.url,
            position: link.scroll,
            seconds: link.seconds,
            video: link.video,
            ..Default::default()
        }
    }
}

impl Info {
    pub(crate) fn minutes_away(&self) -> u32 {
        if self.loading || self.failed || self.url.is_empty() || self.url == "about:blank" {
            return 0;
        }
        self.background.map_or(0, |at| {
            (at.elapsed().as_secs() / 60).min(u32::MAX as u64) as u32
        })
    }

    pub(crate) fn local_video(&self) -> bool {
        self.url.starts_with("https://midia.walden.invalid/")
    }
    pub fn label(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else if self.url.is_empty() {
            "Nova aba"
        } else {
            &self.url
        }
    }
}

#[derive(Debug, Clone)]
pub enum Command {
    Act(Action),
    Go(String),
    Open(String),
    // Only native payloads need variants. Controls keep their Blood
    // operation and argument up to the subsystem that consumes them.
    Control(u32, u32),
    Inspect(u32, Id, u64),
    Follow(Link),
    Restore(usize, Option<u64>),
    TabMenu(Id, egui::Pos2),
}

pub struct Interface {
    pub art: Art,
    pub(crate) view: visual::View,
    pub(crate) navigation: crate::chrome::Navigation,
    pub(crate) board: crate::model::board::Cache,
    pub model: Model,
    pub storage: Storage,
    pub(crate) archive: crate::store::checkpoint::Archive,
    pub pages: HashMap<Id, Info>,
    pub closed: HashMap<Id, Link>,
    pub command: Option<Command>,
    pub address: String,
    pub editor: visual::Editor,
    pub home_query: String,
    pub note: String,
    pub note_source: Option<Link>,
    pub note_request: Option<Instant>,
    drafts: HashMap<u32, (String, Option<Link>)>,
    pub search: String,
    pub agent_query: String,
    pub selection: String,
    pub answer: String,
    pub local_job: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub session_label: String,
    pub pending_delete: Option<visual::Target>,
    pub message: Option<(String, Instant)>,
    pub rail_start: usize,
    pub updates: crate::updates::Updates,
}

impl Interface {
    pub fn new(ctx: &Context, storage: Storage) -> Self {
        let model = Model::new(storage.profile.expanded);
        let mut pages = HashMap::new();
        pages.insert(model.active(), Info::default());
        let warning = storage.error.clone();
        let mut ui = Self {
            art: Art::load(ctx),
            view: Default::default(),
            navigation: Default::default(),
            board: Default::default(),
            model,
            storage,
            archive: Default::default(),
            pages,
            closed: HashMap::new(),
            command: None,
            address: String::new(),
            editor: visual::Editor::HOME,
            home_query: String::new(),
            note: String::new(),
            note_source: None,
            note_request: None,
            drafts: HashMap::new(),
            search: String::new(),
            agent_query: String::new(),
            selection: String::new(),
            answer: String::new(),
            local_job: None,
            session_label: String::new(),
            pending_delete: None,
            message: None,
            rail_start: 0,
            updates: Default::default(),
        };
        ui.load_journal();
        if let Some(w) = warning {
            ui.toast(w)
        }
        ui
    }
    pub fn active(&self) -> &Info {
        &self.pages[&self.model.active()]
    }
    pub fn home(&self) -> bool {
        self.active().url.is_empty()
    }
    pub fn favorite(&self) -> bool {
        self.storage
            .profile
            .favorites
            .iter()
            .any(|p| p.space == self.model.session.space && p.url == self.active().url)
    }
    pub fn toast(&mut self, text: impl Into<String>) {
        self.message = Some((
            text.into(),
            Instant::now() + Duration::from_millis(visual::nevoa().toast_ms.into()),
        ));
    }
    pub fn save(&mut self) {
        if self.storage.save().is_err() {
            self.toast("Não foi possível gravar no perfil local.");
        }
    }
    pub(crate) fn review_action(&mut self, kind: u32, arg: u32) -> Option<Command> {
        self.pending_delete = None;
        if kind == 86 {
            self.model.restore_review = None;
            return None;
        }
        if kind == 85 {
            let preview = self.model.restore_review.as_ref()?;
            return preview
                .ready()
                .then_some(Command::Restore(preview.index, Some(preview.ticket)));
        }
        let old = self.model.restore_review.take();
        let open = self.model.current().filter_map(|tab| {
            self.pages
                .get(&tab.id)
                .map(|p| p.url.as_str())
                .filter(|url| !url.is_empty())
        });
        let preview = crate::model::review::Review::update(
            old,
            &self.model.session,
            &self.storage.profile.sessions,
            kind,
            arg,
            open,
        );
        self.model.restore_review = preview;
        if self.model.restore_review.is_none() {
            self.toast("Não foi possível revisar esta sessão. Abra a lista novamente.");
        }
        None
    }

    pub(crate) fn left_page(&mut self, id: Id) {
        if let Some(page) = self.pages.get_mut(&id) {
            page.background = Some(Instant::now());
        }
    }

    pub(crate) fn install_session(
        &mut self,
        index: usize,
        ticket: Option<u64>,
    ) -> Result<(), &'static str> {
        let (pages, batch) = crate::model::library::restore(
            &self.model,
            &self.storage.profile.sessions,
            index,
            ticket,
        )?;
        let error = "Não foi possível restaurar a sessão.";
        self.pages.try_reserve(pages.len()).map_err(|_| error)?;
        let previous = self.model.active();
        let ids = self
            .model
            .restore(batch, pages.iter().map(|p| p.space))
            .ok_or(error)?;
        for (id, page) in ids.zip(pages) {
            self.pages.insert(id, page.clone().into());
        }
        self.left_page(previous);
        self.clear_catalog();
        // Activation already revoked the previous grant. Drop its pending
        // work only after the complete batch has been accepted.
        self.discard_context();
        self.pending_delete = None;
        Ok(())
    }

    fn clear_catalog(&mut self) {
        self.search.clear();
        self.board.release();
    }

    pub fn open_panel(&mut self, kind: Panel) {
        self.command = Some(Command::Act(Action::panel(kind)))
    }
    // Never leave the editor locked if a page does not answer.
    pub fn note_wait(&self) -> Option<Duration> {
        Duration::from_millis(visual::nevoa().note_ms.into())
            .checked_sub(self.note_request?.elapsed())
    }
    pub fn draft_count(&self) -> u32 {
        u32::from(!self.note.trim().is_empty())
            + self
                .drafts
                .values()
                .filter(|(text, _)| !text.trim().is_empty())
                .count() as u32
    }

    pub fn keep_note(&self) -> bool {
        let sheet = self.model.sheet();
        !self.note.is_empty() || sheet.editing != 0 || sheet.binding != 0
    }

    pub(crate) fn act(&mut self, action: Action, testing: bool, has_link: bool) -> Effects {
        let effects = self.model.dispatch(
            action,
            domain::ActionFacts {
                editor: self.editor,
                has_context: (self.model.chat.pending != 0
                    || self.model.chat.notice != 0
                    || !self.selection.is_empty()
                    || !self.answer.is_empty())
                .into(),
                note_empty: (!self.keep_note()).into(),
                note_space: self.note_source.as_ref().map_or(0, |link| link.space),
                testing: testing.into(),
                has_link: has_link.into(),
                first: self.rail_start as u64,
                visible: self.view.plan.rail.visible,
                ..Default::default()
            },
        );
        if effects.accepted == 0 {
            return effects;
        }
        if effects.left != 0 {
            self.left_page(effects.left);
        }
        self.editor = effects.editor;
        if effects.clear_home != 0 {
            self.home_query.clear();
        }
        if effects.clear_catalog != 0 {
            self.clear_catalog();
        }
        let draft = effects.draft;
        if draft.changed == 0 {
            return effects;
        }
        if draft.save != 0 {
            let page = self.note_source.take().filter(|_| draft.keep_page != 0);
            self.drafts
                .insert(draft.save, (std::mem::take(&mut self.note), page));
        }
        (self.note, self.note_source) = self.drafts.remove(&draft.restore).unwrap_or_default();
        self.note_request = None;
        self.session_label.clear();
        self.agent_query.clear();
        effects
    }

    pub fn stop_job(&mut self) {
        if let Some(cancel) = &self.local_job {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        self.selection.clear();
        self.answer.clear();
    }

    pub fn discard_context(&mut self) {
        self.stop_job();
        self.model.chat = Default::default();
    }

    pub fn begin_address(&mut self) {
        self.address = if self.model.session.presentation == 0 {
            self.active().url.clone()
        } else {
            String::new()
        };
        self.editor = visual::Editor::ADDRESS;
    }

    fn prepare_view(&mut self, ui: &Ui) {
        let size = ui.max_rect().size();
        let page = self.active();
        let chrome = self.model.session.focus == 0;
        // Only egui can decide whether a higher layer owns this pointer.
        let (delta, pointer) = ui.input(|i| (i.smooth_scroll_delta().y, i.pointer.hover_pos()));
        let (wheel, p) = match pointer.filter(|_| chrome && ui.rect_contains_pointer(ui.max_rect()))
        {
            Some(pos) => (delta, pos.to_vec2()),
            None => (0., vec2(-1., -1.)),
        };
        let input = visual::Input {
            width: size.x,
            height: size.y,
            home: page.url.is_empty().into(),
            failed: page.failed.into(),
            asking: page.asking.into(),
            cert: page.cert.into(),
            permission_feature: page.permission_feature,
            loading: page.loading.into(),
            has_message: self.message.is_some().into(),
            back: page.back.into(),
            forward: page.forward.into(),
            favorite: (chrome && self.favorite()).into(),
            has_blocks: (page.blocked > 0).into(),
            local_video: page.local_video().into(),
            editor: self.editor,
            first: self.rail_start as u64,
            wheel,
            pointer_x: p.x,
            pointer_y: p.y,
            ..Default::default()
        };
        self.rail_start =
            self.view
                .update(&self.model, input, self.navigation.focused_tab(), |tab| {
                    let page = &self.pages[&tab.id];
                    visual::TabInput {
                        id: tab.id,
                        sleeping: tab.sleeping,
                        pinned: tab.pinned,
                        floating: tab.floating,
                        home: page.url.is_empty().into(),
                        video: page.local_video().into(),
                        favicon: page.icon.is_some().into(),
                        ..Default::default()
                    }
                });
    }

    pub fn paint(&mut self, ui: &mut Ui) -> Rect {
        if let Some((_, due)) = &self.message {
            if let Some(delay) = due.checked_duration_since(Instant::now()) {
                ui.ctx().request_repaint_after(delay);
            } else {
                self.message = None;
            }
        }
        self.navigation.read(ui);
        self.prepare_view(ui);
        self.paint_scene(ui);
        bounds(self.view.plan.content)
    }
}

pub(crate) fn paint_primary(ui: &Ui, res: &egui::Response, s: &str) {
    let style = &visual::nevoa().primary;
    let color = feedback(ui, res, style, crate::model::board::theme().look.primary);
    label(
        ui,
        res.rect.center(),
        Align2::CENTER_CENTER,
        s,
        style.font_size,
        color,
    );
}
