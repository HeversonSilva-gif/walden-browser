use crate::{
    art::*,
    model::{Action, Effects, Id, Model, Panel, domain, visual, web_url},
    store::{Link, Storage},
};
use egui::{Align2, Context, Rect, Ui, vec2};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use url::Url;

#[derive(Default)]
pub struct Info {
    pub title: String,
    pub url: String,
    pub icon: Option<egui::TextureHandle>,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub failed: bool,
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
    pub(crate) historico: crate::store::historico::Archive,
    // An unreadable archive is never overwritten: this session records in
    // memory only (and refuses writes) until the file is restored.
    pub(crate) historico_sealed: bool,
    historico_warned: bool,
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
        let (historico, historico_sealed) = match storage.read_historico() {
            Ok(Some(data)) => (data, false),
            Ok(None) => (Default::default(), false),
            Err(_) => (Default::default(), true),
        };
        let mut ui = Self {
            art: Art::load(ctx),
            view: Default::default(),
            navigation: Default::default(),
            board: Default::default(),
            model,
            storage,
            archive: Default::default(),
            historico,
            historico_sealed,
            historico_warned: false,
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
        // The window kept measuring while the browser was closed: opening
        // drops what it already retires, before any panel shows the list.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if ui.historico.expire(now) > 0 {
            ui.save_historico();
        }
        if let Some(w) = warning {
            ui.toast(w)
        } else if ui.historico_sealed && ui.storage.journal_available() {
            ui.toast("Não consegui ler o histórico. Ele ficará sem gravar nesta sessão.")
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

    fn save_historico(&mut self) {
        if self.historico_sealed || self.storage.write_historico(&self.historico).is_ok() {
            return;
        }
        // The failed replacement left the original file intact. Keep the
        // records in memory and try again on the next visit, with one toast.
        if !self.historico_warned {
            self.historico_warned = true;
            self.toast("Não foi possível gravar o histórico.");
        }
    }

    // The address never crosses the FFI: the host reduces a completed load
    // to flags and counts, Blood decides what survives, and only survivors
    // gain a record, newest first. A refused visit changes nothing on disk.
    // A recusa come antes: a aba privada não grava visita — a decisão é da
    // regra (tipo HISTORY), a aplicação é do host.
    pub(crate) fn record_visit(&mut self, id: Id, space: u32, title: &str, url: &Url) {
        let private = self.model.privado.is(id);
        if crate::model::privado::decide(crate::model::privado::KIND_HISTORY, private).allow == 0 {
            return;
        }
        if self.historico_sealed
            || space == 0
            || url.as_str().len() > 8192
            || !web_url(url)
        {
            return;
        }
        // A duplicate of the newest record (a reload of the same page) is
        // not a second visit.
        if self
            .historico
            .entries
            .first()
            .is_some_and(|e| e.space == space && e.url == url.as_str())
        {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        // A clock set backwards must not wedge the journal: every stored
        // time folds up to the new visit's moment, keeping newest-first
        // order, and recording resumes.
        for entry in &mut self.historico.entries {
            entry.at = entry.at.min(now);
        }
        let flags = crate::model::historico::Visit {
            query: url.query().is_some(),
            fragment: url.fragment().is_some(),
            credentials: !url.username().is_empty() || url.password().is_some(),
        };
        let stale = self.historico.stale(now);
        let step = crate::model::historico::visit(
            self.historico.entries.len() as u32,
            self.historico.days,
            self.historico.cap,
            flags,
            stale,
            crate::store::historico::UNIT_BYTES,
        );
        debug_assert!(step.reason <= 5);
        if step.reason != 0 {
            return;
        }
        debug_assert!(
            step.effect == crate::model::historico::HIST_RECORD
                || step.effect == crate::model::historico::HIST_PURGE
        );
        self.historico.entries.insert(
            0,
            crate::store::historico::Entry {
                title: title.chars().take(220).collect(),
                url: url.as_str().to_owned(),
                space,
                at: now,
            },
        );
        // The purge retires the oldest records, which are the tail.
        let total = self.historico.entries.len();
        if step.dropped as usize >= total {
            self.historico.entries.clear();
        } else if step.dropped > 0 {
            self.historico
                .entries
                .truncate(total - step.dropped as usize);
        }
        debug_assert_eq!(self.historico.entries.len() as u32, step.kept);
        self.save_historico();
    }

    // Panel commands arrive pre-validated by walden_panel_route_v4; the
    // host applies them to its copy of the policy and persists it.
    pub(crate) fn history_action(&mut self, code: u32, arg: u32) {
        match code {
            crate::model::historico::HIST_CLEAR => {
                // The panel promises "neste espaço": the clear retires only
                // the records of the space whose panel it is.
                if arg == 0 || arg > 3 {
                    return;
                }
                self.historico.entries.retain(|entry| entry.space != arg);
                // The file is only removed when it is unreadable (sealed):
                // a readable archive is rewritten in place by the save
                // below, which keeps the other spaces' records even when
                // the write fails. A sealed file never opens and must not
                // keep failing every later write — removing it cures the
                // state. Warn when the removal fails.
                if self.historico_sealed {
                    if self.storage.remove_historico().is_ok() {
                        self.historico_sealed = false;
                    } else {
                        self.toast("Não foi possível remover o arquivo do histórico.");
                    }
                }
            }
            crate::model::historico::HIST_TOGGLE => {
                if arg > 1 {
                    return;
                }
                // Turning the record back on revives the chosen window,
                // not a default one: the window lives outside the switch.
                self.historico.days = match (arg, self.historico.days) {
                    (1, 0) => self.historico.window,
                    (1, days) => days,
                    _ => 0,
                };
            }
            crate::model::historico::HIST_WINDOW => {
                if arg == 7 || arg == 30 || arg == 90 || arg == 365 {
                    self.historico.window = arg;
                    if self.historico.days != 0 {
                        self.historico.days = arg;
                    }
                } else {
                    return;
                }
            }
            _ => return,
        }
        // Opening and changing the option drop what the window already
        // retires — with the record off, the window keeps measuring.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.historico.expire(now);
        self.save_historico();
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
                        privacy: self.model.privado.is(tab.id).into(),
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
