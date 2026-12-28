use crate::{
    art::*,
    model::{Action, Panel, SPACES},
    ui::{Command, Interface},
};
use egui::{Align2, FontId, Key, Rect, TextEdit, Ui, pos2, vec2};

impl Interface {
    pub fn toolbar(&mut self, ui: &mut Ui, x: f32, end: f32) {
        let active = self.active();
        let back = active.back;
        let next = active.forward;
        let home = self.home();
        let loading = active.loading;
        let can_go = self
            .model
            .tab(self.model.active())
            .is_some_and(|t| t.floating == 0);
        let tool = |x: f32| area(x, 8., 31., 32.);
        let wide = self.model.session.expanded != 0;
        if self.art.tool(
            ui,
            tool(x),
            "rail",
            if wide {
                "Recolher abas  ·  Ctrl+B"
            } else {
                "Expandir abas  ·  Ctrl+B"
            },
            wide,
            true,
        ) {
            self.command = Some(Command::Act(Action::Expand(!wide)));
        }
        if self.art.tool(
            ui,
            tool(x + 37.),
            "back",
            "Voltar  ·  Alt+←",
            false,
            back && can_go,
        ) {
            self.command = Some(Command::History(-1))
        }
        if self.art.tool(
            ui,
            tool(x + 68.),
            "next",
            "Avançar  ·  Alt+→",
            false,
            next && can_go,
        ) {
            self.command = Some(Command::History(1))
        }
        if self.art.tool(
            ui,
            tool(x + 99.),
            "reload",
            "Recarregar  ·  Ctrl+R",
            false,
            !home && can_go,
        ) {
            self.command = Some(Command::Reload)
        }
        for (i, (name, title, kind)) in [
            ("dots", "Menu", Panel::Options),
            ("spark", "Agente local  ·  Ctrl+Shift+A", Panel::Agent),
            ("note", "Notas rápidas  ·  Ctrl+Shift+N", Panel::Notes),
            ("shield", "Proteção do site", Panel::Shield),
        ]
        .iter()
        .enumerate()
        {
            let xx = end - 31. - i as f32 * 31. - if i == 3 { 5. } else { 0. };
            if self
                .art
                .tool(ui, tool(xx), name, title, self.model.show(*kind), true)
            {
                self.open_panel(*kind)
            }
            if *kind == Panel::Shield && self.active().blocked > 0 {
                ui.painter().circle_filled(pos2(xx + 23., 16.), 3., ACCENT);
            }
        }
        fill(ui, area(end - 96., 16., 1., 16.), 0, LINE);
        let r = area(x + 135., 7., end - 269. - x, 34.);
        fill(ui, r, 12, egui::Color32::from_rgb(247, 250, 251));
        edge(ui, r, 12, if self.address_editing { ACCENT } else { LINE });
        self.art
            .icon(ui, "globe", r.left_center() + vec2(16., 0.), 15., DIM);
        let fav = area(r.right() - 31., r.top() + 2., 29., 30.);
        if self.art.tool(
            ui,
            fav,
            if self.favorite() { "check" } else { "star" },
            "Favorito  ·  Ctrl+D",
            self.favorite(),
            !home,
        ) {
            self.command = Some(Command::Favorite)
        }
        let input = area(r.left() + 31., r.center().y - 12., r.width() - 63., 24.);
        if self.address_editing || self.address_focus {
            let id = egui::Id::unique("address");
            let resp = ui.place(
                input,
                TextEdit::singleline(&mut self.address)
                    .id(id)
                    .desired_width(input.width())
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.))
                    .text_color(FG)
                    .char_limit(8192),
            );
            if self.address_focus {
                resp.request_focus();
                self.address_focus = false;
                if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                    use egui::text::{CCursor, CCursorRange};
                    state.cursor.set_char_range(Some(CCursorRange::two(
                        CCursor::new(0usize),
                        CCursor::new(self.address.chars().count()),
                    )));
                    TextEdit::store_state(ui.ctx(), id, state);
                }
            } else if resp.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.command = Some(Command::Go(self.address.clone()))
                }
                self.address_editing = false;
            }
        } else {
            let label = if self.model.session.presentation != 0 {
                "Apresentação"
            } else if home {
                "Nova aba"
            } else if self
                .active()
                .url
                .starts_with("https://midia.walden.invalid/")
            {
                "Vídeo local · Walden"
            } else {
                self.active().url.as_str()
            };
            line(ui, input, label, 13.5, if home { DIM } else { FG });
            if tap(ui, "address-click", r.with_max_x(fav.left()))
                .on_hover_cursor(egui::CursorIcon::Text)
                .clicked()
            {
                self.begin_address()
            }
        }
        if loading {
            let t = ui.input(|i| i.time) as f32;
            let w = r.width() * 0.17;
            fill(
                ui,
                area(
                    r.left() + 8. + (r.width() - 16. - w) * ((t * 3.6).sin() * 0.5 + 0.5),
                    r.bottom() - 1.,
                    w,
                    2.,
                ),
                1,
                ACCENT,
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(55));
        }
    }

    pub fn rail(&mut self, ui: &mut Ui, rail: f32, h: f32) {
        let wide = rail > 60.;
        let inset = if wide { 10. } else { 5. };
        let row = |y| area(inset, y, rail - inset * 2., 34.);
        let brand = row(7.);
        let brand_btn = tap(ui, "brand", brand).on_hover_text("Nova aba  ·  Ctrl+T");
        if brand_btn.hovered() {
            fill(ui, brand, 10, HOVER)
        }
        if wide {
            self.art
                .wordmark(ui, pos2(brand.left() + 67., brand.center().y), 27.)
        } else {
            self.art.icon(ui, "W", brand.center(), 27., INK)
        }
        if brand_btn.clicked() {
            self.command = Some(Command::Act(Action::New))
        }
        let offset = if wide {
            let w = row(50.);
            fill(ui, w, 10, HOVER);
            if self.art.row(
                ui,
                w,
                "workspace",
                "profile",
                SPACES[self.model.session.space as usize - 1],
                false,
            ) {
                self.open_panel(Panel::Spaces)
            }
            self.art
                .icon(ui, "chev", w.right_center() - vec2(16., 0.), 14., DIM);
            label(
                ui,
                pos2(inset + 8., 109.),
                Align2::LEFT_CENTER,
                "Abas abertas",
                12.,
                DIM,
            );
            125.
        } else {
            50.
        };
        let rows = self.model.current().collect::<Vec<_>>();
        let max = ((h - offset - 167.) / 36.).floor().max(1.) as usize;
        let bound = rows.len().saturating_sub(max);
        if ui.rect_contains_pointer(area(0., offset, rail, h - offset - 110.)) && bound > 0 {
            let wheel = ui.input(|i| i.smooth_scroll_delta().y);
            if wheel != 0. {
                self.rail_start =
                    self.rail_start
                        .saturating_add_signed(if wheel < 0. { 1 } else { -1 });
            }
        }
        self.rail_start = self.rail_start.min(bound);
        for (ix, tab) in rows.iter().skip(self.rail_start).take(max).enumerate() {
            let r = row(offset + ix as f32 * 36.);
            let active = tab.id == self.model.active();
            let page = &self.pages[&tab.id];
            let label = if self.model.session.presentation == 0 {
                page.label().to_string()
            } else {
                format!("Aba {}", ix + self.rail_start + 1)
            };
            let hovered = ui.rect_contains_pointer(r);
            let close = wide && (active || hovered);
            if active || hovered {
                fill(ui, r, 10, if active { PANEL } else { HOVER });
                if active {
                    fill(ui, area(r.left(), r.center().y - 7., 2., 14.), 1, ACCENT)
                }
            }
            let color = if tab.sleeping != 0 {
                FADED
            } else if active {
                FG
            } else {
                MUTED
            };
            let center = r.left_center() + vec2(17., 0.);
            if let Some(texture) = page
                .icon
                .as_ref()
                .filter(|_| self.model.session.presentation == 0)
            {
                ui.painter().image(
                    texture.id(),
                    Rect::from_center_size(center, vec2(16., 16.)),
                    area(0., 0., 1., 1.),
                    if tab.sleeping == 0 { WHITE } else { FADED },
                );
            } else {
                let name = if self.model.session.presentation != 0 {
                    "privacy"
                } else if page.url.is_empty() {
                    "W"
                } else if page.url.starts_with("https://midia.walden.invalid/") {
                    "play"
                } else {
                    "globe"
                };
                self.art
                    .icon(ui, name, center, 17., if active { ACCENT } else { color });
            }
            let right = if close {
                r.right() - 30.
            } else {
                r.right() - 4.
            };
            if wide {
                line(
                    ui,
                    area(
                        r.left() + 37.,
                        r.top(),
                        right - r.left() - if tab.floating == 1 { 58. } else { 38. },
                        r.height(),
                    ),
                    &label,
                    14.,
                    color,
                )
            }
            if tab.floating == 1 {
                let p = if wide {
                    pos2(right - 10., r.center().y)
                } else {
                    r.right_bottom() - vec2(7., 7.)
                };
                fill(ui, Rect::from_center_size(p, vec2(12., 12.)), 4, PANEL);
                self.art.icon(ui, "pip", p, 13., ACCENT);
            }
            let res = tap(
                ui,
                ("tab", tab.id),
                r.with_max_x(if close { right } else { r.right() }),
            )
            .on_hover_text(&label);
            if res.clicked() {
                self.command = Some(Command::Act(Action::Select(tab.id)));
            }
            if res.secondary_clicked() {
                self.command = Some(Command::TabMenu(
                    tab.id,
                    res.interact_pointer_pos().unwrap_or(r.center()),
                ))
            }
            if res.middle_clicked()
                || (close
                    && self.art.tool(
                        ui,
                        area(right, r.top() + 3., 27., 28.),
                        "close",
                        "Fechar aba",
                        false,
                        true,
                    ))
            {
                self.command = Some(Command::Act(Action::Close(tab.id)));
            }
        }
        let y = offset + rows.len().min(max) as f32 * 36. + 7.;
        fill(ui, area(inset + 3., y, rail - 2. * inset - 6., 1.), 1, LINE);
        if self
            .art
            .row(ui, row(y + 8.), "new", "plus", "Nova aba", false)
        {
            self.command = Some(Command::Act(Action::New))
        }
        for (i, (name, text, panel)) in [
            ("layers", "Sessões", Panel::Sessions),
            ("bookmark", "Favoritos", Panel::Bookmarks),
        ]
        .iter()
        .enumerate()
        {
            if self.art.row(
                ui,
                row(h - 113. + 36. * i as f32),
                name,
                name,
                text,
                self.model.show(*panel),
            ) {
                self.open_panel(*panel)
            }
        }
        let profile = row(h - 41.);
        let btn = tap(ui, "profile", profile).on_hover_text("Espaços de trabalho");
        if btn.hovered() {
            fill(ui, profile, 10, HOVER)
        }
        let letter = SPACES[self.model.session.space as usize - 1]
            .chars()
            .next()
            .unwrap();
        ui.painter()
            .circle_filled(profile.left_center() + vec2(17., 0.), 12., ACCENT);
        label(
            ui,
            profile.left_center() + vec2(17., 0.),
            Align2::CENTER_CENTER,
            letter,
            14.,
            WHITE,
        );
        if wide {
            label(
                ui,
                profile.left_center() + vec2(39., 0.),
                Align2::LEFT_CENTER,
                "Perfil local",
                14.,
                MUTED,
            )
        }
        if btn.clicked() {
            self.open_panel(Panel::Spaces)
        }
        let grip = area(rail - 2., 0., 6., h);
        let response = ui
            .interact(grip, ui.scope_id().with("resize"), egui::Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if response.hovered() || response.dragged() {
            fill(ui, grip.shrink2(vec2(2., 12.)), 1, FADED)
        }
        if response.dragged()
            && let Some(p) = response.interact_pointer_pos()
        {
            let next = p.x > 110.;
            if next != wide {
                self.command = Some(Command::Act(Action::Expand(next)))
            }
        }
        if response.double_clicked() {
            self.command = Some(Command::Act(Action::Expand(!wide)))
        }
    }
}
