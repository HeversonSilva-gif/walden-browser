use crate::model::op;
use crate::{
    art::*,
    model::{
        Action, Panel, Session,
        board::{self, Document, Row, theme},
        visual,
    },
    ui::{Command, Interface, paint_primary},
};
use egui::{Align2, FontId, Id, Key, Rect, Ui, UiBuilder, pos2, vec2};
use std::borrow::Cow;

use Face::*;

enum Face<'a> {
    // A highlighted note link is a button. Only workspaces announce selection.
    Choice(&'a str, board::Brush, Option<bool>),
    Close(&'a str),
    Primary(Option<(u32, &'a str)>),
    Reading(&'a str),
}

fn row(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_space(vec2(ui.available_width(), h)).1
}

fn columns(r: Rect, item: visual::Columns) -> (Rect, Rect) {
    (
        r.with_max_x((r.right() - item.reserve).max(r.left())),
        r.with_min_x((r.right() - item.action).max(r.left())),
    )
}

fn key(state: &Session, item: &Row) -> Id {
    // A result's source (tab, note, bookmark, session) distinguishes equal
    // original indices. Selection and toggle state must not change the ID.
    let variant = match item.widget {
        9 | 18 | 19 => item.style,
        11 => 0,
        _ => item.argument,
    };
    Id::unique((
        "board",
        state.panel,
        state.space,
        item.widget,
        item.action,
        variant,
    ))
}

// Paint clipped text exactly as before while exposing its unclipped value.
// A readout does not add another stop to the keyboard focus chain.
fn readout(ui: &Ui, rect: Rect, id: Id, text: impl Fn() -> String) {
    if ui.is_rect_visible(rect) {
        ui.interact(rect, id, egui::Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text()));
    }
}

fn heading(ui: &Ui, r: Rect, id: Id, text: &str, font: board::Font) {
    if ui.is_rect_visible(r) {
        line(ui, r, text, font.size, ink(font.ink));
        readout(ui, r, id, || text.into());
    }
}

fn caption(ui: &mut Ui, text: &str) {
    let look = &theme().look;
    let r = row(ui, look.caption_height);
    heading(ui, r, ui.auto_id_with("caption"), text, look.caption);
}

fn rich(text: &str, font: board::Font) -> egui::RichText {
    egui::RichText::new(text)
        .size(font.size)
        .color(ink(font.ink))
}

fn prose(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(rich(text, theme().look.body)).wrap());
}

fn described(hit: &egui::Response, description: &str) {
    if !description.is_empty() {
        hit.ctx
            .accesskit_node_builder(hit.id, |node| node.set_description(description));
    }
}

fn split(ui: &mut Ui) {
    let look = &theme().look;
    ui.add_space(look.before_rule);
    let r = row(ui, look.rule_height);
    if ui.is_rect_visible(r) {
        fill(ui, r, 0, LINE);
    }
    ui.add_space(look.after_rule)
}

fn meter_pair(ui: &mut Ui, item: &Row, doc: &Document) {
    let Some(pair) = theme().meters.get(item.style as usize) else {
        return;
    };
    let layout = |span, font: board::Font| {
        ui.painter().layout_no_wrap(
            doc.text(span).into(),
            FontId::proportional(font.size),
            ink(font.ink),
        )
    };
    let left = layout(item.label, pair.left);
    let right = layout(item.other, pair.right);
    let a = row(ui, item.height);
    // An unusually wide reading gets its own line in a narrow panel.
    let stack = left.size().x + ui.spacing().item_spacing.x + right.size().x > a.width();
    let b = if stack { row(ui, item.height) } else { a };
    readout(ui, a.union(b), ui.auto_id_with("meter"), || {
        format!("{}  ·  {}", left.text(), right.text())
    });
    let x = a.left_center() - vec2(0., left.size().y / 2.);
    let y = b.right_center() - vec2(right.size().x, right.size().y / 2.);
    ui.painter()
        .with_clip_rect(a)
        .galley(x, left, ink(pair.left.ink));
    ui.painter()
        .with_clip_rect(b)
        .galley(y, right, ink(pair.right.ink));
}

fn child(id: Id, column: u32) -> Id {
    if column == 0 { id } else { id.with(column) }
}

impl Interface {
    // Custom controls share the same hover, description, focus and activation
    // path. Egui's native checkboxes and text edits publish their own roles.
    fn control(&self, ui: &Ui, id: Id, r: Rect, name: &str, face: Face<'_>) -> bool {
        let mut hit = tap(ui, id, r);
        let visible = ui.is_rect_visible(r);
        match face {
            Choice(icon, paint, _) if visible => {
                let skin = visual::nevoa();
                let color = feedback(ui, &hit, &skin.row, paint);
                self.art.row_content(ui, hit.rect, icon, name, color, skin);
                hit = hit.on_hover_text(name);
            }
            Close(context) if visible => {
                let tool = &visual::nevoa().tool;
                let color = feedback(ui, &hit, tool, theme().look.close);
                self.art
                    .icon(ui, "close", hit.rect.center(), tool.icon_size, color);
                hit = hit.on_hover_text(name);
                described(&hit, context);
            }
            Primary(session) if visible => {
                paint_primary(ui, &hit, name);
                if let Some((index, title)) = session {
                    hit.ctx.accesskit_node_builder(hit.id, |node| {
                        node.set_description(format!("Sessão {} · {title}", u64::from(index) + 1));
                    });
                }
            }
            Reading(context) => described(&hit, context),
            _ => {}
        }
        hit.widget_info(|| match face {
            Choice(_, _, Some(selected)) => {
                egui::WidgetInfo::selected(egui::Role::Button, hit.enabled(), selected, name)
            }
            _ => egui::WidgetInfo::labeled(egui::Role::Button, hit.enabled(), name),
        });
        self.navigation.activated(ui, &hit)
    }

    pub fn panel(&mut self, ui: &mut Ui, rect: Rect) {
        let look = &theme().look;
        fill(ui, rect, look.corner as u8, PANEL);
        edge(ui, rect, look.corner as u8, LINE);
        let plan = self.view.plan.panel;
        let panel = self.model.session.panel;
        let space = self.model.session.space;
        let report = self
            .updates
            .report
            .as_ref()
            .filter(|_| self.model.show(Panel::Updates));
        let origin = self
            .model
            .show(Panel::Shield)
            .then(|| url::Url::parse(&self.active().url).ok())
            .flatten()
            .filter(crate::model::web_url);
        let host = origin
            .as_ref()
            .and_then(url::Url::host_str)
            .unwrap_or_default();
        let mut state = board::State {
            panel,
            space,
            presentation: self.model.session.presentation,
            pending: self.model.leaving,
            journal: self.model.journal,
            find: self.model.find.state,
            history_days: self.historico.days,
            cookie_discard: self.model.session.cookie_discard,
            cookie_arm: self.model.session.cookie_arm,
            ..Default::default()
        };
        if self.model.show(Panel::Notes) {
            let source = self.note_source.as_ref().filter(|p| p.space == space);
            state.source_space = source.map_or(0, |p| p.space);
            state.source_seconds = board::seconds(source.and_then(|l| l.seconds));
            state.sheet = self.model.sheet();
            state.has_page = (!self.home()).into();
            state.note_same = source.is_some_and(|p| p.url == self.active().url).into();
            if let Some(delay) = self.note_wait() {
                state.waiting = 1;
                ui.ctx().request_repaint_after(delay);
            }
        } else if self.model.show(Panel::Agent) {
            state.active = self.model.active();
            state.grant = self.model.session.grant;
            state.has_page = (!self.home()).into();
            state.selection = (!self.selection.is_empty()).into();
            state.agent_pending = self.model.chat.pending;
            state.agent_notice = self.model.chat.notice;
            state.answer = (!self.answer.is_empty()).into();
        } else if !host.is_empty() {
            state.site = 1;
            state.excepted = self
                .storage
                .profile
                .exceptions
                .iter()
                .any(|s| s == host)
                .into();
            state.blocked = self.active().blocked;
        } else if self.model.show(Panel::Updates) || self.model.show(Panel::Options) {
            state.update = self.updates.input();
            state.update.automatic = (!self.storage.profile.manual_updates).into();
            state.remote = self.updates.github.into();
            state.has_channel = report.is_some_and(|s| !s.source.is_empty()).into();
            state.has_report = report.is_some().into();
            state.search_engine = self.storage.profile.search_engine;
        }
        if panel == Panel::Resources as u32 {
            #[cfg(not(test))]
            let usage = crate::resources::recent();
            #[cfg(test)]
            let usage = crate::resources::Reading {
                sample: board::Usage {
                    processes: 1,
                    ..Default::default()
                },
                ..Default::default()
            };
            state.usage = usage.sample;
            state.baseline = self.board.baseline;
            state.trend = usage.trend;
            state.sweep = self.model.batch.phase;
            self.board
                .resources(&self.model, |id| match self.pages.get(&id) {
                    Some(p) if p.failed => (2, 0),
                    Some(p) if !p.url.is_empty() && p.url != "about:blank" => (1, p.minutes_away()),
                    _ => (0, 0),
                });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(2));
        }
        if self.model.restore_review.as_ref().is_some_and(|preview| {
            !preview.current(&self.model.session, &self.storage.profile.sessions)
        }) {
            self.model.restore_review = None;
            self.pending_delete = None;
        }
        let review = self.model.restore_review.as_ref();
        let preview_id = review.map(|p| p.index);
        let Some(doc) = review.map(|p| p.document.clone()).or_else(|| {
            self.board.document(
                state,
                report.map_or("", |r| r.kind.as_str()),
                report
                    .and_then(|r| r.version.as_deref())
                    .unwrap_or_default(),
            )
        }) else {
            return;
        };
        let head = rect.min + vec2(look.title_x, look.title_y);
        let name = doc.text(doc.head.title);
        let close = doc.text(doc.head.close);
        self.art
            .icon(ui, doc.text(doc.head.icon), head, look.title.size, ACCENT);
        label(
            ui,
            head + vec2(look.title_gap, -look.title_lift),
            Align2::LEFT_CENTER,
            name,
            look.title.size,
            ink(look.title.ink),
        );
        let scope = Id::unique(("panel", panel, space, preview_id));
        let title = Rect::from_min_max(rect.min, pos2(plan.close.x, plan.body.y));
        readout(ui, title, scope.with("title"), || name.into());
        if self.control(
            ui,
            scope.with("close"),
            bounds(plan.close),
            close,
            Close(name),
        ) {
            self.open_panel(Panel::None);
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().scope_id(scope).max_rect(bounds(plan.body)));
        child.spacing_mut().item_spacing = vec2(look.gap_x, look.gap_y);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .animated(false)
            .show(&mut child, |ui| {
                ui.set_min_width(ui.available_width());
                if panel == Panel::Resources as u32 && preview_id.is_none() {
                    let title = if self.model.timing.active.is_some() {
                        "Diagnóstico local · ativo"
                    } else {
                        "Diagnóstico local"
                    };
                    egui::CollapsingHeader::new(title)
                        .id_salt("timing")
                        .show(ui, |ui| {
                            if let Some(report) = self.model.timing.report() {
                                self.document(ui, &report, host);
                            }
                        });
                }
                self.document(ui, &doc, host);
            });
    }

    fn document(&mut self, ui: &mut Ui, doc: &Document, host: &str) {
        let mut rows = doc.rows.as_slice();
        while let Some((item, rest)) = rows.split_first() {
            if item.run != 0 {
                let Some((block, tail)) = rows.split_at_checked(item.run as usize) else {
                    return;
                };
                self.list(ui, doc, doc.rows.len() - rows.len(), block);
                rows = tail;
                continue;
            }
            rows = rest;
            match item.widget {
                12 if item.action == self.model.session.panel => {
                    let tabs = self.model.current().filter_map(|tab| {
                        let page = self.pages.get(&tab.id)?;
                        Some((tab.id, page.label(), page.url.as_str()))
                    });
                    if let Some(items) = self.board.collection(
                        &self.model,
                        &self.storage.profile,
                        &self.search,
                        tabs,
                        &self.historico.entries,
                        &self.storage.profile.permissions,
                    ) {
                        self.document(ui, &items, host);
                    }
                }
                14 => {
                    let title = rich(doc.text(item.label), theme().look.group);
                    let Some((group, rest)) = rows.split_at_checked(item.action as usize) else {
                        return;
                    };
                    rows = rest;
                    egui::CollapsingHeader::new(title).show(ui, |ui| {
                        for child in group {
                            self.paint_widget(ui, child, doc, host);
                        }
                    });
                }
                _ => self.paint_widget(ui, item, doc, host),
            }
        }
    }

    fn primary(&self, ui: &mut Ui, id: Id, text: &str) -> bool {
        let r = row(ui, theme().look.button_height);
        self.control(ui, id, r, text, Primary(None))
    }

    fn entry(&mut self, ui: &mut Ui, item: &Row, doc: &Document) {
        let Some(field) = theme().fields.get(item.style as usize) else {
            return;
        };
        let buf = match item.action {
            1 => &mut self.note,
            2 => &mut self.storage.profile.agent_model,
            3 => &mut self.agent_query,
            4 => &mut self.session_label,
            5 => &mut self.search,
            6 => &mut self.model.find.query,
            _ => return,
        };
        let edit = if field.rows == 1 {
            egui::TextEdit::singleline(buf)
        } else {
            egui::TextEdit::multiline(buf).desired_rows(field.rows as usize)
        };
        let frame = &theme().look.editor;
        let id = Id::unique(doc.text(item.other));
        let input = ui.add(
            edit.id(id)
                .hint_text(doc.text(item.label))
                .char_limit(field.limit as usize)
                .text_color(ink(frame.font.ink))
                .desired_width(ui.available_width() - 2. * frame.padding as f32 - frame.stroke)
                .font(FontId::proportional(frame.font.size))
                .frame(
                    egui::Frame::new()
                        .fill(ink(frame.fill))
                        .corner_radius(frame.radius as u8)
                        .inner_margin(frame.padding as i8)
                        .stroke((frame.stroke, ink(frame.edge))),
                ),
        );
        if item.argument == 0 {
            return;
        }
        if item.argument == self.view.plan.focus {
            self.editor.target = 0;
            input.request_focus();
        }
        if field.change != 0 && input.changed() {
            self.command = Some(Command::Control(field.change, 0));
        } else if field.enter != 0
            && self.navigation.owner == Some(id)
            && let Some((Key::Enter, press)) = self.navigation.press
            && !input.gained_focus()
        {
            let code = if press.shift != 0 {
                field.previous
            } else {
                field.enter
            };
            self.command = Some(Command::Control(code, 0));
            input.request_focus();
        }
    }

    fn source<'a>(
        &'a self,
        action: u32,
        label: &'a str,
        host: &'a str,
    ) -> Option<std::borrow::Cow<'a, str>> {
        let text: &str = match action {
            1 => {
                let link = self
                    .note_source
                    .as_ref()
                    .filter(|p| p.space == self.model.session.space)?;
                if !label.is_empty() {
                    return Some(format!("{}  ·  {label}", link.title).into());
                }
                &link.title
            }
            2 => &self.selection,
            3 => &self.answer,
            4 => &self.updates.report.as_ref()?.source,
            5 => &self.updates.report.as_ref()?.detail,
            6 => host,
            _ => return None,
        };
        Some(text.into())
    }

    fn paint_widget(&mut self, ui: &mut Ui, item: &Row, doc: &Document, host: &str) {
        let text = doc.text(item.label);
        let action = item.action;
        let id = || key(&self.model.session, item);
        let clicked = match item.widget {
            80 | 81 => {
                let Some(preview) = &self.model.restore_review else {
                    return;
                };
                if item.widget == 80 {
                    let title: String = self.storage.profile.sessions[preview.index]
                        .label
                        .chars()
                        .take(96)
                        .collect();
                    ui.label(egui::RichText::new(title).color(FG).strong());
                    return;
                }
                let Some((title, location)) = preview.caption(item.argument) else {
                    return;
                };
                let mut checked = item.style != 0;
                let response = ui
                    .push_id(("saved-page", item.argument), |ui| {
                        ui.checkbox(&mut checked, format!("{text} · {title}"))
                    })
                    .inner;
                described(&response, location.as_str());
                self.navigation
                    .activated(ui, &response.on_hover_text(location.as_str()))
            }
            82 => {
                ui.horizontal(|ui| {
                    for (code, name) in [(action, text), (item.argument, doc.text(item.other))] {
                        let hit = ui.add_enabled(code != 0, egui::Button::new(name));
                        if self.navigation.activated(ui, &hit) {
                            self.command = self.review_action(code, 0);
                            ui.ctx().request_repaint();
                        }
                    }
                });
                return;
            }
            1 => return caption(ui, text),
            2 => return prose(ui, text),
            8 if matches!(item.style, 1 | 2) => {
                if let Some(value) = self.source(action, text, host) {
                    let paint = if item.style == 1 { caption } else { prose };
                    paint(ui, &value);
                }
                return;
            }
            3 => {
                let rect = row(ui, item.height);
                let look = &theme().look;
                let icon = doc.text(item.icon);
                let choice = match item.style {
                    1 => Choice(icon, look.selected, Some(true)),
                    2 => Choice(icon, look.choice, Some(false)),
                    _ => Choice(icon, look.choice, None),
                };
                self.control(ui, id(), rect, text, choice)
            }
            4 => {
                ui.add_enabled_ui(action != 0, |ui| self.primary(ui, id(), text))
                    .inner
            }
            5 => return split(ui),
            6 => return ui.add_space(item.height),
            7 => return self.entry(ui, item, doc),
            8 if item.style == 3 => {
                if let Some((before, found, after)) = self.model.find.preview() {
                    let mut job = egui::text::LayoutJob::default();
                    let font = FontId::proportional(theme().look.body.size);
                    for (part, color) in [(before, FG), (found, ACCENT), (after, FG)] {
                        job.append(part, 0., egui::TextFormat::simple(font.clone(), color));
                    }
                    ui.add(egui::Label::new(job).wrap());
                }
                return;
            }
            9 => {
                if let Some(font) = theme().headings.get(item.style as usize) {
                    let rect = row(ui, item.height);
                    heading(ui, rect, id(), text, *font);
                }
                return;
            }
            10 | 11 => {
                ui.scope_builder(UiBuilder::new().scope_id(id()), |ui| {
                    let hit = if item.widget == 10 {
                        ui.button(text)
                    } else {
                        let mut checked = item.style != 0;
                        ui.checkbox(&mut checked, text)
                    };
                    self.navigation.activated(ui, &hit)
                })
                .inner
            }
            13 => return meter_pair(ui, item, doc),
            16 => {
                let Some(note) = self.note(action) else {
                    return;
                };
                let id = id();
                let plan = self.view.plan.panel.item;
                let (title, close) = columns(row(ui, plan.height), plan);
                let name = board::note_page(note).map_or(text, |p| &p.title);
                heading(ui, title, id, name, theme().look.note);
                let tip = doc.text(item.other);
                if self.control(ui, id.with(1), close, tip, Close(&note.text)) {
                    self.activate(item, 1);
                }
                if self.armed_index() == Some(action) {
                    let rect = row(ui, theme().look.button_height);
                    self.confirm(ui, id, rect, item);
                }
                if let Some(note) = self.note(action) {
                    prose(ui, &note.text);
                }
                return;
            }
            19 => self
                .model
                .review(action)
                .is_some_and(|hold| self.primary(ui, id().with(hold.ticket), text)),
            20 => {
                let Some(note) = self.note(action) else {
                    return;
                };
                let id = id();
                let link = doc.text(item.icon);
                let linked = !link.is_empty() && board::note_page(note).is_some();
                let (edit, follow) = ui
                    .scope_builder(UiBuilder::new().scope_id(id), |ui| {
                        ui.horizontal(|ui| {
                            let edit = ui.button(text);
                            if ui.is_rect_visible(edit.rect) {
                                described(&edit, &note.text);
                            }
                            let edit = self.navigation.activated(ui, &edit);
                            let follow = linked && {
                                let r = row(ui, item.height);
                                let follow = Choice("link", theme().look.selected, None);
                                self.control(ui, id.with(1), r, link, follow)
                            };
                            (edit, follow)
                        })
                        .inner
                    })
                    .inner;
                split(ui);
                if follow {
                    self.activate(item, 1);
                }
                edit
            }
            _ => return,
        };
        if clicked {
            self.activate(item, 0);
            ui.ctx().request_repaint();
        }
    }

    fn note(&self, index: u32) -> Option<&crate::store::Note> {
        self.storage
            .profile
            .notes
            .get(index as usize)
            .filter(|n| n.space == self.model.session.space)
    }

    pub(crate) fn armed_index(&self) -> Option<u32> {
        let t = self.pending_delete?;
        let state = &self.model.session;
        (t.panel == state.panel && t.space == state.space).then_some(t.index as u32)
    }

    fn confirm(&mut self, ui: &Ui, id: Id, rect: Rect, item: &Row) {
        let skin = theme();
        let Some(button) = skin.buttons.iter().find(|b| b.slot == 2) else {
            return;
        };
        let id = id.with(button.column);
        if self.control(ui, id, rect, skin.label(button), Primary(None)) {
            self.activate(item, button.slot);
        }
    }

    fn list(&mut self, ui: &mut Ui, doc: &Document, start: usize, rows: &[Row]) {
        let state = &self.model.session;
        let skin = theme();
        let y = ui.available_rect_before_wrap().top();
        let clip = ui.clip_rect();
        // Only an unmodified Tab can enter a block below the clip, and
        // only Shift+Tab can enter one above it. Leave the event in egui.
        let event = self.navigation.press;
        let tab = matches!(event, Some((Key::Tab, k)) if (k.shift != 0) == (clip.bottom() > y));
        let movement = event.filter(|(_, k)| k.shift == 0 && (6..=13).contains(&k.code));
        let view = board::Viewport {
            panel: state.panel,
            width: if clip.is_positive() {
                ui.available_width()
            } else {
                0.
            },
            top: clip.top() - y,
            bottom: clip.bottom() - y,
            key: tab.into(),
            gap: ui.spacing().item_spacing.y,
            button: skin.look.button_height,
            pending: self.armed_index().map_or(0, |i| u64::from(i) + 1),
            ..Default::default()
        };
        let plan = doc.list_plan(start, rows, view, |last, view| {
            // Search only registered rows. The native owner of an editor
            // never matches one of these IDs.
            let (Some((_, press)), Some(owner)) = (movement, self.navigation.owner) else {
                return;
            };
            for (i, _) in last.positions(rows) {
                let id = key(state, &rows[i]);
                for button in &skin.buttons {
                    if ui.scope_id().with(child(id, button.column)) == owner {
                        view.current = i as u64 + 1;
                        view.column = button.column;
                        view.key = press.code;
                        return;
                    }
                }
            }
        });
        let origin = row(ui, plan.extent).min.to_vec2();
        if plan.focus != 0
            && let Some((pressed, _)) = movement
        {
            let id = key(state, &rows[plan.focus as usize - 1]);
            let target = ui.scope_id().with(child(id, plan.column));
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, pressed));
            self.navigation.press = None;
            ui.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                m.request_focus(target);
            });
            ui.scroll_to_rect(bounds(plan.reveal).translate(origin), None);
        }
        let cells = [plan.main, plan.side, plan.restore, plan.review].map(bounds);
        for (i, top) in plan.positions(rows) {
            let offset = origin + vec2(0., top);
            let item = &rows[i];
            let id = key(&self.model.session, item);
            if let Some(slot) = self.fixed_row(ui, offset, doc, item, id, &cells) {
                self.activate(item, slot);
                ui.ctx().request_repaint();
            }
            if plan.pending == i as u64 + 1 && self.armed_index() == Some(item.action) {
                self.confirm(ui, id, bounds(plan.confirm).translate(offset), item);
            }
        }
    }

    fn fixed_row(
        &self,
        ui: &Ui,
        offset: egui::Vec2,
        doc: &Document,
        item: &Row,
        id: Id,
        cells: &[Rect; 4],
    ) -> Option<u32> {
        // A global search contains its own measured section headings. The
        // adjacent focus stops already skip them, even over empty groups.
        if item.widget == 1 || item.widget == 18 {
            let rect = cells[0].with_max_y(item.height).translate(offset);
            if item.widget == 1 {
                let group = ui.scope_id().with(("catalog-title", item.style));
                heading(ui, rect, group, doc.text(item.label), theme().look.group);
                return None;
            }
            let name = self.row_text(item, doc)?;
            let face = Choice(doc.text(item.icon), theme().look.choice, None);
            let toggled = self.control(ui, id, rect, name.as_ref(), face);
            // A permission row (style 13) keeps its revoke tool in the
            // reserved side column; the row's own activation is the toggle.
            if item.style == 13 {
                let tip = doc.text(item.other);
                let revoked = !tip.is_empty()
                    && self.control(
                        ui,
                        id.with(1),
                        cells[1].translate(offset),
                        tip,
                        Close(name.as_ref()),
                    );
                return revoked.then_some(1).or(toggled.then_some(0));
            }
            // A bookmark row in the Bookmarks panel carries its removal
            // tool the same way; the follow route stays on the row itself.
            if item.style == 4 && self.model.session.panel == Panel::Bookmarks as u32 {
                let tip = doc.text(item.other);
                let removed = !tip.is_empty()
                    && self.control(
                        ui,
                        id.with(1),
                        cells[1].translate(offset),
                        tip,
                        Close(name.as_ref()),
                    );
                return removed.then_some(1).or(toggled.then_some(0));
            }
            return toggled.then_some(0);
        }
        if item.widget == 15 {
            let left = cells[0].translate(offset);
            let right = cells[1].translate(offset);
            let page = self.pages.get(&item.action)?.label();
            let title = doc.text(item.label);
            let r = left.union(right);
            let available = item.style != 0;
            if ui.is_rect_visible(r) {
                let look = &theme().look;
                line(ui, left, page, look.body.size, ink(look.body.ink));
                let font = if available {
                    look.available
                } else {
                    look.status
                };
                label(
                    ui,
                    pos2(right.right() - look.gap_x, right.center().y),
                    Align2::RIGHT_CENTER,
                    title,
                    font.size,
                    ink(font.ink),
                );
            }
            if !available {
                readout(ui, r, id, || format!("{page}  ·  {title}"));
                return None;
            }
            return self
                .control(ui, id, right, title, Reading(page))
                .then_some(0);
        }
        let text = self.row_text(item, doc)?;
        let text = text.as_ref();
        let skin = theme();
        let mut clicked = None;
        for (button, cell) in skin.buttons.iter().zip(cells) {
            // Extra session controls are present only on two-line rows.
            if cell.width() <= 0. || cell.bottom() > item.height {
                continue;
            }
            let rect = cell.translate(offset);
            let (name, face) = match button.kind {
                10 => (doc.text(item.other), Close(text)),
                11 => (text, Choice(doc.text(item.icon), skin.look.choice, None)),
                17 => (skin.label(button), Primary(Some((item.action, text)))),
                _ => continue,
            };
            if self.control(ui, child(id, button.column), rect, name, face) {
                clicked = Some(button.slot);
            }
        }
        clicked
    }

    fn row_text<'a>(&'a self, item: &Row, doc: &Document) -> Option<std::borrow::Cow<'a, str>> {
        let i = item.action as usize;
        let space = self.model.session.space;
        let profile = &self.storage.profile;
        let saved = || profile.sessions.get(i).filter(|s| s.space == space);
        let text: &str = match (item.widget, item.style) {
            (17, _) => return Some(format!("{}{}", saved()?.label, doc.text(item.label)).into()),
            (19, _) => {
                let link = self.closed.get(&item.action).filter(|p| p.space == space)?;
                if link.title.is_empty() {
                    &link.url
                } else {
                    &link.title
                }
            }
            (18, 9) => self.pages.get(&item.action)?.label(),
            (18, 0 | 1) => &self.note(item.action)?.text,
            (18, 4) => &profile.favorites.get(i).filter(|p| p.space == space)?.title,
            (18, 5) => &saved()?.label,
            (18, 12) => {
                let visit = self.historico.entries.get(i).filter(|e| e.space == space)?;
                return Some(if visit.title.is_empty() {
                    Cow::Borrowed(visit.url.as_str())
                } else {
                    Cow::Borrowed(visit.title.as_str())
                });
            }
            (18, 13) => {
                // Decisões de permissão são globais por origem; o texto
                // carrega recurso, origem e estado para a janela estreita
                // truncar como nas outras listas.
                let rule = profile.permissions.get(i)?;
                return Some(Cow::Owned(permission_text(rule)));
            }
            _ => return None,
        };
        Some(text.into())
    }

    fn activate(&mut self, item: &Row, slot: u32) {
        let state = &self.model.session;
        let route = match item.widget {
            3 | 4 | 10 | 11 if slot == 0 => visual::Route {
                code: item.action,
                arg: item.argument,
            },
            _ => board::route(state, item, slot, &mut self.pending_delete),
        };
        let id = route.arg;
        let index = id as usize;
        let command = match route.code {
            43 => self.note(id).map(|_| Command::Control(43, id)),
            101 => self
                .note(id)
                .and_then(board::note_page)
                .cloned()
                .map(Command::Follow),
            102 => self
                .storage
                .profile
                .favorites
                .get(index)
                .filter(|p| p.space == state.space)
                .cloned()
                .map(Command::Follow),
            104 => self
                .historico
                .entries
                .get(index)
                .filter(|e| e.space == state.space)
                .map(|e| {
                    Command::Follow(crate::store::Link {
                        title: e.title.clone(),
                        url: e.url.clone(),
                        space: e.space,
                        scroll: 0,
                        seconds: None,
                        video: None,
                    })
                }),
            103 => Some(Command::Restore(index, None)),
            op::RECOVER | op::FORGET => Some(Command::Act(Action(route.code, id))),
            106 | 107 | 220 if slot == 2 => Some(Command::Control(route.code, id)),
            108 | 130..=132 | 140..=143 | 160..=166 => Some(Command::Control(route.code, id)),
            211 => Some(Command::Control(route.code, id)),
            180..=182 => Some(Command::Control(route.code, id)),
            190..=191 => Some(Command::Control(route.code, id)),
            109 | 110 => self
                .model
                .review(id)
                .map(|hold| Command::Inspect(route.code, id, hold.ticket)),
            150 | 151 if state.panel == Panel::Resources as u32 => {
                self.board.mark_reading(route.code == 150);
                return;
            }
            _ => self.route(route, egui::Pos2::ZERO),
        };
        if command.is_some() {
            self.command = command;
        }
    }
}

fn permission_text(rule: &crate::store::PermissionRule) -> String {
    let feature = match rule.feature {
        1 => "Câmera",
        2 => "Microfone",
        3 => "Notificações",
        4 => "Geolocalização",
        _ => "Recurso desconhecido",
    };
    let state = match rule.state {
        1 => "permitido",
        2 => "negado",
        _ => "sem decisão",
    };
    format!("{feature}  ·  {state}  ·  {}", rule.origin)
}

#[cfg(test)]
#[test]
fn numeric_search_key_preserves_source_and_space_at_full_width() {
    let mut state = Session {
        panel: 9,
        space: 1,
        ..Default::default()
    };
    let mut row = Row {
        widget: 18,
        action: u32::MAX,
        style: 9,
        ..Default::default()
    };
    let tab = key(&state, &row);
    row.run = 127;
    row.icon.start = 15;
    row.height = 42.;
    assert_eq!(tab, key(&state, &row));
    row.style = 4;
    assert_ne!(tab, key(&state, &row));
    row.style = 9;
    state.space = 2;
    assert_ne!(tab, key(&state, &row));
}
