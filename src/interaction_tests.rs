use crate::{
    model::{Action, Panel, destination},
    store::Storage,
    ui::{Command, Interface},
};
use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput, pos2, vec2};

struct Harness {
    context: Context,
    ui: Interface,
    width: f32,
    frame: u32,
    labels: std::collections::HashMap<String, egui::Pos2>,
}

impl Harness {
    fn new() -> Self {
        let context = Context::default();
        let ui = Interface::new(&context, Storage::open(None));
        let mut result = Self {
            context,
            ui,
            width: 1220.,
            frame: 0,
            labels: Default::default(),
        };
        result.pass(vec![]);
        result.pass(vec![]);
        result
    }
    fn pass(&mut self, events: Vec<Event>) {
        self.frame += 1;
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0., 0.),
                vec2(self.width, 754.),
            )),
            time: Some(self.frame as f64 / 30.),
            events,
            focused: true,
            ..Default::default()
        };
        let mut output = self.context.run_ui(input, |root| {
            self.ui.paint(root);
        });
        // This headless renderer only exercises layout and input.
        self.labels.clear();
        for shape in &output.shapes {
            if let egui::Shape::Text(text) = &shape.shape {
                self.labels.insert(
                    text.galley.text().to_string(),
                    text.visual_bounding_rect().center(),
                );
            }
        }
        output.textures_delta.clear();
    }
    fn by_label(&mut self, label: &str) -> Option<Command> {
        self.pass(vec![]);
        let at = self
            .labels
            .get(label)
            .unwrap_or_else(|| panic!("Botão ausente: {label}"));
        self.click(at.x, at.y)
    }
    fn click(&mut self, x: f32, y: f32) -> Option<Command> {
        let pos = pos2(x, y);
        self.pass(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.pass(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            }]);
        }
        self.ui.command.take()
    }
    fn enter(&mut self) -> Option<Command> {
        for pressed in [true, false] {
            self.pass(vec![Event::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed,
                repeat: false,
                modifiers: Modifiers::default(),
            }]);
        }
        self.ui.command.take()
    }
}

#[test]
fn search_is_focused_and_enter_submits_once() {
    let mut h = Harness::new();
    h.pass(vec![Event::Text("example.org".into())]);
    let Some(Command::Go(url)) = h.enter() else {
        panic!("A busca não recebeu Enter")
    };
    assert_eq!(destination(&url).unwrap().as_str(), "https://example.org/");
    h.pass(vec![]);
    assert!(h.ui.command.is_none());
}

#[test]
fn rail_expands_collapses_and_adds_a_tab_by_click() {
    let mut h = Harness::new();
    assert!(matches!(
        h.click(66., 24.),
        Some(Command::Act(Action::Expand(true)))
    ));
    h.ui.model.apply(Action::Expand(true));
    h.pass(vec![]);
    assert!(matches!(
        h.click(245., 24.),
        Some(Command::Act(Action::Expand(false)))
    ));
    h.ui.model.apply(Action::Expand(false));
    h.pass(vec![]);
    assert!(matches!(
        h.click(22., 118.),
        Some(Command::Act(Action::New))
    ));
    assert!(matches!(
        h.click(1135., 24.),
        Some(Command::Act(Action::Panel(Panel::Notes)))
    ));
}

#[test]
fn address_click_replaces_existing_url() {
    let mut h = Harness::new();
    h.ui.pages.get_mut(&1).unwrap().url = "https://example.org/".into();
    h.pass(vec![]);
    h.click(290., 24.);
    h.pass(vec![]);
    h.pass(vec![Event::Text("walden.example".into())]);
    let Some(Command::Go(url)) = h.enter() else {
        panic!("A barra não recebeu Enter")
    };
    assert_eq!(url, "walden.example");
}

#[test]
fn the_menu_points_to_private_resource_readings_in_a_compact_window() {
    let mut h = Harness::new();
    h.width = 620.;
    h.ui.model.apply(Action::Panel(Panel::Options));
    assert!(matches!(
        h.by_label("Recursos e abas  ·  Shift+Esc"),
        Some(Command::Act(Action::Panel(Panel::Resources)))
    ));
    h.ui.model.apply(Action::Panel(Panel::Resources));
    h.pass(vec![]);
    assert!(h.labels.contains_key("RAM privada"));
    assert!(h.labels.contains_key("CPU do Walden"));
    assert!(h.labels.contains_key("1 processo  ·  1 aba  ·  PiP 0/25"));
    assert!(
        h.labels
            .contains_key("Nenhuma aba disponível para suspender.")
    );
    assert!(!h.labels.contains_key("CPU total"));
    assert!(h.by_label("Uso do computador").is_none());
    for _ in 0..10 {
        h.pass(vec![]);
    }
    assert!(h.labels.contains_key("RAM disponível"));
    assert!(h.labels.contains_key("CPU total"));
    assert!(h.by_label("Uso do computador").is_none());
    for _ in 0..10 {
        h.pass(vec![]);
    }
    assert!(!h.labels.contains_key("CPU total"));
}

#[test]
fn panels_fit_a_small_window_and_notes_accept_portuguese() {
    let mut h = Harness::new();
    h.width = 620.;
    for panel in [
        Panel::Resources,
        Panel::Agent,
        Panel::Sessions,
        Panel::Bookmarks,
        Panel::Search,
        Panel::Options,
        Panel::Updates,
        Panel::Spaces,
        Panel::Shield,
        Panel::Notes,
    ] {
        h.ui.model.apply(Action::Panel(panel));
        h.pass(vec![]);
    }
    h.click(420., 145.);
    h.pass(vec![Event::Text("Névoa na serra".into())]);
    assert_eq!(h.ui.note, "Névoa na serra");
}

#[test]
fn updates_can_be_checked_disabled_and_restarted_only_after_confirmation() {
    let mut h = Harness::new();
    h.ui.updates.launcher = Some("Walden.exe".into());
    h.ui.model.apply(Action::Panel(Panel::Options));
    assert!(matches!(
        h.by_label("Atualizações"),
        Some(Command::Act(Action::Panel(Panel::Updates)))
    ));
    h.ui.model.apply(Action::Panel(Panel::Updates));
    assert!(matches!(
        h.by_label("Verificar agora"),
        Some(Command::CheckUpdates)
    ));
    assert!(matches!(
        h.by_label("Baixar atualizações automaticamente"),
        Some(Command::AutomaticUpdates(false))
    ));
    h.ui.updates.report = Some(crate::updates::Report {
        kind: "ready".into(),
        version: Some("0.2.4".into()),
        source: "Pasta local".into(),
        detail: "Atualização pronta.".into(),
    });
    assert!(h.by_label("Reiniciar e atualizar").is_none());
    assert!(h.ui.updates.confirm);
    assert!(h.by_label("Continuar navegando").is_none());
    assert!(!h.ui.updates.confirm);
    assert!(h.by_label("Reiniciar e atualizar").is_none());
    assert!(matches!(
        h.by_label("Confirmar e reiniciar"),
        Some(Command::RestartUpdated)
    ));
}

#[test]
fn a_slow_page_does_not_save_a_stale_time_or_lock_the_editor() {
    let mut h = Harness::new();
    h.ui.model.apply(Action::Panel(Panel::Notes));
    h.ui.note = "Observar a sombra".into();
    h.ui.note_request = Some(std::time::Instant::now());
    assert!(h.by_label("Lendo posição da página…").is_none());
    h.ui.note_request = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    assert!(matches!(h.by_label("Salvar nota"), Some(Command::SaveNote)));
    h.ui.model.apply(Action::Space(2));
    h.ui.switch_draft(1);
    assert!(h.ui.note_request.is_none());
}

#[test]
fn drafts_and_page_links_are_local_to_each_space() {
    let mut h = Harness::new();
    h.ui.note = "Ideia pessoal".into();
    h.ui.note_source = Some(crate::store::Link {
        title: "Notas".into(),
        url: "https://example.org/".into(),
        space: 1,
        scroll: 200,
        seconds: Some(12.0),
    });
    h.ui.agent_query = "Pergunta pessoal".into();
    h.ui.model.apply(Action::Space(2));
    h.ui.switch_draft(1);
    assert!(h.ui.note.is_empty() && h.ui.note_source.is_none() && h.ui.agent_query.is_empty());
    h.ui.note = "Trabalho".into();
    h.ui.model.apply(Action::Space(1));
    h.ui.switch_draft(2);
    assert_eq!(h.ui.note, "Ideia pessoal");
    assert_eq!(h.ui.note_source.unwrap().seconds, Some(12.0));
}
