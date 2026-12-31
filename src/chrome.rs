//! Native adapter for the ordered Blood display list. Widgets keep their egui
//! IDs across scene rebuilds, including while the IME owns composition.
use crate::{
    art::*,
    model::{
        Action, Panel, SPACES, op,
        visual::{self, Gesture, KeyPress, Node, Route, Scene},
    },
    ui::{Command, Interface},
};
use egui::{
    Align2, CursorIcon, Event, FontId, Id, Key, Pos2, Response, Role, Sense, TextEdit, Ui,
    WidgetInfo, accesskit, vec2,
};
use std::{collections::HashMap, ops::Range, time::Duration};

// The native owner is stable. Only hits and named keys from this pass cross
// the ABI, never TextEdit contents, composition strings or a second hit map.
#[derive(Default)]
pub(crate) struct Navigation {
    visible: bool,
    composing: bool, // A nonempty preedit follows the same owner across passes.
    ime: bool,       // Any IME event also protects the current pass, including Commit.
    pub(crate) owner: Option<Id>,
    current: u64,
    tab: u32,
    events: Vec<Gesture>,
    // Only an explicit Click can activate an unfocused panel control.
    requests: HashMap<accesskit::NodeId, bool>,
    pub(crate) press: Option<(Key, KeyPress)>,
}

// The first eleven codes are also understood by the scene. Page keys
// belong to virtual panel lists. Other keys stay with the native editor.
fn navigation_key(key: Key) -> u32 {
    match key {
        Key::Tab => 1,
        Key::Enter => 2,
        Key::Space => 3,
        Key::Delete => 4,
        Key::F10 => 5,
        Key::ArrowUp => 6,
        Key::ArrowDown => 7,
        Key::Home => 8,
        Key::End => 9,
        Key::ArrowLeft => 10,
        Key::ArrowRight => 11,
        Key::PageUp => 12,
        Key::PageDown => 13,
        _ => 0,
    }
}

impl Navigation {
    pub(crate) fn read(&mut self, ui: &Ui) {
        let owner = ui.memory(|m| m.focused());
        if self.owner != owner {
            self.composing = false;
            self.tab = 0;
            self.owner = owner;
        }
        // Zero starts traversal. An unmatched native owner belongs to a panel.
        self.current = if owner.is_some() { u64::MAX } else { 0 };
        self.events.clear();
        self.requests.clear();
        self.ime = self.composing;
        ui.input(|input| {
            let mut first = None;
            for event in &input.events {
                match event {
                    Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } => {
                        let press = KeyPress {
                            code: navigation_key(*key),
                            modified: (modifiers.any() && !modifiers.shift_only()).into(),
                            shift: modifiers.shift.into(),
                            repeated: (*repeat).into(),
                            blurred: (!input.focused).into(),
                            ..Default::default()
                        };
                        // A character before Enter still occupies the first press.
                        if first.is_none() && press.modified == 0 {
                            first = Some((*key, press));
                        }
                        if (1..=11).contains(&press.code) {
                            self.events.push(Gesture {
                                key: press,
                                ..Default::default()
                            });
                        }
                    }
                    Event::Ime(event) => {
                        self.ime = true;
                        match event {
                            egui::ImeEvent::Preedit { text, .. } => {
                                self.composing = !text.is_empty()
                            }
                            egui::ImeEvent::DeleteSurrounding { .. } => {}
                            _ => self.composing = false,
                        }
                    }
                    Event::AccessKitActionRequest(request) => match request.action {
                        accesskit::Action::Focus => self.visible = true,
                        accesskit::Action::Click
                        | accesskit::Action::ShowContextMenu
                        | accesskit::Action::CustomAction => {
                            *self.requests.entry(request.target_node).or_default() |=
                                request.action == accesskit::Action::Click;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            self.press = first.filter(|(_, k)| k.code != 0 && input.focused && !self.ime);
            self.visible &= input.focused && !input.pointer.any_pressed();
            self.composing &= input.focused;
        });
    }

    pub(crate) fn activated(&self, ui: &Ui, hit: &Response) -> bool {
        let focused = hit.has_focus();
        let gained = hit.gained_focus();
        if focused {
            focus_ring(ui, hit.rect, visual::nevoa().focus.radius as u8);
        }
        if gained {
            hit.scroll_to_me(None);
        }
        if !hit.enabled() || !hit.clicked() {
            return false;
        }
        // A buffered Enter must never click the destination of a focus move.
        hit.clicked_by(egui::PointerButton::Primary)
            || self.requests.get(&hit.id.accesskit_id()) == Some(&true)
            || (self.owner == Some(hit.id)
                && focused
                && !gained
                && matches!(self.press, Some((Key::Enter | Key::Space, key))
                    if key.shift == 0 && key.repeated == 0))
    }

    pub(crate) fn focused_tab(&self) -> u32 {
        if self.visible { self.tab } else { 0 }
    }

    fn observe(&mut self, id: Id, at: u64, node: &Node) {
        if self.owner == Some(id) {
            self.current = at;
            self.tab = node.owner;
        }
    }
}

fn control_id(ui: &Ui, scene: &Scene, node: &Node) -> Id {
    let key = scene.text(node.key);
    if node.role == 4 {
        Id::unique(key)
    } else if node.owner != 0 {
        ui.scope_id().with((key, node.owner))
    } else {
        ui.scope_id().with(key)
    }
}

impl Interface {
    pub(crate) fn paint_scene(&mut self, ui: &mut Ui) {
        let batch = self.view.scene.batch;
        // egui begins native Tab traversal as soon as widgets register. Defer
        // it only for the shell; an open panel keeps its native focus chain.
        let nav = &self.navigation;
        let keys = nav.events.len();
        if nav
            .events
            .iter()
            .any(|e| e.key.code == 1 && (batch.capture_tab != 0 || nav.ime || e.key.blurred != 0))
        {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        if self.view.plan.shell.panel != 0 {
            self.draw_scene(ui, 0..batch.toolbar_end);
            self.panel(ui, bounds(self.view.plan.panel.bounds));
            self.draw_scene(ui, batch.toolbar_end..batch.count);
        } else {
            self.draw_scene(ui, 0..batch.count);
        }

        let nav = &mut self.navigation;
        // Painting only appends hits. A panel owns its keys even in a pass
        // that also contains an explicit click on the toolbar or a tab.
        let start = if nav.current == u64::MAX { keys } else { 0 };
        if start == nav.events.len() {
            return;
        }
        let blank = start < keys && self.home_query.trim().is_empty();
        for event in &mut nav.events[start..keys] {
            event.key.ime = nav.ime.into();
            event.blank = blank.into();
        }
        let scene = &mut self.view.scene;
        let result = scene.interact(&self.view.plan, nav.current, &nav.events[start..]);
        nav.visible |= result.keyboard != 0;
        let target = if result.tab != 0 {
            self.view
                .tab_id(&self.model, result.tab)
                .map(|id| (ui.scope_id().with(("tab", id)), id))
        } else if result.focus != 0 {
            scene
                .nodes(result.focus - 1..result.focus)
                .first()
                .map(|node| (control_id(ui, scene, node), node.owner))
        } else {
            None
        };
        if result.tab != 0 && target.is_some() && result.first != self.rail_start as u64 {
            self.rail_start = result.first as usize;
            // Expose the newly focused node in this very AccessKit update.
            ui.ctx().request_discard("reveal focused tab");
        }
        if result.stop != 0 || result.release != 0 {
            ui.memory_mut(|m| {
                if result.stop != 0 {
                    m.move_focus(egui::FocusDirection::None);
                }
                if let Some((id, tab)) = target {
                    nav.owner = Some(id);
                    nav.tab = tab;
                    m.request_focus(id);
                } else if result.release != 0
                    && let Some(owner) = nav.owner
                {
                    m.surrender_focus(owner);
                }
            });
            if result.release != 0 {
                self.editor.address = 0;
            }
            ui.ctx().request_repaint();
        }
        if result.route.code != 0
            && let Some(command) = self.route(result.route, egui::pos2(result.x, result.y))
        {
            self.command = Some(command);
        }
        self.paint_ask(ui);
    }

    fn paint_ask(&mut self, ui: &mut Ui) {
        let Some(ask) = self.ask.as_mut() else {
            return;
        };
        let origin = ask.origin.clone();
        let kind = ask.kind;
        let message = ask.message.clone();
        let mut prompt = ask.prompt.clone();
        let mut answer = None;
        egui::Modal::new(egui::Id::new("walden-page-ask")).show(ui.ctx(), |ui| {
            ui.set_max_width(420.0);
            ui.label(match kind {
                0 => "Escolha de arquivo",
                1 => "Aviso da página",
                2 => "Confirmação da página",
                _ => "Pergunta da página",
            });
            ui.label(format!("Origem: {origin}"));
            if kind == 0 {
                ui.label("A página só recebe o arquivo depois que você permitir.");
            } else if !message.is_empty() {
                ui.label(&message);
            }
            if kind == 3 {
                ui.text_edit_singleline(&mut prompt);
            }
            ui.horizontal(|ui| {
                if kind == 0 {
                    if ui.button("Permitir").clicked() {
                        answer = Some(1);
                    }
                    if ui.button("Negar").clicked() {
                        answer = Some(2);
                    }
                } else if kind == 1 {
                    if ui.button("OK").clicked() {
                        answer = Some(1);
                    }
                } else {
                    if ui.button("OK").clicked() {
                        answer = Some(1);
                    }
                    if ui.button("Cancelar").clicked() {
                        answer = Some(2);
                    }
                }
            });
        });
        if let Some(view) = self.ask.as_mut() {
            view.prompt = prompt;
        }
        if let Some(choice) = answer {
            self.command = Some(Command::Ask(choice));
        }
    }
}

fn semantics(response: &Response, node: &Node, scene: &Scene, title: &str) {
    let enabled = response.enabled() && node.enabled != 0;
    let active = node.active != 0;
    response.widget_info(|| match node.role {
        2 => WidgetInfo::selected(Role::Button, enabled, active, title),
        3 => WidgetInfo::labeled(Role::Tab, enabled, title),
        _ => {
            let name = scene.text(node.name);
            let caption = if name.is_empty() { title } else { name };
            WidgetInfo::labeled(Role::Button, enabled, caption)
        }
    });
    if node.role == 3 {
        response.ctx.accesskit_node_builder(response.id, |builder| {
            builder.set_selected(active);
            if !enabled {
                return;
            }
            builder.add_action(accesskit::Action::ShowContextMenu);
            let detail = scene.text(node.name);
            if node.pinned != 0 {
                builder.set_description(detail);
            } else {
                builder.add_action(accesskit::Action::CustomAction);
                builder.push_custom_action(accesskit::CustomAction {
                    id: 2,
                    description: detail.into(),
                });
            }
        });
    }
}

// Ignore egui's synthetic primary click for Space/Enter: those are named
// keys in the batch. AccessKit clicks are explicit, even on an unfocused tab.
fn pointer_action(hit: &Response, tab: bool, nav: &Navigation) -> Option<Gesture> {
    let mut gesture = Gesture {
        select: hit.clicked_by(egui::PointerButton::Primary).into(),
        menu: (tab && hit.secondary_clicked()).into(),
        close: (tab && hit.middle_clicked()).into(),
        ..Default::default()
    };
    if !nav.requests.is_empty()
        && (tab || hit.clicked())
        && nav.requests.contains_key(&hit.id.accesskit_id())
    {
        hit.ctx.input_mut(|i| {
            i.consume_accesskit_action_requests(hit.id, |request| {
                match (&request.action, &request.data) {
                    (accesskit::Action::Click, _) => gesture.select = 1,
                    (accesskit::Action::ShowContextMenu, _) if tab => gesture.menu = 1,
                    (
                        accesskit::Action::CustomAction,
                        Some(accesskit::ActionData::CustomAction(2)),
                    ) if tab => gesture.close = 1,
                    _ => return false,
                }
                true
            })
        });
    }
    if (gesture.select | gesture.close | gesture.menu) == 0 {
        return None;
    }
    if gesture.menu != 0 {
        let pos = hit
            .interact_pointer_pos()
            .unwrap_or_else(|| hit.rect.center());
        gesture.x = pos.x;
        gesture.y = pos.y;
    }
    Some(gesture)
}

fn editor(
    ui: &mut Ui,
    node: &Node,
    scene: &Scene,
    value: &mut String,
    frame: visual::Bounds,
    request: &mut u32,
    navigation: &Navigation,
) -> Response {
    let id = control_id(ui, scene, node);
    let rect = bounds(node.bounds);
    let frame = bounds(frame);
    let edit = TextEdit::singleline(&mut *value)
        .id(id)
        .font(FontId::proportional(node.size))
        .desired_width(rect.width())
        .text_color(ink(node.ink))
        .frame(egui::Frame::NONE)
        .char_limit(8192)
        .hint_text(scene.text(node.label))
        // A confirmed submission from Blood releases the native editor.
        .return_key(None);
    let home = node.kind == 16;
    let response = ui.place(rect, edit).accessible_name(scene.text(node.name));
    if (node.active != 0 && ui.input(|i| i.focused))
        || (home
            && ui.input(|i| {
                i.pointer.primary_clicked()
                    && i.pointer.interact_pos().is_some_and(|p| frame.contains(p))
            }))
    {
        response.request_focus();
        *request = 0;
        if !home && let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
            use egui::text::{CCursor, CCursorRange};
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(value.chars().count()),
            )));
            TextEdit::store_state(ui.ctx(), id, state);
        }
    }
    if navigation.visible && response.has_focus() {
        focus_ring(ui, frame, node.radius as u8);
    }
    response
}

impl Interface {
    fn draw_scene(&mut self, ui: &mut Ui, range: Range<u64>) {
        let start = range.start + 1;
        let scene = &self.view.scene;
        let theme = visual::nevoa();
        let space = SPACES
            .get(self.model.session.space.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or_default();
        for (at, node) in (start..).zip(scene.nodes(range)) {
            if matches!(node.kind, 15 | 16) {
                let plan = &self.view.plan;
                let (value, frame) = if node.kind == 15 {
                    (&mut self.address, plan.toolbar.address)
                } else {
                    (&mut self.home_query, plan.home.search)
                };
                let edit = editor(
                    ui,
                    node,
                    scene,
                    value,
                    frame,
                    &mut self.editor.target,
                    &self.navigation,
                );
                self.navigation.observe(edit.id, at, node);
                if node.kind == 15 && node.active == 0 && edit.lost_focus() {
                    self.editor.address = 0;
                }
                continue;
            }
            let r = bounds(node.bounds);
            let color = ink(node.ink);
            let radius = node.radius as u8;
            let title = match node.source {
                1 => self.pages.get(&node.route.arg).map_or("", |p| p.label()),
                2 => self.pages[&self.model.active()].url.as_str(),
                3 => space,
                4 => &space[..space.chars().next().map_or(0, char::len_utf8)],
                5 => self.message.as_ref().map_or("", |m| m.0.as_str()),
                _ => scene.text(node.label),
            };
            let hit = if matches!(node.kind, 10..=13 | 17) {
                let id = control_id(ui, scene, node);
                self.navigation.observe(id, at, node);
                let (sense, cursor) = match (node.enabled, node.role) {
                    (0, _) => (Sense::hover(), None),
                    (_, 5) => (Sense::click(), Some(CursorIcon::Text)),
                    _ => (Sense::click(), Some(CursorIcon::PointingHand)),
                };
                let mut hit = ui.interact(r, id, sense);
                if let Some(cursor) = cursor {
                    hit = hit.on_hover_cursor(cursor);
                }
                let background = if hit.hovered() { node.hover } else { node.fill };
                if background != 0 {
                    fill(ui, r, radius, ink(background));
                }
                Some(hit)
            } else {
                None
            };

            match node.kind {
                1 => {
                    fill(ui, r, radius, color);
                    if node.stroke != 0 {
                        edge(ui, r, radius, ink(node.stroke));
                    }
                }
                2 => {
                    ui.painter().circle_filled(r.min, node.size, color);
                }
                3 => line(ui, r, title, node.size, color),
                4 => label(ui, r.min, Align2::LEFT_CENTER, title, node.size, color),
                5 | 17 => label(
                    ui,
                    r.center(),
                    Align2::CENTER_CENTER,
                    title,
                    node.size,
                    color,
                ),
                6 | 10 => self
                    .art
                    .icon(ui, scene.text(node.icon), r.center(), node.size, color),
                7 => self.art.wordmark(ui, r.min, node.size, title, color),
                8 => self.art.backdrop(ui, r, radius),
                11 => self
                    .art
                    .row_content(ui, r, scene.text(node.icon), title, color, theme),
                14 => {
                    let hit = ui
                        .interact(r, control_id(ui, scene, node), Sense::CLICK | Sense::DRAG)
                        .on_hover_cursor(CursorIcon::ResizeHorizontal);
                    let dragging = hit.dragged();
                    if hit.hovered() || dragging {
                        let inset = vec2(theme.grip_inset_x, theme.grip_inset_y);
                        fill(ui, r.shrink2(inset), radius, color);
                    }
                    let drag = hit.interact_pointer_pos().filter(|_| dragging);
                    let double_click = hit.double_clicked();
                    if drag.is_some() || double_click {
                        self.navigation.events.push(Gesture {
                            node: at,
                            dragging: drag.is_some().into(),
                            x: drag.map_or(0., |p| p.x),
                            double_click: double_click.into(),
                            ..Default::default()
                        });
                    }
                }
                18 => {
                    if let Some(image) = self
                        .pages
                        .get(&node.route.arg)
                        .and_then(|p| p.icon.as_ref())
                    {
                        ui.painter()
                            .image(image.id(), r, area(0., 0., 1., 1.), color);
                    }
                }
                19 => {
                    let phase = ui.input(|i| i.time) as f32 * theme.loading_rate;
                    let dx = node.size * (phase.sin() * 0.5 + 0.5);
                    fill(ui, r.translate(vec2(dx, 0.)), radius, color);
                    ui.ctx()
                        .request_repaint_after(Duration::from_millis(theme.loading_ms.into()));
                }
                _ => {}
            }
            if let Some(mut hit) = hit {
                semantics(&hit, node, scene, title);
                if node.enabled == 0 {
                    continue;
                }
                if self.navigation.visible && hit.has_focus() {
                    focus_ring(ui, r, theme.focus.radius as u8);
                }
                if node.role == 3 {
                    // The tab label is already its accessible name. Reserve
                    // its description for the pinned status.
                    hit = hit.on_hover_ui(|ui| {
                        ui.label(title);
                    });
                } else if node.kind != 17 && !title.is_empty() {
                    hit = hit.on_hover_text(title);
                }
                if let Some(mut gesture) = pointer_action(&hit, node.role == 3, &self.navigation) {
                    gesture.node = at;
                    self.navigation.events.push(gesture);
                }
            }
        }
    }

    pub(crate) fn route(&mut self, route: Route, pos: Pos2) -> Option<Command> {
        let id = route.arg;
        Some(match route.code {
            // Only these route families share the session wire format.
            // Domain validation and the close/sleep guards still run downstream.
            op::NEW..=op::PRESENT | op::SLEEP | 51..=59 => Command::Act(Action(route.code, id)),
            21 => {
                self.begin_address();
                return None;
            }
            22 => Command::Go(self.home_query.clone()),
            23 => Command::Go(self.address.clone()),
            24 => Command::TabMenu(id, pos),
            26 | 27 => {
                self.editor = if route.code == 26 {
                    visual::Editor::HOME
                } else {
                    Default::default()
                };
                return None;
            }
            28 => Command::Act(Action(op::RECOVER, 0)),
            34 => Command::Open(match id {
                1 => crate::network::ORBIT.into(),
                2 => crate::network::SATURN.into(),
                _ => return None,
            }),
            36 => {
                self.updates.confirm = id == 0;
                return None;
            }
            60..=63 => Command::Inspect(route.code, id, self.model.batch.series),
            80..=88 => return self.review_action(route.code, id),
            90 | 91 => Command::Inspect(route.code, 0, self.model.leaving.series),
            19 | 20 | 29 | 31 | 35 | 37..=42 | 44..=48 | 93..=95 => {
                Command::Control(route.code, id)
            }
            111..=116 if self.model.show(Panel::InPage) => Command::Control(route.code, 0),
            121 if self.model.show(Panel::InPage) => {
                self.editor = visual::Editor::SEARCH;
                return None;
            }
            _ => return None,
        })
    }
}
