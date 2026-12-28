use crate::{
    art::*,
    model::{Action, Id, Model, Panel, SPACES},
    store::{Link, Storage},
};
use egui::{Align2, Color32 as Color, Context, FontId, Key, Rect, TextEdit, Ui, pos2, vec2};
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
    pub position: u32,
    pub seconds: Option<f64>,
    pub blocked: u32,
}

impl Info {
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
    Reload,
    History(i8),
    Favorite,
    ReturnVideo(Id),
    SaveNote,
    DeleteNote(usize),
    Follow(Link),
    SaveSession,
    Restore(usize),
    RemoveSession(usize),
    Shield,
    Read,
    Ask,
    TabMenu(Id, egui::Pos2),
    Zoom(f32),
    UndoClose,
    CheckUpdates,
    AutomaticUpdates(bool),
    RestartUpdated,
}

pub struct Interface {
    pub art: Art,
    pub model: Model,
    pub storage: Storage,
    pub pages: HashMap<Id, Info>,
    pub command: Option<Command>,
    pub address: String,
    pub address_focus: bool,
    pub address_editing: bool,
    pub home_query: String,
    pub home_focus: bool,
    pub note: String,
    pub note_focus: bool,
    pub note_source: Option<Link>,
    pub note_request: Option<Instant>,
    drafts: HashMap<u32, (String, Option<Link>)>,
    pub note_index: Option<u32>,
    pub search: String,
    pub search_focus: bool,
    pub agent_query: String,
    pub selection: String,
    pub answer: String,
    pub busy: bool,
    pub session_label: String,
    pub pending_delete: Option<usize>,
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
            model,
            storage,
            pages,
            command: None,
            address: String::new(),
            address_focus: false,
            address_editing: false,
            home_query: String::new(),
            home_focus: true,
            note: String::new(),
            note_focus: false,
            note_source: None,
            note_request: None,
            drafts: HashMap::new(),
            note_index: None,
            search: String::new(),
            search_focus: false,
            agent_query: String::new(),
            selection: String::new(),
            answer: String::new(),
            busy: false,
            session_label: String::new(),
            pending_delete: None,
            message: None,
            rail_start: 0,
            updates: Default::default(),
        };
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
        self.message = Some((text.into(), Instant::now() + Duration::from_secs(4)));
    }
    pub fn save(&mut self) {
        if self.storage.save().is_err() {
            self.toast("Não foi possível gravar no perfil local.");
        }
    }
    pub fn open_panel(&mut self, kind: Panel) {
        self.command = Some(Command::Act(Action::Panel(kind)))
    }
    // Never leave the editor locked if a page does not answer.
    pub fn note_wait(&self) -> Option<Duration> {
        Duration::from_secs(2).checked_sub(self.note_request?.elapsed())
    }
    pub fn switch_draft(&mut self, old: u32) {
        let next = self.model.session.space;
        if next == old {
            return;
        }
        if !self.note.is_empty() {
            self.drafts.insert(
                old,
                (std::mem::take(&mut self.note), self.note_source.take()),
            );
        }
        (self.note, self.note_source) = self.drafts.remove(&next).unwrap_or_default();
        self.note_index = None;
        self.note_request = None;
        self.session_label.clear();
        self.agent_query.clear();
    }

    pub fn discard_context(&mut self) {
        self.selection.clear();
        self.answer.clear();
        self.busy = false;
    }
    pub fn begin_address(&mut self) {
        self.address = if self.model.session.presentation == 0 {
            self.active().url.clone()
        } else {
            String::new()
        };
        self.address_focus = true;
        self.address_editing = true;
    }

    pub fn paint(&mut self, ui: &mut Ui) -> Rect {
        let all = ui.max_rect();
        let size = all.size();
        let layout = self.model.layout(size.x);
        let rail = layout.rail as f32;
        let side = layout.panel as f32;
        let bar = layout.bar as f32;
        let inset = layout.inset as f32;
        let content = area(
            rail + inset,
            bar,
            size.x - rail - side - 2. * inset,
            size.y - bar - inset,
        );
        fill(ui, all, 0, BG);
        if rail > 0. {
            self.rail(ui, rail, size.y);
            self.toolbar(ui, rail + inset, size.x - inset);
        }
        if side > 0. {
            self.panel(
                ui,
                area(size.x - side, bar, side - inset, size.y - bar - inset),
            );
        }
        let id = self.model.active();
        if self.home() {
            self.new_tab(ui, content, if bar > 0. { 14 } else { 0 });
        } else if self.model.tab(id).is_some_and(|t| t.floating == 1) {
            self.art.backdrop(ui, content, 14);
            let rect = Rect::from_center_size(content.center(), vec2(246., 110.));
            shadow(ui, rect, 15);
            fill(ui, rect, 15, PANEL);
            self.art
                .icon(ui, "pip", rect.center_top() + vec2(0., 25.), 24., ACCENT);
            let title = if self.model.session.presentation == 0 {
                self.active().label()
            } else {
                "Vídeo em reprodução"
            };
            line(
                ui,
                rect.shrink2(vec2(20., 0.)).translate(vec2(0., -3.)),
                title,
                14.,
                FG,
            );
            if primary(
                ui,
                area(rect.left() + 14., rect.bottom() - 39., 218., 30.),
                "Voltar para a aba",
            ) {
                self.command = Some(Command::ReturnVideo(id));
            }
        } else if self.active().failed {
            self.art.backdrop(ui, content, 14);
            let pos = content.center();
            label(
                ui,
                pos - vec2(0., 21.),
                Align2::CENTER_CENTER,
                "Não foi possível abrir a página",
                19.,
                FG,
            );
            if primary(
                ui,
                Rect::from_center_size(pos + vec2(0., 22.), vec2(180., 36.)),
                "Tentar novamente",
            ) {
                self.command = Some(Command::Reload)
            }
        } else {
            fill(ui, content, 14, WHITE)
        }
        if let Some((text, due)) = &self.message {
            if *due <= Instant::now() {
                self.message = None;
            } else {
                // Browser-owned status stays outside the native web surface.
                let r = if self.home() {
                    area(
                        content.left() + 14.,
                        content.bottom() - 94.,
                        (content.width() - 28.).min(552.),
                        38.,
                    )
                } else {
                    area(rail + 10., 6., (size.x - rail - 60.).min(620.), 36.)
                };
                fill(ui, r, 12, INK);
                line(ui, r.shrink2(vec2(12., 1.)), text, 14., WHITE);
                ui.ctx()
                    .request_repaint_after(due.saturating_duration_since(Instant::now()));
            }
        }
        content
    }

    fn new_tab(&mut self, ui: &mut Ui, r: Rect, round: u8) {
        self.art.backdrop(ui, r, round);
        let w = r.width();
        let h = r.height();
        let mark = (w * 0.078).clamp(46., 94.).min(w * 0.23);
        let center = pos2(r.center().x, r.top() + h * 0.30);
        let input_w = (w * 0.80).min(586.);
        let input_h = if w < 680. { 46. } else { 52. };
        let offset = (mark + input_h + 19.) / 2.;
        self.art
            .wordmark(ui, center + vec2(0., -offset + mark / 2.), mark);
        let search = Rect::from_center_size(
            center + vec2(0., offset - input_h / 2.),
            vec2(input_w, input_h),
        );
        shadow(ui, search, 26);
        fill(
            ui,
            search,
            26,
            Color::from_rgba_unmultiplied(255, 255, 255, 236),
        );
        edge(ui, search, 26, Color::from_rgb(202, 216, 225));
        self.art.icon(
            ui,
            "search",
            search.left_center() + vec2(26., 0.),
            19.,
            MUTED,
        );
        let hint = w >= 490.;
        if hint {
            let key = area(search.right() - 57., search.center().y - 12., 45., 24.);
            fill(ui, key, 8, BASE);
            edge(ui, key, 8, LINE);
            label(ui, key.center(), Align2::CENTER_CENTER, "Ctrl K", 12., DIM);
        }
        let rect = area(
            search.left() + 45.,
            search.center().y - 13.,
            input_w - if hint { 111. } else { 58. },
            26.,
        );
        let id = egui::Id::unique("home");
        let resp = ui.place(
            rect,
            TextEdit::singleline(&mut self.home_query)
                .id(id)
                .font(FontId::proportional(if w < 680. { 14. } else { 16. }))
                .desired_width(rect.width())
                .text_color(FG)
                .hint_text(if w < 370. {
                    "Pesquisar"
                } else {
                    "Pesquisar ou digitar endereço"
                })
                .frame(egui::Frame::NONE)
                .char_limit(8192),
        );
        if (self.home_focus && self.model.session.panel == 0 && !self.address_editing)
            || ui.input(|i| {
                i.pointer.primary_clicked()
                    && i.pointer.interact_pos().is_some_and(|p| search.contains(p))
            })
        {
            resp.request_focus();
            self.home_focus = false;
        }
        if resp.lost_focus()
            && ui.input(|i| i.key_pressed(Key::Enter))
            && !self.home_query.trim().is_empty()
        {
            self.command = Some(Command::Go(self.home_query.clone()));
        }
        if h > 275. && self.model.session.focus == 0 {
            let footer = area(r.left() + 16., r.bottom() - 50., 113., 34.);
            let dark = Color::from_rgba_unmultiplied(18, 39, 53, 150);
            fill(ui, footer, 18, dark);
            edge(ui, footer, 18, Color::from_white_alpha(65));
            ui.painter().circle_filled(
                footer.left_center() + vec2(16., 0.),
                3.6,
                Color::from_rgb(191, 230, 255),
            );
            label(
                ui,
                footer.left_center() + vec2(28., 0.),
                Align2::LEFT_CENTER,
                SPACES[self.model.session.space as usize - 1],
                13.,
                WHITE,
            );
            self.art.icon(
                ui,
                "chev",
                footer.right_center() - vec2(15., 0.),
                13.,
                WHITE,
            );
            if tap(ui, "space-selector", footer).clicked() {
                self.open_panel(Panel::Spaces)
            }
            let settings = area(footer.right() + 8., footer.top(), 34., 34.);
            fill(ui, settings, 17, dark);
            edge(ui, settings, 17, Color::from_white_alpha(65));
            self.art.icon(ui, "sliders", settings.center(), 16., WHITE);
            if tap(ui, "preferences", settings)
                .on_hover_text("Preferências")
                .clicked()
            {
                self.open_panel(Panel::Options)
            }
        }
    }
}

pub fn primary(ui: &Ui, r: Rect, s: &str) -> bool {
    let res = tap(ui, (s, r.left() as i32, r.top() as i32), r);
    fill(ui, r, 10, if res.hovered() { INK } else { ACCENT });
    label(ui, r.center(), Align2::CENTER_CENTER, s, 14., WHITE);
    res.clicked()
}
