use crate::model::op;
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
    window_focus: bool,
    tree: Option<egui::accesskit::TreeUpdate>,
    focus_ring: bool,
    content: egui::Rect,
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
            window_focus: true,
            tree: None,
            focus_ring: false,
            content: egui::Rect::NOTHING,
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
            focused: self.window_focus,
            ..Default::default()
        };
        let mut output = self.context.run_ui(input, |root| {
            self.content = self.ui.paint(root);
        });
        // This headless renderer only exercises layout and input.
        self.tree = output.platform_output.accesskit_update.take();
        self.labels.clear();
        self.focus_ring = false;
        for shape in &output.shapes {
            if let egui::Shape::Rect(rect) = &shape.shape
                && rect.stroke.color == crate::art::ACCENT
                && rect.stroke.width == 2.
            {
                self.focus_ring = true;
            }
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
        self.press(x, y, PointerButton::Primary)
    }
    fn press(&mut self, x: f32, y: f32, button: PointerButton) -> Option<Command> {
        let pos = pos2(x, y);
        self.pass(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.pass(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::default(),
            }]);
        }
        self.ui.command.take()
    }
    fn accessible() -> Self {
        let mut h = Self::new();
        h.context.enable_accesskit();
        h.pass(vec![]);
        h
    }

    fn tree(&self) -> &egui::accesskit::TreeUpdate {
        self.tree
            .as_ref()
            .expect("Árvore de acessibilidade ausente")
    }

    fn target(&self, label: &str) -> egui::accesskit::NodeId {
        self.tree()
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .unwrap_or_else(|| panic!("Controle ausente: {label}"))
            .0
    }

    fn focused_name(&self) -> Option<&str> {
        let id = self.context.memory(|m| m.focused())?.accesskit_id();
        self.tree()
            .nodes
            .iter()
            .find(|(key, _)| *key == id)?
            .1
            .label()
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) -> Option<Command> {
        self.pass(vec![key_event(key, modifiers, true)]);
        let command = self.ui.command.take();
        self.pass(vec![key_event(key, modifiers, false)]);
        assert!(
            self.ui.command.is_none(),
            "A soltura de {key:?} gerou uma ação"
        );
        command
    }

    fn enter(&mut self) -> Option<Command> {
        self.key(Key::Enter, Modifiers::NONE)
    }
}

fn key_event(key: Key, modifiers: Modifiers, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false, // egui derives repeat from the key-down history.
        modifiers,
    }
}

fn assist(target_node: egui::accesskit::NodeId, action: egui::accesskit::Action) -> Event {
    use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
    Event::AccessKitActionRequest(ActionRequest {
        action,
        target_node,
        target_tree: TreeId::ROOT,
        data: (action == Action::CustomAction).then_some(ActionData::CustomAction(2)),
    })
}

#[test]
fn search_is_focused_and_enter_submits_once() {
    let mut h = Harness::new();
    h.pass(vec![Event::Text("example.org".into())]);
    let Some(Command::Go(url)) = h.enter() else {
        panic!("A busca não recebeu Enter")
    };
    assert_eq!(
        destination(&url, 0).unwrap().as_str(),
        "https://example.org/"
    );
    h.pass(vec![]);
    assert!(h.ui.command.is_none());
}

#[test]
fn rail_expands_collapses_and_adds_a_tab_by_click() {
    let mut h = Harness::new();
    assert!(matches!(
        h.click(66., 24.),
        Some(Command::Act(Action(op::EXPAND, 1)))
    ));
    h.ui.model.apply(Action(op::EXPAND, 1));
    h.pass(vec![]);
    assert!(matches!(
        h.click(245., 24.),
        Some(Command::Act(Action(op::EXPAND, 0)))
    ));
    h.ui.model.apply(Action(op::EXPAND, 0));
    h.pass(vec![]);
    assert!(matches!(
        h.click(22., 118.),
        Some(Command::Act(Action(op::NEW, 0)))
    ));
    assert!(matches!(
        h.click(1135., 24.),
        Some(Command::Act(action)) if action == Action::panel(Panel::Notes)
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
    h.ui.model.apply(Action::panel(Panel::Options));
    assert!(matches!(
        h.by_label("Recursos e abas  ·  Shift+Esc"),
        Some(Command::Act(action)) if action == Action::panel(Panel::Resources)
    ));
    h.ui.model.apply(Action::panel(Panel::Resources));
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
        h.ui.model.apply(Action::panel(panel));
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
    h.ui.model.apply(Action::panel(Panel::Options));
    assert!(matches!(
        h.by_label("Atualizações"),
        Some(Command::Act(action)) if action == Action::panel(Panel::Updates)
    ));
    h.ui.model.apply(Action::panel(Panel::Updates));
    assert!(matches!(
        h.by_label("Verificar agora"),
        Some(Command::Control(op::UPDATE, 0))
    ));
    assert!(matches!(
        h.by_label("Baixar atualizações automaticamente"),
        Some(Command::Control(op::AUTOMATIC, 0))
    ));
    h.ui.updates.report = Some(crate::updates::Report {
        kind: "ready".into(),
        receipt: None,
        version: Some("0.2.6".into()),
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
        Some(Command::Control(op::RESTART, 0))
    ));
}

#[test]
fn a_slow_page_does_not_save_a_stale_time_or_lock_the_editor() {
    let mut h = Harness::new();
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.ui.note = "Observar a sombra".into();
    h.ui.note_request = Some(std::time::Instant::now());
    assert!(h.by_label("Lendo posição da página…").is_none());
    h.ui.note_request = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    assert!(matches!(
        h.by_label("Salvar nota"),
        Some(Command::Control(op::SAVE_NOTE, 0))
    ));
    assert_eq!(h.ui.act(Action(op::SPACE, 2), false, false).accepted, 1);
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
        video: None,
    });
    h.ui.agent_query = "Pergunta pessoal".into();
    assert_eq!(h.ui.act(Action(op::SPACE, 2), false, false).accepted, 1);
    assert!(h.ui.note.is_empty() && h.ui.note_source.is_none() && h.ui.agent_query.is_empty());
    h.ui.note = "Trabalho".into();
    assert_eq!(h.ui.act(Action(op::SPACE, 1), false, false).accepted, 1);
    assert_eq!(h.ui.note, "Ideia pessoal");
    assert_eq!(h.ui.note_source.unwrap().seconds, Some(12.0));
}

#[test]
fn changing_width_and_focus_repositions_the_native_surface() {
    let mut h = Harness::new();
    h.ui.model.apply(Action(op::EXPAND, 1));
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.width = 620.;
    h.pass(vec![]);
    assert_eq!(h.content.min, pos2(51., 48.));
    assert_eq!(h.content.size(), vec2(284., 699.));
    h.width = 1220.;
    h.pass(vec![]);
    assert_eq!(h.content.min, pos2(229., 48.));
    assert_eq!(h.content.size(), vec2(656., 699.));
    h.ui.model.apply(Action(8, 0));
    h.pass(vec![]);
    assert_eq!(h.content.min, pos2(0., 0.));
    assert_eq!(h.content.size(), vec2(1220., 754.));
}

#[test]
fn the_address_editor_wins_over_a_pending_home_request() {
    let mut h = Harness::new();
    h.ui.editor = crate::model::visual::Editor::HOME;
    h.ui.begin_address();
    h.pass(vec![]);
    h.pass(vec![Event::Text("café".into())]);
    assert_eq!(h.ui.address, "café");
    assert!(h.ui.home_query.is_empty());
    assert!(matches!(h.enter(), Some(Command::Go(s)) if s == "café"));
    h.pass(vec![]);
    assert!(h.ui.command.is_none());
}

#[test]
fn tab_buttons_keep_the_original_id_and_leave_the_active_tab_alone() {
    let mut h = Harness::new();
    h.ui.model.apply(Action(op::NEW, 0));
    h.ui.pages.insert(2, Default::default());
    h.pass(vec![]);
    assert!(matches!(
        h.press(22., 65., PointerButton::Secondary),
        Some(Command::TabMenu(1, _))
    ));
    assert!(matches!(
        h.press(22., 65., PointerButton::Middle),
        Some(Command::Act(Action(op::CLOSE, 1)))
    ));
    assert_eq!(h.ui.model.active(), 2);
    h.ui.model.apply(Action(op::EXPAND, 1));
    h.pass(vec![]);
    assert!(matches!(
        h.click(195., 142.),
        Some(Command::Act(Action(op::CLOSE, 1)))
    ));
}

#[test]
fn presentation_masks_the_address_tab_and_floating_video_title() {
    let mut h = Harness::new();
    let page = h.ui.pages.get_mut(&1).unwrap();
    page.title = "Título de teste".into();
    page.url = "https://video.example/privado".into();
    h.ui.model.apply(Action(op::EXPAND, 1));
    h.ui.model.apply(Action(op::DETACH, 1));
    h.pass(vec![]);
    assert!(h.labels.contains_key("Título de teste"));
    h.ui.model.apply(Action(op::PRESENT, 0));
    h.pass(vec![]);
    assert!(h.labels.contains_key("Apresentação"));
    assert!(h.labels.contains_key("Aba 1"));
    assert!(h.labels.contains_key("Vídeo em reprodução"));
    assert!(!h.labels.contains_key("Título de teste"));
    assert!(!h.labels.contains_key("https://video.example/privado"));
    assert!(matches!(
        h.by_label("Voltar para a aba"),
        Some(Command::Control(op::VIDEO, 1))
    ));
    h.ui.begin_address();
    assert!(h.ui.address.is_empty());
}

fn session_review_fixture() -> Harness {
    let mut h = Harness::accessible();
    h.ui.storage.profile.sessions.push(crate::store::Research {
        pinned: 0,
        label: "Estudo".into(),
        space: 1,
        selected: 2,
        pages: (1..=5)
            .map(|n| crate::store::Link {
                title: format!("Página {n}"),
                url: format!("https://exemplo.invalid/{n}"),
                space: 1,
                scroll: n * 10,
                seconds: Some(n as f64 + 0.5),
                video: Some(n),
            })
            .collect(),
    });
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h
}

// Exercise the same library ABI and URL checks without constructing a
// native event loop, opening a view or scheduling navigation.
fn prepared_session(ui: &Interface, command: Command) -> Option<(Vec<crate::store::Link>, usize)> {
    use crate::model::library;
    let (index, key) = match command {
        Command::Restore(i, ticket) => (i, ticket),
        _ => return None,
    };
    let (pages, batch) =
        library::restore(&ui.model, &ui.storage.profile.sessions, index, key).ok()?;
    // Exercise the same commit on a disposable copy to keep this UI ready
    // for the next keyboard gesture.
    let mut model = crate::model::Model::new(false);
    model.session = ui.model.session;
    model.tabs.clone_from(&ui.model.tabs);
    model.restore(batch, pages.iter().map(|p| p.space))?;
    Some((
        pages.into_iter().cloned().collect(),
        batch.selected as usize,
    ))
}

#[test]
fn session_review_keeps_restore_all_and_opens_only_checked_pages_in_saved_order() {
    use egui::accesskit::Action as Access;
    let mut h = session_review_fixture();
    h.width = 780.;
    let original = h.ui.storage.profile.sessions[0].pages.clone();
    let direct = h.by_label("Restaurar tudo").unwrap();
    assert!(matches!(direct, Command::Restore(0, None)));
    assert_eq!(prepared_session(&h.ui, direct), Some((original.clone(), 2)));
    assert!(h.by_label("Revisar").is_none());
    h.pass(vec![]);
    assert!(
        h.labels
            .contains_key("5 de 5 marcadas. A aba 3 ficará ativa.")
    );
    let active = h.target("3 · Ativa · Página 3");
    h.pass(vec![assist(active, Access::Focus)]);
    assert!(h.key(Key::Space, Modifiers::NONE).is_none());
    assert!(h.labels.contains_key("4 · Ativa · Página 4"));
    assert!(h.by_label("1 · Página 1").is_none());
    assert_eq!((h.ui.model.active(), h.ui.pages.len()), (1, 1));
    let command = h.by_label("Restaurar seleção").unwrap();
    let (pages, selected) = prepared_session(&h.ui, command.clone()).unwrap();
    assert_eq!(selected, 1);
    assert_eq!(
        pages,
        [
            original[1].clone(),
            original[3].clone(),
            original[4].clone()
        ]
    );
    let Command::Restore(index, ticket) = command else {
        panic!()
    };
    h.ui.install_session(index, ticket).unwrap();
    assert_eq!(h.ui.model.active(), 3);
    assert_eq!(h.ui.model.current().filter(|p| p.selected != 0).count(), 1);
    for (id, source) in [(2, 1), (3, 3), (4, 4)] {
        let tab = h.ui.model.tab(id).unwrap();
        assert_eq!(tab.sleeping, u32::from(id != 3));
        let info = &h.ui.pages[&id];
        let page = &original[source];
        assert_eq!(info.url, page.url);
        assert_eq!(
            (info.position, info.seconds, info.video),
            (page.scroll, page.seconds, page.video)
        );
    }
    assert!(h.ui.model.restore_review.is_none());
    assert_eq!(h.ui.storage.profile.sessions[0].pages, original);
    assert_eq!(h.ui.storage.profile.sessions[0].selected, 2);
}

#[test]
fn review_separates_untitled_paths_and_keeps_url_parameters_out_of_labels() {
    let mut h = session_review_fixture();
    let saved = &mut h.ui.storage.profile.sessions[0];
    saved.pages[0].title.clear();
    saved.pages[0].url = "https://exemplo.invalid/a?token=privado#trecho".into();
    saved.pages[1].title.clear();
    saved.pages[1].url = "https://exemplo.invalid/b".into();
    h.ui.review_action(80, 0);
    h.pass(vec![]);
    assert_ne!(
        h.target("1 · https://exemplo.invalid/a"),
        h.target("2 · https://exemplo.invalid/b")
    );
    assert!(
        !h.labels
            .keys()
            .any(|label| label.contains("privado") || label.contains("trecho"))
    );
    let command = h.ui.review_action(85, 0).unwrap();
    let (pages, _) = prepared_session(&h.ui, command).unwrap();
    assert_eq!(
        pages[0].url,
        "https://exemplo.invalid/a?token=privado#trecho"
    );
}

#[test]
fn review_ignores_exact_open_urls_only_in_the_current_space_and_keeps_manual_choices() {
    let mut h = session_review_fixture();
    let ids =
        h.ui.model
            .restore(
                crate::model::RestoreSet {
                    space: 1,
                    ..Default::default()
                },
                [1, 1].into_iter(),
            )
            .unwrap()
            .collect::<Vec<_>>();
    let pages = &mut h.ui.storage.profile.sessions[0].pages;
    pages[1].url = pages[0].url.clone();
    pages[4].url = format!("{}#outro", pages[0].url);
    h.ui.pages.insert(ids[0], pages[3].clone().into());
    h.ui.pages.insert(ids[1], pages[0].clone().into());
    assert_eq!(h.ui.model.tab(ids[1]).unwrap().sleeping, 1);
    h.ui.model.apply(Action(op::SPACE, 2));
    h.ui.pages
        .insert(h.ui.model.active(), pages[2].clone().into());
    h.ui.model.apply(Action(op::SPACE, 1));
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.by_label("Revisar");
    h.by_label("Nenhuma");
    assert!(h.by_label("Restaurar seleção").is_none());
    assert!(h.ui.review_action(85, 0).is_none());
    h.by_label("Todas");
    h.by_label("Desmarcar já abertas");
    let command = h.by_label("Restaurar seleção").unwrap();
    let (picked, rank) = prepared_session(&h.ui, command).unwrap();
    let saved = &h.ui.storage.profile.sessions[0].pages;
    assert_eq!(rank, 0);
    assert_eq!(picked, [saved[2].clone(), saved[4].clone()]);
    h.by_label("5 · Página 5");
    h.by_label("Desmarcar já abertas");
    let command = h.by_label("Restaurar seleção").unwrap();
    assert_eq!(prepared_session(&h.ui, command).unwrap().0.len(), 1);
    h.by_label("Voltar");
    assert!(h.ui.model.restore_review.is_none());
}

#[test]
fn review_rejects_stale_clicks_and_never_retargets_an_edited_or_deleted_session() {
    let mut h = session_review_fixture();
    let duplicate = h.ui.storage.profile.sessions[0].clone();
    h.ui.storage.profile.sessions.push(duplicate);
    h.pass(vec![]);
    let review = |description: &str| {
        h.tree()
            .nodes
            .iter()
            .find(|(_, node)| {
                node.label() == Some("Revisar") && node.description() == Some(description)
            })
            .expect("Sessão sem identificação acessível")
            .0
    };
    let first = review("Sessão 1 · Estudo  ·  5");
    assert_ne!(first, review("Sessão 2 · Estudo  ·  5"));
    h.pass(vec![assist(first, egui::accesskit::Action::Click)]);
    assert_eq!(h.ui.model.restore_review.as_ref().unwrap().index, 0);
    let old = h.ui.review_action(85, 0).unwrap();
    h.ui.review_action(81, 1);
    assert!(prepared_session(&h.ui, old).is_none());
    let before_edit = h.ui.review_action(85, 0).unwrap();
    h.ui.storage.profile.sessions[0].pages[4].url = "https://exemplo.invalid/6".into();
    assert!(prepared_session(&h.ui, before_edit).is_none());
    h.pass(vec![]);
    assert!(h.ui.model.restore_review.is_none());
    h.ui.review_action(80, 0);
    let before_delete = h.ui.review_action(85, 0).unwrap();
    h.ui.storage.profile.sessions.remove(0);
    assert!(prepared_session(&h.ui, before_delete).is_none());
    h.pass(vec![]);
    assert!(h.ui.model.restore_review.is_none());
    assert_eq!(h.ui.pages.len(), 1);
}

#[test]
fn review_expires_on_panel_exit_workspace_switch_focus_or_presentation_even_between_frames() {
    for action in [
        Action::panel(Panel::Sessions),
        Action::panel(Panel::Notes),
        Action(op::SPACE, 2),
        Action(8, 0),
        Action(op::PRESENT, 0),
    ] {
        let mut h = session_review_fixture();
        h.ui.review_action(80, 0);
        let old = h.ui.review_action(85, 0).unwrap();
        h.ui.model.dispatch(action, Default::default());
        assert!(h.ui.model.restore_review.is_none());
        if h.ui.model.session.presentation != 0 {
            h.ui.model.apply(Action(op::PRESENT, 0));
        }
        h.ui.model.apply(Action(op::SPACE, 1));
        h.ui.model.apply(Action::panel(Panel::Sessions));
        h.ui.review_action(80, 0);
        assert!(h.ui.model.restore_review.is_some());
        assert!(prepared_session(&h.ui, old).is_none());
    }
}

#[test]
fn restore_rejects_bad_urls_and_id_exhaustion_before_changing_any_tab() {
    let mut h = session_review_fixture();
    h.ui.storage.profile.sessions[0].pages[4].url = "https://user:pw@exemplo.invalid/".into();
    h.ui.review_action(80, 0);
    let before = h.ui.model.session;
    let tabs = h.ui.model.tabs.clone();
    let all = h.ui.review_action(85, 0).unwrap();
    assert!(prepared_session(&h.ui, all).is_none());
    assert!(prepared_session(&h.ui, Command::Restore(0, None)).is_none());
    assert_eq!(h.ui.model.session, before);
    assert_eq!(h.ui.model.tabs, tabs);
    h.ui.review_action(81, 4);
    let valid = h.ui.review_action(85, 0).unwrap();
    let (pages, _) = prepared_session(&h.ui, valid.clone()).unwrap();
    assert_eq!(pages.len(), 4);
    h.ui.model.session.last_id = u32::MAX - 3;
    let before = h.ui.model.session;
    assert!(prepared_session(&h.ui, valid.clone()).is_none());
    let Command::Restore(index, ticket) = valid else {
        panic!()
    };
    assert!(h.ui.install_session(index, ticket).is_err());
    assert_eq!(h.ui.model.session, before);
    assert_eq!(h.ui.model.tabs, tabs);
    assert_eq!(h.ui.pages.len(), 1);
    assert_eq!(h.ui.storage.profile.sessions[0].pages.len(), 5);
}

#[test]
fn a_confirmation_cannot_cross_from_notes_to_sessions() {
    let mut h = Harness::new();
    h.ui.storage.profile.notes.push(crate::store::Note {
        text: "Ler amanhã".into(),
        page: None,
        space: 1,
    });
    h.ui.storage.profile.sessions.push(crate::store::Research {
        pinned: 0,
        label: "Leitura".into(),
        space: 1,
        selected: 0,
        pages: vec![],
    });
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.pass(vec![]);
    let y = h.labels["Nota pessoal"].y;
    assert!(h.click(1183., y).is_none());
    assert_eq!(h.ui.armed_index(), Some(0));
    h.pass(vec![]);
    assert!(h.labels.contains_key("Confirmar exclusão"));
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Confirmar exclusão"));
    let y = h.labels["Leitura  ·  0"].y;
    assert!(h.click(1183., y).is_none());
    assert!(matches!(
        h.by_label("Confirmar exclusão"),
        Some(Command::Control(op::REMOVE_SESSION, 0))
    ));
}

#[test]
fn panel_bookmark_removal_removes_only_the_active_space_and_preserves_the_others() {
    let mut h = Harness::new();
    h.ui.storage.profile.favorites = vec![
        panel_link("Do espaço ativo", 1),
        panel_link("De outro espaço", 2),
    ];
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.pass(vec![]);
    // A lista do painel mostra só os favoritos do espaço ativo.
    assert!(h.labels.contains_key("Do espaço ativo"));
    assert!(!h.labels.contains_key("De outro espaço"));
    // A ferramenta arma a exclusão sem emitir comando.
    let y = h.labels["Do espaço ativo"].y;
    assert!(h.click(1183., y).is_none());
    assert_eq!(h.ui.armed_index(), Some(0));
    h.pass(vec![]);
    assert!(h.labels.contains_key("Confirmar exclusão"));
    assert!(matches!(
        h.by_label("Confirmar exclusão"),
        Some(Command::Control(code, 0)) if code == op::REMOVE_FAVORITE
    ));
    // A troca de espaço desarma: nenhuma confirmação atravessa espaços e
    // os favoritos dos demais espaços permanecem intactos no perfil.
    h.ui.model.apply(Action(op::SPACE, 2));
    h.ui.pages.insert(h.ui.model.active(), Default::default());
    h.pass(vec![]);
    assert_eq!(h.ui.armed_index(), None);
    assert_eq!(h.ui.storage.profile.favorites.len(), 2);
}

#[test]
fn library_reacts_to_space_changes_even_when_the_list_length_is_constant() {
    let mut h = Harness::new();
    h.ui.storage.profile.notes.push(crate::store::Note {
        text: "Café no Porto".into(),
        page: None,
        space: 1,
    });
    h.ui.model.apply(Action::panel(Panel::Search));
    h.ui.editor = crate::model::visual::Editor::SEARCH;
    h.pass(vec![]);
    h.pass(vec![Event::Text("CAFÉ".into())]);
    assert!(h.labels.contains_key("Café no Porto"));
    h.ui.storage.profile.notes[0].space = 2;
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Café no Porto"));
    assert!(h.labels.contains_key("Nenhum resultado neste espaço."));
}

#[test]
fn reading_a_selection_requires_a_click_and_never_sends_the_question() {
    let mut h = Harness::new();
    h.ui.model.apply(Action::panel(Panel::Agent));
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Permitir ler a seleção uma vez"));
    h.ui.pages.get_mut(&1).unwrap().url = "https://artigo.example/".into();
    assert!(matches!(
        h.by_label("Permitir ler a seleção uma vez"),
        Some(Command::Control(op::READ, 0))
    ));
    h.ui.selection = "Trecho fictício".into();
    h.pass(vec![]);
    assert!(h.ui.command.is_none());
    assert!(h.labels.contains_key("Trecho fictício"));
    assert!(!h.labels.contains_key("Permitir ler a seleção uma vez"));
    assert!(matches!(
        h.by_label("Remover seleção"),
        Some(Command::Control(op::STOP, 0))
    ));
    h.ui.selection.clear();
    h.ui.model.chat.pending = 2;
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Enviar ao modelo local"));
    assert!(!h.labels.contains_key("Permitir ler a seleção uma vez"));
    assert!(matches!(
        h.by_label("Parar de aguardar"),
        Some(Command::Control(op::STOP, 0))
    ));
    h.ui.model.chat.pending = 0;
    h.ui.selection = "Trecho fictício".into();
    h.ui.model.apply(Action(op::PRESENT, 0));
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Trecho fictício"));
}

#[test]
fn the_resources_panel_requires_both_a_suspendable_tab_and_a_page() {
    let mut h = Harness::new();
    h.ui.model.apply(Action(op::NEW, 0));
    h.ui.pages.insert(2, Default::default());
    h.ui.pages.get_mut(&2).unwrap().url = "https://ativa.example/".into();
    h.ui.model.apply(Action::panel(Panel::Resources));
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Suspender"));
    assert!(h.labels.contains_key("Ativa"));
    h.ui.pages.get_mut(&1).unwrap().url = "https://leitura.example/".into();
    assert!(matches!(
        h.by_label("Suspender"),
        Some(Command::Act(Action(op::SLEEP, 1)))
    ));
    h.ui.model.apply(Action(op::DETACH, 1));
    h.pass(vec![]);
    assert!(h.labels.contains_key("PiP"));
    assert!(!h.labels.contains_key("Suspender"));
    h.ui.model.apply(Action(op::RETURN, 1));
    h.ui.model.apply(Action(op::SLEEP, 1));
    h.pass(vec![]);
    assert!(h.labels.contains_key("Suspensa"));
    assert!(!h.labels.contains_key("Suspender"));
}

#[test]
fn the_scene_resolves_live_titles_and_expires_status_without_a_timer_thread() {
    let mut h = Harness::new();
    h.ui.model.apply(Action(op::EXPAND, 1));
    let page = h.ui.pages.get_mut(&1).unwrap();
    page.title = "Café".into();
    page.url = "https://a.example/".into();
    page.loading = true;
    h.ui.toast("Primeiro aviso");
    h.pass(vec![]);
    assert!(h.labels.contains_key("Café"));
    assert!(h.labels.contains_key("Primeiro aviso"));

    let page = h.ui.pages.get_mut(&1).unwrap();
    page.title = "Amanhã".into();
    page.url = "https://b.example/".into();
    h.ui.toast("Segundo aviso");
    h.pass(vec![]);
    assert!(h.labels.contains_key("Amanhã"));
    assert!(h.labels.contains_key("https://b.example/"));
    assert!(h.labels.contains_key("Segundo aviso"));
    assert!(!h.labels.contains_key("Café") && !h.labels.contains_key("Primeiro aviso"));

    h.ui.pages.get_mut(&1).unwrap().loading = false;
    h.ui.message.as_mut().unwrap().1 = std::time::Instant::now();
    h.pass(vec![]);
    assert!(h.ui.message.is_none() && !h.labels.contains_key("Segundo aviso"));
    assert!(h.ui.command.is_none());
}

#[test]
fn toolbar_rechecks_navigation_when_the_page_moves_to_a_floating_window() {
    let mut h = Harness::new();
    assert!(h.click(166., 24.).is_none());
    let page = h.ui.pages.get_mut(&1).unwrap();
    page.url = "https://exemplo.invalid/".into();
    page.back = true;
    page.forward = true;
    assert!(matches!(h.click(102., 24.), Some(Command::Control(94, 0))));
    assert!(matches!(h.click(134., 24.), Some(Command::Control(95, 0))));
    assert!(matches!(h.click(166., 24.), Some(Command::Control(93, 0))));
    h.ui.model.apply(Action(op::DETACH, 1));
    h.pass(vec![]);
    for x in [102., 134., 166.] {
        assert!(h.click(x, 24.).is_none());
    }
    h.ui.model.apply(Action(op::RETURN, 1));
    h.ui.pages.get_mut(&1).unwrap().failed = true;
    assert!(matches!(
        h.by_label("Tentar novamente"),
        Some(Command::Control(93, 0))
    ));
}

#[test]
fn home_footer_keeps_its_panel_routes_and_hides_in_focus_mode() {
    let mut h = Harness::new();
    assert!(matches!(
        h.click(105., 714.),
        Some(Command::Act(action)) if action == Action::panel(Panel::Spaces)
    ));
    assert!(matches!(
        h.click(205., 714.),
        Some(Command::Act(action)) if action == Action::panel(Panel::Options)
    ));
    h.ui.model.apply(Action(8, 0));
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Pessoal"));
    assert!(h.click(105., 714.).is_none());
    assert!(h.click(205., 714.).is_none());
}

#[test]
fn keyboard_traverses_home_in_both_directions_without_sending_a_query() {
    let mut h = Harness::accessible();
    assert_eq!(h.focused_name(), Some("Pesquisar ou digitar endereço"));
    assert!(!h.focus_ring);
    h.pass(vec![Event::Text("café".into())]);
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Espaços de trabalho"));
    assert!(h.focus_ring);
    assert!(matches!(
        h.enter(),
        Some(Command::Act(action)) if action == Action::panel(Panel::Spaces)
    ));
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Preferências"));
    assert!(matches!(
        h.key(Key::Space, Modifiers::NONE),
        Some(Command::Act(action)) if action == Action::panel(Panel::Options)
    ));
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Nova aba  ·  Ctrl+T"));
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Preferências"));
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Pesquisar ou digitar endereço"));
    assert_eq!(h.ui.home_query, "café");
    assert!(matches!(h.enter(), Some(Command::Go(text)) if text == "café"));
    h.pass(vec![]);
    assert!(h.ui.command.is_none());
    h.click(68., 24.);
    assert!(!h.focus_ring);
}

#[test]
fn toolbar_skips_disabled_controls_and_preserves_shortcuts_and_editing() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    let back = h.target("Voltar  ·  Alt+←");
    let node = &h.tree().nodes.iter().find(|(id, _)| *id == back).unwrap().1;
    assert!(node.is_disabled());
    assert!(!node.supports_action(Access::Focus) && !node.supports_action(Access::Click));
    h.pass(vec![assist(back, Access::Click)]);
    assert!(h.ui.command.is_none());
    let rail = h.target("Expandir abas  ·  Ctrl+B");
    h.pass(vec![assist(rail, Access::Focus)]);
    assert_eq!(h.focused_name(), Some("Expandir abas  ·  Ctrl+B"));
    assert!(h.key(Key::Tab, Modifiers::CTRL).is_none());
    assert!(h.key(Key::Enter, Modifiers::CTRL).is_none());
    assert_eq!(h.focused_name(), Some("Expandir abas  ·  Ctrl+B"));
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Editar endereço"));
    assert!(h.enter().is_none());
    assert_eq!(h.focused_name(), Some("Endereço"));
    h.pass(vec![Event::Text("um".into())]);
    h.pass(vec![
        key_event(Key::Space, Modifiers::NONE, true),
        Event::Text(" dois".into()),
    ]);
    h.pass(vec![key_event(Key::Space, Modifiers::NONE, false)]);
    assert_eq!(h.ui.address, "um dois");
    assert!(h.ui.command.is_none());
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.ui.editor.address, 0);
    assert_eq!(h.focused_name(), Some("Proteção do site"));
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Editar endereço"));
}

#[test]
fn tab_accessibility_tracks_the_original_id_and_protects_private_names() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.pages.get_mut(&1).unwrap().title = "Rascunho privado".into();
    h.ui.pages.get_mut(&1).unwrap().url = "https://privado.example/".into();
    h.ui.model.apply(Action(op::NEW, 0));
    h.ui.pages.insert(2, Default::default());
    h.pass(vec![]);
    let id = h.target("Rascunho privado");
    let tab = &h.tree().nodes.iter().find(|(key, _)| *key == id).unwrap().1;
    assert_eq!(tab.role(), egui::Role::Tab);
    assert_eq!(tab.is_selected(), Some(false));
    assert!(tab.supports_action(Access::Click) && tab.supports_action(Access::ShowContextMenu));
    assert_eq!(tab.custom_actions()[0].description, "Fechar aba");
    h.pass(vec![assist(id, Access::Focus)]);
    assert!(h.focus_ring);
    assert!(matches!(
        h.key(Key::Space, Modifiers::NONE),
        Some(Command::Act(Action(op::SELECT, 1)))
    ));
    h.pass(vec![assist(id, Access::ShowContextMenu)]);
    assert!(matches!(h.ui.command.take(), Some(Command::TabMenu(1, _))));
    assert!(matches!(
        h.key(Key::F10, Modifiers::SHIFT),
        Some(Command::TabMenu(1, _))
    ));
    assert!(matches!(
        h.key(Key::Delete, Modifiers::NONE),
        Some(Command::Act(Action(op::CLOSE, 1)))
    ));
    h.ui.model.apply(Action(op::EXPAND, 1));
    h.ui.model.apply(Action(op::PRESENT, 0));
    h.pass(vec![]);
    assert_eq!(h.target("Aba 1"), id);
    assert!(!h.tree().nodes.iter().any(|(_, n)| {
        n.label().is_some_and(|s| s.contains("privado"))
            || n.value().is_some_and(|s| s.contains("privado"))
    }));
    let selected = h.target("Aba 2");
    assert!(
        h.tree()
            .nodes
            .iter()
            .any(|(k, n)| *k == selected && n.is_selected() == Some(true))
    );
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Fechar aba 1"));
    assert!(matches!(
        h.enter(),
        Some(Command::Act(Action(op::CLOSE, 1)))
    ));
    h.pass(vec![
        assist(id, Access::Click),
        assist(id, Access::ShowContextMenu),
        assist(id, Access::CustomAction),
    ]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Act(Action(op::CLOSE, 1)))
    ));
    assert_eq!(h.ui.model.active(), 2);
}

#[test]
fn a_floating_page_only_returns_on_one_deliberate_activation() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.pages.get_mut(&1).unwrap().url = "https://video.example/".into();
    h.ui.model.apply(Action(op::DETACH, 1));
    h.pass(vec![]);
    h.pass(vec![]);
    assert!(h.context.memory(|m| m.focused()).is_none());
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Voltar para a aba"));
    assert!(matches!(
        h.key(Key::Space, Modifiers::NONE),
        Some(Command::Control(op::VIDEO, 1))
    ));
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, true)]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Control(op::VIDEO, 1))
    ));
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, true)]);
    assert!(h.ui.command.is_none());
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, false)]);
    h.window_focus = false;
    assert!(h.key(Key::Space, Modifiers::NONE).is_none());
    assert!(!h.focus_ring);
    h.window_focus = true;
    let target = h.target("Voltar para a aba");
    h.pass(vec![assist(target, Access::Click)]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Control(op::VIDEO, 1))
    ));
    h.pass(vec![]);
    assert!(h.ui.command.is_none());

    h.ui.model.apply(Action(op::RETURN, 1));
    h.ui.model.apply(Action(8, 0));
    h.pass(vec![]);
    h.pass(vec![]);
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        assert!(h.key(Key::Tab, modifiers).is_none());
        assert!(h.context.memory(|m| m.focused()).is_none());
        assert!(!h.focus_ring);
    }
}

#[test]
fn ime_confirmation_does_not_move_focus_or_submit_the_search() {
    let mut h = Harness::accessible();
    h.pass(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "caf".into(),
        active_range_chars: None,
    })]);
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Pesquisar ou digitar endereço"));
    h.pass(vec![
        Event::Ime(egui::ImeEvent::Commit("café".into())),
        key_event(Key::Enter, Modifiers::NONE, true),
    ]);
    assert!(h.ui.command.is_none());
    assert_eq!(h.ui.home_query, "café");
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, true)]);
    assert!(h.ui.command.is_none());
    assert_eq!(h.focused_name(), Some("Pesquisar ou digitar endereço"));
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, false)]);
    assert!(matches!(h.enter(), Some(Command::Go(text)) if text == "café"));
    h.pass(vec![]);
    assert!(h.ui.command.is_none());
}

#[test]
fn moving_focus_does_not_activate_the_new_target_or_lose_it_when_resizing() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.pass(vec![
        key_event(Key::Tab, Modifiers::NONE, true),
        key_event(Key::Enter, Modifiers::NONE, true),
    ]);
    h.pass(vec![
        key_event(Key::Tab, Modifiers::NONE, false),
        key_event(Key::Enter, Modifiers::NONE, false),
    ]);
    assert!(h.ui.command.is_none());
    assert_eq!(h.focused_name(), Some("Espaços de trabalho"));

    let toggle = h.target("Expandir abas  ·  Ctrl+B");
    h.pass(vec![assist(toggle, Access::Focus)]);
    assert!(matches!(
        h.enter(),
        Some(Command::Act(Action(op::EXPAND, 1)))
    ));
    h.ui.model.apply(Action(op::EXPAND, 1));
    h.width = 1140.;
    h.pass(vec![]);
    assert_eq!(h.target("Recolher abas  ·  Ctrl+B"), toggle);
    assert_eq!(h.focused_name(), Some("Recolher abas  ·  Ctrl+B"));
    assert!(h.focus_ring);
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Editar endereço"));
}

#[test]
fn closed_tabs_are_scoped_and_clicks_use_the_original_id() {
    let mut h = Harness::new();
    h.ui.model.apply(Action(op::NEW, 0));
    let closed = h.ui.model.dispatch(
        Action(op::CLOSE, 1),
        crate::model::domain::ActionFacts {
            has_link: 1,
            ..Default::default()
        },
    );
    assert_eq!(closed.remember, 1);
    h.ui.closed.insert(
        1,
        crate::store::Link {
            title: "Livro de teste".into(),
            url: "https://leitura.invalid/".into(),
            space: 1,
            scroll: 541,
            seconds: None,
            video: None,
        },
    );
    h.ui.pages.insert(2, Default::default());
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.pass(vec![]);
    assert!(h.labels.contains_key("Fechadas recentemente"));
    assert!(matches!(
        h.by_label("Livro de teste"),
        Some(Command::Act(Action(op::RECOVER, 1)))
    ));
    h.ui.model.apply(Action(op::SPACE, 2));
    h.ui.pages.insert(3, Default::default());
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Livro de teste"));
    assert_eq!(
        h.ui.model
            .dispatch(Action(op::RECOVER, 1), Default::default())
            .accepted,
        0
    );
    h.ui.model.apply(Action(op::SPACE, 1));
    let plan =
        h.ui.model
            .dispatch(Action(op::RECOVER, 0), Default::default());
    assert_eq!((plan.restored, h.ui.model.active()), (1, 4));
    assert_eq!(
        h.ui.model.current().map(|t| t.id).collect::<Vec<_>>(),
        [4, 2]
    );
}

fn long_rail() -> Harness {
    let mut h = Harness::accessible();
    // Reserve the second ID for another workspace. Ordinals and IDs differ.
    assert!(h.ui.model.apply(Action(op::SPACE, 2)));
    h.ui.pages.insert(2, Default::default());
    assert!(h.ui.model.apply(Action(op::SPACE, 1)));
    for id in
        h.ui.model
            .restore(
                crate::model::RestoreSet {
                    space: 1,
                    ..Default::default()
                },
                [1; 19].into_iter(),
            )
            .unwrap()
    {
        h.ui.pages.insert(id, Default::default());
    }
    assert!(h.ui.model.apply(Action(op::SELECT, 1)));
    assert!(h.ui.model.apply(Action(op::PRESENT, 0)));
    h.pass(vec![]);
    h.pass(vec![]);
    h
}

#[test]
fn wheel_outside_the_rail_keeps_the_scene_and_the_new_geometry_wins_on_resize() {
    let mut h = long_rail();
    let scroll = |x, y| {
        vec![
            Event::PointerMoved(pos2(x, y)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -3.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let builds = h.ui.view.scene.builds;
    let interactions = h.ui.view.scene.interactions;
    for (x, y) in [(800., 200.), (22., 20.), (22., 710.), (120., 200.)] {
        h.pass(scroll(x, y));
        assert_eq!(h.ui.rail_start, 0);
        assert_eq!(h.ui.view.scene.builds, builds);
    }
    assert!(h.ui.model.apply(Action(op::EXPAND, 1)));
    h.pass(scroll(120., 200.));
    assert_eq!(h.ui.rail_start, 1);
    h.width = 620.;
    h.pass(scroll(120., 200.));
    assert_eq!(h.ui.rail_start, 1);
    let narrow = h.ui.view.scene.builds;
    h.pass(scroll(121., 250.));
    assert_eq!(h.ui.view.scene.builds, narrow);
    assert_eq!(h.ui.view.scene.interactions, interactions);
}

#[test]
fn rail_arrows_and_endpoints_reveal_rows_without_changing_the_active_tab() {
    use egui::accesskit::Action as Access;
    let mut h = long_rail();
    let first = h.target("Aba 1");
    h.pass(vec![assist(first, Access::Focus)]);
    assert!(h.key(Key::End, Modifiers::CTRL).is_none());
    assert_eq!(h.focused_name(), Some("Aba 1"));
    let plans = h.ui.view.plans;
    for (key, name) in [
        (Key::End, "Aba 20"),
        (Key::ArrowDown, "Aba 20"),
        (Key::ArrowUp, "Aba 19"),
        (Key::ArrowRight, "Aba 20"),
        (Key::Home, "Aba 1"),
        (Key::ArrowLeft, "Aba 1"),
        (Key::ArrowDown, "Aba 2"),
    ] {
        let calls = h.ui.view.scene.interactions;
        assert!(h.key(key, Modifiers::NONE).is_none());
        assert_eq!(h.ui.view.scene.interactions, calls + 1);
        assert_eq!(h.ui.view.plans, plans);
        assert_eq!(h.focused_name(), Some(name));
        assert!(h.focus_ring);
        assert_eq!(h.ui.model.active(), 1);
    }
    assert_eq!(h.ui.rail_start, 0);
    assert!(matches!(
        h.enter(),
        Some(Command::Act(Action(op::SELECT, 3)))
    ));
}

#[test]
fn text_caret_and_a_cross_section_accesskit_batch_keep_their_own_targets() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.pass(vec![Event::Text("meio".into())]);
    assert!(h.key(Key::Home, Modifiers::NONE).is_none());
    h.pass(vec![Event::Text("a ".into())]);
    assert!(h.key(Key::End, Modifiers::NONE).is_none());
    h.pass(vec![Event::Text(" caminho".into())]);
    assert_eq!(h.ui.home_query, "a meio caminho");
    assert_eq!(h.focused_name(), Some("Pesquisar ou digitar endereço"));
    let before = h.ui.view.scene.interactions;
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.ui.view.scene.interactions, before + 1);
    h.ui.model.apply(Action(op::PRESENT, 0));
    h.pass(vec![]);
    let tab = h.target("Aba 1");
    let menu = h.target("Menu");
    let settings = h.target("Preferências");
    let before = h.ui.view.scene.interactions;
    h.pass(vec![
        assist(tab, Access::CustomAction),
        assist(menu, Access::Click),
        assist(settings, Access::Click),
    ]);
    assert_eq!(h.ui.view.scene.interactions, before + 1);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Act(Action(op::CLOSE, 1)))
    ));
}

#[test]
fn the_grip_accepts_double_click_without_becoming_a_keyboard_stop() {
    let mut h = Harness::new();
    let grip = crate::art::bounds(h.ui.view.plan.rail.grip).center();
    assert!(h.click(grip.x, grip.y).is_none());
    assert!(matches!(
        h.click(grip.x, grip.y),
        Some(Command::Act(Action(op::EXPAND, 1)))
    ));
    assert!(!h.focus_ring);
}

#[test]
fn editing_a_note_shows_the_current_binding_and_an_explicit_escape() {
    let mut h = Harness::new();
    let link = crate::store::Link {
        title: "Trecho sintético".into(),
        url: "https://livro.invalid/".into(),
        space: 1,
        scroll: 20,
        seconds: Some(81.),
        video: Some(1),
    };
    h.ui.storage.profile.notes.push(crate::store::Note {
        text: "O começo".into(),
        page: Some(link.clone()),
        space: 1,
    });
    h.ui.model.apply(Action::panel(Panel::Notes));
    assert!(matches!(
        h.by_label("Editar"),
        Some(Command::Control(43, 0))
    ));
    let plan = h.ui.model.edit_note(crate::model::library::NoteEvent {
        kind: 43,
        owner: 1,
        linked: 1,
        page_space: 1,
        ..Default::default()
    });
    assert_eq!(plan.load, 1);
    h.ui.note_source = Some(link);
    h.ui.note = "Revisão".into();
    assert!(matches!(
        h.by_label("Salvar alterações"),
        Some(Command::Control(op::SAVE_NOTE, 0))
    ));
    assert!(matches!(
        h.by_label("Remover vínculo da nota"),
        Some(Command::Control(47, 0))
    ));
    assert!(matches!(
        h.by_label("Cancelar edição"),
        Some(Command::Control(44, 0))
    ));
    h.ui.model.edit_note(crate::model::library::NoteEvent {
        kind: 44,
        ..Default::default()
    });
    assert!(matches!(
        h.by_label("Continuar editando"),
        Some(Command::Control(46, 0))
    ));
    assert!(matches!(
        h.by_label("Descartar alterações"),
        Some(Command::Control(45, 0))
    ));
}

fn panel_link(title: &str, space: u32) -> crate::store::Link {
    crate::store::Link {
        title: title.into(),
        url: "https://painel.invalid/trecho".into(),
        space,
        scroll: 0,
        seconds: None,
        video: None,
    }
}

#[test]
fn panel_results_keep_their_targets_across_scrolling_and_a_narrow_resize() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.favorites = (0..96)
        .map(|i| panel_link(&format!("Texto {i:02}"), 1))
        .collect();
    h.ui.model.apply(Action::panel(Panel::Search));
    h.pass(vec![]);
    let first = h.target("Texto 95");
    let count = h
        .tree()
        .nodes
        .iter()
        .filter(|(_, n)| n.label().is_some_and(|s| s.starts_with("Texto ")))
        .count();
    assert!((1..24).contains(&count), "controles de resultado: {count}");
    h.pass(vec![assist(first, Access::Focus)]);
    assert_eq!(h.focused_name(), Some("Texto 95"));
    assert!(h.focus_ring);
    assert!(h.key(Key::End, Modifiers::CTRL).is_none());
    assert_eq!(h.focused_name(), Some("Texto 95"));
    for _ in 0..22 {
        assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    }
    assert_eq!(h.focused_name(), Some("Texto 73"));
    let middle = h.target("Texto 73");
    h.width = 620.;
    h.pass(vec![]);
    assert_eq!(h.target("Texto 73"), middle);
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Texto 74"));
    assert!(h.key(Key::End, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Texto 00"));
    assert!(h.key(Key::ArrowUp, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Texto 01"));
    assert!(matches!(h.enter(), Some(Command::Follow(p)) if p.title == "Texto 01"));
    assert!(h.key(Key::Home, Modifiers::NONE).is_none());
    assert_eq!(h.target("Texto 95"), first);
    h.pass(vec![assist(first, Access::Click)]);
    assert!(matches!(h.ui.command.take(), Some(Command::Follow(p)) if p.title == "Texto 95"));
}

#[test]
fn a_pending_session_keeps_its_own_confirmation_and_full_list_navigation() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.width = 620.;
    h.ui.storage.profile.sessions = (0..48)
        .map(|i| crate::store::Research {
            pinned: 0,
            label: format!("Leitura {i:02}"),
            space: 1,
            selected: 0,
            pages: vec![panel_link("Página", 1)],
        })
        .collect();
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.pass(vec![]);
    let first = h.target("Leitura 47  ·  1");
    h.pass(vec![assist(first, Access::Focus)]);
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Excluir sessão"));
    assert!(h.enter().is_none());
    assert_eq!(h.ui.armed_index(), Some(47));
    let confirm = h.target("Confirmar exclusão");
    assert!(h.key(Key::End, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Excluir sessão"));
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Leitura 00  ·  1"));
    assert!(matches!(h.enter(), Some(Command::Restore(0, None))));
    assert!(h.key(Key::Home, Modifiers::NONE).is_none());
    assert_eq!(h.target("Confirmar exclusão"), confirm);
    assert_eq!(h.ui.armed_index(), Some(47));
    h.pass(vec![assist(confirm, Access::Click)]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Control(op::REMOVE_SESSION, 47))
    ));
}

#[test]
fn a_foreign_note_link_never_labels_or_opens_a_local_note() {
    let mut h = Harness::accessible();
    h.width = 620.;
    h.ui.storage.profile.notes = vec![
        crate::store::Note {
            text: "Nota alheia".into(),
            page: None,
            space: 2,
        },
        crate::store::Note {
            text: "Nota local".into(),
            page: Some(panel_link("Título alheio", 2)),
            space: 1,
        },
    ];
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.pass(vec![]);
    assert!(h.labels.contains_key("Nota pessoal"));
    for label in ["Título alheio", "Nota alheia", "Voltar ao trecho"] {
        assert!(!h.labels.contains_key(label));
        assert!(!h.tree().nodes.iter().any(|(_, n)| n.label() == Some(label)));
    }
    assert!(matches!(
        h.by_label("Editar"),
        Some(Command::Control(43, 1))
    ));
    h.ui.model.apply(Action::panel(Panel::Search));
    assert!(matches!(
        h.by_label("Nota local"),
        Some(Command::Act(action)) if action == Action::panel(Panel::Notes)
    ));
    h.ui.search = "Título alheio".into();
    h.pass(vec![]);
    assert!(h.labels.contains_key("Nenhum resultado neste espaço."));
}

#[test]
fn changing_panel_focus_and_enter_in_one_pass_cannot_click_the_new_target() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.favorites = vec![panel_link("Primeiro", 1), panel_link("Segundo", 1)];
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.pass(vec![]);
    let second = h.target("Segundo");
    h.pass(vec![assist(second, Access::Focus)]);
    h.pass(vec![
        key_event(Key::Tab, Modifiers::NONE, true),
        key_event(Key::Enter, Modifiers::NONE, true),
    ]);
    assert!(h.ui.command.is_none());
    // O painel ganhou o botão "Excluir favorito": um Tab extra a partir
    // de "Segundo" alcança "Primeiro".
    h.pass(vec![key_event(Key::Tab, Modifiers::NONE, true)]);
    h.pass(vec![key_event(Key::Tab, Modifiers::NONE, false)]);
    h.pass(vec![
        key_event(Key::Tab, Modifiers::NONE, false),
        key_event(Key::Enter, Modifiers::NONE, false),
    ]);
    assert_eq!(h.focused_name(), Some("Primeiro"));
    assert!(matches!(h.enter(), Some(Command::Follow(p)) if p.title == "Primeiro"));
}

#[test]
fn a_note_edit_target_survives_wheel_scroll_but_not_a_workspace_change() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.width = 620.;
    h.ui.storage.profile.notes = (0..12)
        .map(|i| crate::store::Note {
            text: if i == 11 {
                "A primeira nota tem várias palavras para ocupar mais de uma linha no painel estreito.".into()
            } else {
                format!("Trecho {i}")
            },
            page: None,
            space: 1,
        })
        .collect();
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.pass(vec![]);
    let editor = |h: &Harness| {
        h.tree()
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Editar") && n.description() == Some("Trecho 10"))
            .unwrap()
            .0
    };
    let original = editor(&h);
    let pos = h.labels["Trecho 10"];
    h.pass(vec![
        Event::PointerMoved(pos),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -48.),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        },
    ]);
    h.pass(vec![]);
    assert!(h.labels["Trecho 10"].y < pos.y);
    assert_eq!(editor(&h), original);
    h.pass(vec![assist(original, Access::Click)]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Control(43, 10))
    ));

    h.ui.model.apply(Action(op::SPACE, 2));
    h.ui.pages.insert(h.ui.model.active(), Default::default());
    h.ui.storage.profile.notes[10].space = 2;
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.pass(vec![assist(original, Access::Click)]);
    assert_ne!(editor(&h), original);
    assert!(h.ui.command.is_none());
}

#[test]
fn moving_an_active_tab_follows_the_page_but_keeps_the_draft_in_its_original_workspace() {
    let mut h = Harness::new();
    h.ui.note = "Pessoal".into();
    let Some(Command::Act(action)) = h.ui.route(
        crate::model::visual::Route { code: 56, arg: 1 },
        egui::Pos2::ZERO,
    ) else {
        panic!("missing tab menu action")
    };
    let plan = h.ui.act(action, false, false);
    assert_eq!(
        (plan.switched, h.ui.model.active(), h.ui.model.session.space),
        (1, 1, 2)
    );
    assert!(h.ui.note.is_empty());
    h.ui.note = "Trabalho".into();
    assert_eq!(h.ui.act(Action(op::SPACE, 1), false, false).accepted, 1);
    assert_eq!(h.ui.note, "Pessoal");
    assert_ne!(h.ui.model.active(), 1);
    assert_eq!(h.ui.act(Action(op::SPACE, 2), false, false).accepted, 1);
    assert_eq!(h.ui.model.active(), 1);
    assert_eq!(h.ui.note, "Trabalho");
}

#[test]
fn filters_leave_the_editor_first_and_the_video_result_keyboard_accessible() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.width = 620.;
    let mut clip = panel_link("Vídeo local", 1);
    clip.seconds = Some(0.);
    h.ui.storage.profile.notes = vec![
        crate::store::Note {
            text: "Capítulo dois sem vídeo".into(),
            space: 1,
            page: None,
        },
        crate::store::Note {
            text: "Capítulo dois".into(),
            space: 1,
            page: Some(clip),
        },
    ];
    h.ui.model.apply(Action::panel(Panel::Search));
    h.ui.editor = crate::model::visual::Editor::SEARCH;
    h.pass(vec![]);
    h.pass(vec![Event::Text("tem:ví nota:\"capitulo dois".into())]);
    assert!(h.labels.contains_key("Como filtrar"));
    assert!(!h.labels.keys().any(|s| s.contains("tipo:aba")));
    assert!(!h.labels.contains_key("Capítulo dois sem vídeo"));
    let id = h.target("Capítulo dois");
    assert!(h.by_label("Como filtrar").is_none());
    for _ in 0..8 {
        h.pass(vec![]);
    }
    assert!(h.labels.keys().any(|s| s.contains("tipo:aba")));
    assert_eq!(h.ui.search, "tem:ví nota:\"capitulo dois");
    assert_eq!(h.target("Capítulo dois"), id);
    h.pass(vec![assist(id, Access::Focus)]);
    assert_eq!(h.focused_name(), Some("Capítulo dois"));
    assert!(matches!(h.enter(), Some(Command::Follow(p)) if p.seconds == Some(0.) && p.space == 1));
}

#[test]
fn filtered_sessions_retain_the_saved_index_and_never_appear_in_bookmarks() {
    let mut h = Harness::new();
    let local = panel_link("Trilha de café", 1);
    h.ui.storage.profile.sessions = vec![
        crate::store::Research {
            pinned: 0,
            label: "Mista".into(),
            space: 1,
            selected: 0,
            pages: vec![local.clone(), panel_link("Outro espaço", 2)],
        },
        crate::store::Research {
            pinned: 0,
            label: "Leitura local".into(),
            space: 1,
            selected: 0,
            pages: vec![panel_link("Introdução", 1), local.clone()],
        },
    ];
    h.ui.storage.profile.favorites.push(local);
    h.ui.model.apply(Action::panel(Panel::Search));
    h.ui.search = "tipo:sessão título:cafe site:painel.invalid".into();
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Mista"));
    assert!(!h.labels.contains_key("Trilha de café"));
    assert!(matches!(
        h.by_label("Leitura local"),
        Some(Command::Restore(1, None))
    ));
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.ui.search = "site:=painel.invalid título:cafe".into();
    h.pass(vec![]);
    assert!(!h.labels.contains_key("Leitura local"));
    assert!(matches!(h.by_label("Trilha de café"), Some(Command::Follow(p)) if p.space == 1));
}

#[test]
fn pages_move_by_the_viewport_and_leave_the_search_caret_alone() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.favorites = (0..160)
        .map(|i| panel_link(&format!("Guia {i:03}"), 1))
        .collect();
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.pass(vec![]);
    let first = h.target("Guia 159");
    h.pass(vec![assist(first, Access::Focus)]);
    assert!(h.key(Key::PageDown, Modifiers::CTRL).is_none());
    assert_eq!(h.focused_name(), Some("Guia 159"));
    assert!(h.key(Key::PageDown, Modifiers::NONE).is_none());
    let name = h.focused_name().unwrap().to_owned();
    let index = name
        .strip_prefix("Guia ")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(index > 0 && index < 158);
    assert!(h.labels.contains_key(&name));
    assert!(matches!(h.enter(), Some(Command::Follow(page)) if page.title == name));
    assert!(h.key(Key::PageUp, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Guia 159"));
    assert_eq!(h.target("Guia 159"), first);
    h.ui.editor = crate::model::visual::Editor::SEARCH;
    h.pass(vec![]);
    h.pass(vec![Event::Text("uia".into())]);
    let editor = h.context.memory(|m| m.focused()).unwrap();
    for key in [Key::PageDown, Key::PageUp, Key::End, Key::Home] {
        assert!(h.key(key, Modifiers::NONE).is_none());
        assert_eq!(h.context.memory(|m| m.focused()), Some(editor));
    }
    h.pass(vec![Event::Text("G".into())]);
    assert_eq!(h.ui.search, "Guia");
    assert!(h.ui.command.is_none());
}

#[test]
fn session_subcontrols_keep_their_column_after_page_jumps_and_return_to_the_original_session() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.width = 620.;
    h.ui.storage.profile.sessions = (0..36)
        .map(|i| crate::store::Research {
            pinned: 0,
            label: format!("Caderno {i:02}"),
            space: 1,
            selected: 0,
            pages: vec![panel_link("Página local", 1)],
        })
        .collect();
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.pass(vec![]);
    let first = h.target("Caderno 35  ·  1");
    h.pass(vec![assist(first, Access::Focus)]);
    for name in [
        "Excluir sessão",
        "Restaurar tudo",
        "Revisar",
        "Caderno 34  ·  1",
    ] {
        assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
        assert_eq!(h.focused_name(), Some(name));
    }
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Revisar"));
    for key in [Key::PageDown, Key::End, Key::ArrowUp] {
        assert!(h.key(key, Modifiers::NONE).is_none());
        assert_eq!(h.focused_name(), Some("Revisar"));
        assert!(h.ui.model.restore_review.is_none());
    }
    assert!(h.key(Key::ArrowLeft, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Restaurar tudo"));
    assert!(matches!(h.enter(), Some(Command::Restore(1, None))));
    assert!(h.key(Key::ArrowRight, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Revisar"));
    assert!(h.enter().is_none());
    assert_eq!(h.ui.model.restore_review.as_ref().unwrap().index, 1);
}

#[test]
fn vertical_navigation_out_of_a_confirmation_never_arms_another_row() {
    use egui::accesskit::Action as Access;
    let mut h = session_review_fixture();
    h.ui.storage.profile.sessions.push(crate::store::Research {
        pinned: 0,
        label: "Segunda".into(),
        space: 1,
        selected: 0,
        pages: vec![panel_link("Página", 1)],
    });
    h.pass(vec![]);
    let title = h.target("Segunda  ·  1");
    h.pass(vec![assist(title, Access::Focus)]);
    assert!(h.key(Key::ArrowRight, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Excluir sessão"));
    assert!(h.enter().is_none());
    for name in ["Restaurar tudo", "Revisar", "Confirmar exclusão"] {
        assert!(h.key(Key::ArrowRight, Modifiers::NONE).is_none());
        assert_eq!(h.focused_name(), Some(name));
    }
    assert!(h.key(Key::ArrowDown, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Excluir sessão"));
    assert!(h.key(Key::ArrowLeft, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Estudo  ·  5"));
    assert_eq!(h.ui.armed_index(), Some(1));
    let confirm = h.target("Confirmar exclusão");
    h.pass(vec![assist(confirm, Access::Click)]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Control(op::REMOVE_SESSION, 1))
    ));
}

#[test]
fn a_recovery_row_moves_between_its_own_controls_without_opening_a_session() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.model.apply(Action(op::NEW, 0));
    h.ui.pages.insert(2, Default::default());
    let closed = h.ui.model.dispatch(
        Action(op::CLOSE, 1),
        crate::model::domain::ActionFacts {
            has_link: 1,
            ..Default::default()
        },
    );
    assert_eq!(closed.remember, 1);
    h.ui.closed.insert(1, panel_link("Fechada", 1));
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.pass(vec![]);
    let title = h.target("Fechada");
    h.pass(vec![assist(title, Access::Focus)]);
    assert!(h.key(Key::ArrowRight, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Esquecer aba fechada"));
    assert!(matches!(
        h.enter(),
        Some(Command::Act(Action(op::FORGET, 1)))
    ));
    assert!(h.key(Key::ArrowLeft, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Fechada"));
    assert!(matches!(
        h.enter(),
        Some(Command::Act(Action(op::RECOVER, 1)))
    ));
}

#[test]
fn tab_crosses_the_boundary_between_reviewable_and_empty_sessions_in_both_directions() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.sessions = (0..32)
        .map(|i| crate::store::Research {
            pinned: 0,
            label: format!("Lista {i:02}"),
            space: 1,
            selected: 0,
            pages: if i == 0 {
                vec![]
            } else {
                vec![panel_link("Página", 1)]
            },
        })
        .collect();
    h.ui.model.apply(Action::panel(Panel::Sessions));
    h.pass(vec![]);
    let first = h.target("Lista 31  ·  1");
    h.pass(vec![assist(first, Access::Focus)]);
    assert!(h.key(Key::End, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Lista 00  ·  0"));
    assert!(h.key(Key::ArrowUp, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Lista 01  ·  1"));
    for label in [
        "Excluir sessão",
        "Restaurar tudo",
        "Revisar",
        "Lista 00  ·  0",
    ] {
        assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
        assert_eq!(h.focused_name(), Some(label));
    }
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Revisar"));
    assert!(h.ui.pending_delete.is_none());
    assert!(h.ui.model.restore_review.is_none());
}

#[test]
fn an_update_toggle_keeps_its_id_when_the_next_action_changes() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.updates.launcher = Some("Walden.exe".into());
    h.ui.model.apply(Action::panel(Panel::Updates));
    let name = "Baixar atualizações automaticamente";
    h.pass(vec![]);
    let id = h.target(name);
    for on in [true, false] {
        h.ui.storage.profile.manual_updates = !on;
        h.pass(vec![]);
        assert_eq!(h.target(name), id);
        h.pass(vec![assist(id, Access::Click)]);
        assert!(
            matches!(h.ui.command.take(), Some(Command::Control(op::AUTOMATIC, value)) if value == u32::from(!on))
        );
    }
}

#[test]
fn locate_commands_belong_only_to_the_page_editor_and_respect_event_modifiers() {
    let mut h = Harness::accessible();
    h.ui.pages.get_mut(&1).unwrap().url = "https://pagina.invalid/".into();
    h.ui.model.apply(Action::panel(Panel::InPage));
    h.ui.editor = crate::model::visual::Editor::SEARCH;
    h.pass(vec![]);
    let editor = h.context.memory(|m| m.focused()).unwrap();
    h.pass(vec![Event::Text("neblina".into())]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Control(117, 0))
    ));
    assert_eq!(h.ui.model.find.query, "neblina");
    for (mods, code) in [(Modifiers::NONE, 111), (Modifiers::SHIFT, 112)] {
        assert!(matches!(h.key(Key::Enter, mods), Some(Command::Control(n, 0)) if n == code));
        assert_eq!(h.context.memory(|m| m.focused()), Some(editor));
    }
    assert!(h.key(Key::Enter, Modifiers::CTRL).is_none());
    h.ui.editor = crate::model::visual::Editor::SEARCH;
    h.pass(vec![]);
    h.pass(vec![
        Event::Ime(egui::ImeEvent::Commit("a".into())),
        key_event(Key::Enter, Modifiers::NONE, true),
    ]);
    assert!(!matches!(
        h.ui.command.take(),
        Some(Command::Control(111 | 112, 0))
    ));
}

#[test]
fn both_saved_session_buttons_describe_the_live_title_without_replacing_focus_ids() {
    let mut h = session_review_fixture();
    h.pass(vec![]);
    let names = ["Restaurar tudo", "Revisar"];
    let ids = names.map(|name| h.target(name));
    for title in ["Estudo", "Estudo revisto"] {
        h.ui.storage.profile.sessions[0].label = title.into();
        h.pass(vec![]);
        let expected = format!("Sessão 1 · {title}  ·  5");
        for (name, id) in names.into_iter().zip(ids) {
            assert_eq!(h.target(name), id);
            let node = &h.tree().nodes.iter().find(|(key, _)| *key == id).unwrap().1;
            assert_eq!(node.role(), egui::Role::Button);
            assert_eq!(node.description(), Some(expected.as_str()));
        }
    }
    assert!(h.ui.command.is_none());
}

#[test]
fn a_local_arrow_keeps_the_idle_geometry_and_does_not_replay_on_release() {
    let mut h = Harness::new();
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.ui.storage.profile.favorites = (0..8)
        .map(|n| panel_link(&format!("Item {n}"), 1))
        .collect();
    let doc =
        h.ui.board
            .collection(
                &h.ui.model,
                &h.ui.storage.profile,
                "",
                std::iter::empty(),
                &[],
                &[],
            )
            .unwrap();
    let start = doc.rows.iter().position(|r| r.run != 0).unwrap();
    let range = start..start + doc.rows[start].run as usize;
    let rows = &doc.rows[range.clone()];
    let view = crate::model::board::Viewport {
        panel: Panel::Bookmarks as u32,
        width: 280.,
        bottom: 145.,
        gap: 6.,
        button: 35.,
        ..Default::default()
    };
    let before = doc.list_plan(range.start, rows, view, |_, _| unreachable!());
    let moved = doc.list_plan(range.start, rows, view, |_, input| {
        input.current = 1;
        input.key = 7;
    });
    assert_eq!(moved.focus, 2);
    let after = doc.list_plan(range.start, rows, view, |last, _| assert_eq!(last.focus, 0));
    assert_eq!(after.focus, 0);
    assert!(after.positions(rows).eq(before.positions(rows)));
}

#[test]
fn the_short_search_limit_counts_characters_without_truncating_a_multiline_note() {
    let mut h = Harness::new();
    let text = "á".repeat(181);
    h.ui.model.apply(Action::panel(Panel::Search));
    h.ui.editor = crate::model::visual::Editor::SEARCH;
    h.pass(vec![]);
    h.pass(vec![Event::Text(text.clone())]);
    assert_eq!(h.ui.search, "á".repeat(180));
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.ui.editor = crate::model::visual::Editor::NOTE;
    h.pass(vec![]);
    h.pass(vec![Event::Text(text.clone())]);
    assert_eq!(h.ui.note, text);
    assert!(h.enter().is_none());
    assert!(h.ui.note.ends_with('\n'));
}

#[test]
fn scene_v4_keeps_the_node_stride_and_route_offsets_in_sync_with_blood() {
    use crate::model::visual::{Node, Route};
    use std::mem::{offset_of, size_of};
    assert_eq!(size_of::<Node>(), 96);
    assert_eq!(offset_of!(Node, bounds), 4);
    assert_eq!(offset_of!(Node, route), 88);
    assert_eq!(size_of::<Route>(), 8);
}

#[test]
fn a_cached_toolbar_updates_the_background_and_cursor_without_a_new_scene() {
    use crate::art::{bounds, ink};
    use egui::CursorIcon;
    let mut h = Harness::new();
    let toolbar = &h.ui.view.plan.toolbar;
    let toggle = bounds(toolbar.toggle.bounds);
    let back = bounds(toolbar.back.bounds);
    let address = bounds(toolbar.address);
    let builds = h.ui.view.scene.builds;
    let hover = ink(crate::model::visual::nevoa().tool.hot.fill);
    for (r, cursor) in [
        (toggle, CursorIcon::PointingHand),
        (back, CursorIcon::Default),
        (address, CursorIcon::Text),
    ] {
        let input = RawInput {
            events: vec![Event::PointerMoved(r.center())],
            ..Default::default()
        };
        let output = h.context.run_ui(input, |root| {
            h.ui.paint(root);
        });
        assert_eq!(output.platform_output.cursor_icon, cursor);
        let highlighted = |area| {
            output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(rect) if rect.rect == area && rect.fill == hover)
        })
        };
        assert_eq!(highlighted(toggle), r == toggle);
        assert!(!highlighted(back));
        assert_eq!(h.ui.view.scene.builds, builds);
        assert!(h.ui.command.is_none());
    }
}

#[test]
fn pinning_replaces_the_close_action_with_a_status_on_the_same_accessible_tab() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.pages.get_mut(&1).unwrap().title = "Página sintética".into();
    h.pass(vec![]);
    let id = h.target("Página sintética");
    assert_eq!(h.ui.act(Action(59, 1), true, false).accepted, 1);
    assert_eq!(h.ui.act(Action(op::PRESENT, 0), true, false).accepted, 1);
    h.pass(vec![]);
    assert_eq!(h.target("Aba 1"), id);
    let tab = &h.tree().nodes.iter().find(|(key, _)| *key == id).unwrap().1;
    assert_eq!(tab.description(), Some("Fixada"));
    assert!(tab.custom_actions().is_empty());
    assert!(tab.supports_action(Access::ShowContextMenu));
    h.pass(vec![assist(id, Access::CustomAction)]);
    assert!(h.ui.command.is_none());

    assert_eq!(h.ui.act(Action(op::PRESENT, 0), true, false).accepted, 1);
    assert_eq!(h.ui.act(Action(59, 1), true, false).accepted, 1);
    h.pass(vec![]);
    assert_eq!(h.target("Página sintética"), id);
    let tab = &h.tree().nodes.iter().find(|(key, _)| *key == id).unwrap().1;
    assert_eq!(tab.description(), None);
    assert_eq!(tab.custom_actions()[0].description, "Fechar aba");
    h.pass(vec![assist(id, Access::CustomAction)]);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Act(Action(op::CLOSE, 1)))
    ));
}

#[test]
fn a_hovered_workspace_keeps_the_current_background_and_its_own_action() {
    use crate::art::ink;
    let mut h = Harness::new();
    h.ui.model.apply(Action::panel(Panel::Spaces));
    h.pass(vec![]);
    let work = h.labels["Trabalho"];
    let look = &crate::model::board::theme().look;
    let input = RawInput {
        events: vec![Event::PointerMoved(work)],
        ..Default::default()
    };
    let output = h.context.run_ui(input, |root| {
        h.ui.paint(root);
    });
    let mut current = false;
    let mut hovered = false;
    for shape in &output.shapes {
        if let egui::Shape::Rect(rect) = &shape.shape
            && rect.rect.height() == 41.
            && rect.rect.left() >= h.ui.view.plan.panel.body.x
        {
            current |= rect.rect.bottom() < work.y && rect.fill == ink(look.selected.fill);
            hovered |= rect.rect.contains(work) && rect.fill == ink(look.choice.hover);
        }
    }
    assert!(current && hovered);
    assert!(h.ui.command.is_none());
    assert!(matches!(
        h.click(work.x, work.y),
        Some(Command::Act(Action(op::SPACE, 2)))
    ));
}

#[test]
fn a_note_link_is_an_action_even_while_the_primary_control_is_unavailable() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.notes.push(crate::store::Note {
        text: "Trecho sintético".into(),
        page: Some(panel_link("Leitura local", 1)),
        space: 1,
    });
    h.ui.model.apply(Action::panel(Panel::Notes));
    h.ui.note_request = Some(std::time::Instant::now());
    h.pass(vec![]);
    let link = h.target("Voltar ao trecho");
    let waiting = h.target("Lendo posição da página…");
    let node = |id| &h.tree().nodes.iter().find(|(key, _)| *key == id).unwrap().1;
    assert_eq!(node(link).role(), egui::Role::Button);
    assert_eq!(node(link).is_selected(), None);
    assert!(node(link).supports_action(Access::Click));
    assert!(node(waiting).is_disabled());
    assert_eq!(
        node(h.target("Excluir nota")).description(),
        Some("Trecho sintético")
    );
    h.pass(vec![assist(waiting, Access::Click)]);
    assert!(h.ui.command.is_none());
    h.ui.note_request = None;
    h.pass(vec![]);
    assert_eq!(h.target("Voltar ao trecho"), link);
    h.pass(vec![assist(link, Access::Click)]);
    assert!(
        matches!(h.ui.command.take(), Some(Command::Follow(page)) if page.title == "Leitura local")
    );
}

#[test]
fn alternating_session_heights_share_a_plan_and_skip_unavailable_actions() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.sessions = (0..256)
        .map(|i| crate::store::Research {
            label: format!("Grupo {i}"),
            pinned: 0,
            selected: 0,
            space: 1,
            pages: if i % 2 == 0 {
                Vec::new()
            } else {
                vec![panel_link("Sintética", 1)]
            },
        })
        .collect();
    h.ui.model.apply(Action::panel(Panel::Sessions));
    let doc =
        h.ui.board
            .collection(
                &h.ui.model,
                &h.ui.storage.profile,
                "",
                std::iter::empty(),
                &[],
                &[],
            )
            .unwrap();
    assert_eq!(
        doc.rows
            .iter()
            .filter(|r| r.run != 0)
            .map(|r| r.run)
            .collect::<Vec<_>>(),
        [256]
    );
    h.pass(vec![]);
    let first = h.target("Grupo 255  ·  1");
    h.pass(vec![assist(first, Access::Focus)]);
    for _ in 0..3 {
        assert!(h.key(Key::ArrowRight, Modifiers::NONE).is_none());
    }
    assert_eq!(h.focused_name(), Some("Revisar"));
    assert!(h.key(Key::ArrowDown, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Grupo 254  ·  0"));
    assert!(h.key(Key::End, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Grupo 0  ·  0"));
    assert!(h.key(Key::ArrowRight, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Excluir sessão"));
    assert!(h.enter().is_none());
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Confirmar exclusão"));
    assert!(h.key(Key::ArrowUp, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Excluir sessão"));
    assert!(h.ui.model.restore_review.is_none());
    assert_eq!(h.ui.storage.profile.sessions.len(), 256);
}

#[test]
fn panel_text_refreshes_without_invalidating_the_rail_or_toolbar() {
    let mut h = Harness::accessible();
    h.ui.pages.get_mut(&1).unwrap().url = "https://teste.invalid/".into();
    h.ui.model.apply(Action::panel(Panel::Agent));
    h.pass(vec![]);
    h.pass(vec![]);
    let before = (h.ui.view.plans, h.ui.view.scene.builds);
    h.target("Permitir ler a seleção uma vez");
    h.ui.selection = "Apenas um trecho sintético".into();
    h.ui.answer = "Uma resposta de exemplo".into();
    h.pass(vec![]);
    h.target("Remover seleção");
    assert_eq!(before, (h.ui.view.plans, h.ui.view.scene.builds));
    h.ui.selection.clear();
    h.ui.answer.clear();
    h.pass(vec![]);
    h.target("Permitir ler a seleção uma vez");
    assert_eq!(before, (h.ui.view.plans, h.ui.view.scene.builds));
}

#[test]
fn panel_composition_survives_passes_but_not_a_change_of_owner() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.favorites = vec![panel_link("Um", 1), panel_link("Dois", 1)];
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.pass(vec![]);
    let one = h.target("Um");
    let two = h.target("Dois");
    h.pass(vec![assist(two, Access::Focus)]);
    h.pass(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "ç".into(),
        active_range_chars: None,
    })]);
    assert!(h.enter().is_none());
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Dois"));
    h.pass(vec![assist(one, Access::Click)]);
    assert!(matches!(h.ui.command.take(), Some(Command::Follow(p)) if p.title == "Um"));
    h.pass(vec![assist(one, Access::Focus)]);
    assert!(matches!(h.enter(), Some(Command::Follow(p)) if p.title == "Um"));
}

#[test]
fn a_panel_uses_one_movement_and_never_replays_a_buffered_or_repeated_activation() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.favorites = vec![panel_link("Anterior", 1), panel_link("Recente", 1)];
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.pass(vec![]);
    let recent = h.target("Recente");
    h.pass(vec![assist(recent, Access::Focus)]);
    let before = h.ui.view.scene.interactions;
    for first in [Key::A, Key::ArrowDown] {
        for pressed in [true, false] {
            h.pass(vec![
                key_event(first, Modifiers::NONE, pressed),
                key_event(Key::Enter, Modifiers::NONE, pressed),
            ]);
            assert!(h.ui.command.is_none());
        }
    }
    assert_eq!(h.focused_name(), Some("Anterior"));
    assert_eq!(h.ui.view.scene.interactions, before);
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, true)]);
    assert!(matches!(h.ui.command.take(), Some(Command::Follow(p)) if p.title == "Anterior"));
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, true)]);
    assert!(h.ui.command.is_none());
    h.pass(vec![key_event(Key::Enter, Modifiers::NONE, false)]);
    assert!(h.key(Key::Space, Modifiers::CTRL).is_none());
}

#[test]
fn find_never_treats_an_intermediate_ime_enter_as_next_or_previous() {
    let mut h = Harness::accessible();
    h.ui.pages.get_mut(&1).unwrap().url = "https://local.invalid/".into();
    h.ui.model.apply(Action::panel(Panel::InPage));
    h.ui.editor = crate::model::visual::Editor::SEARCH;
    h.pass(vec![]);
    h.pass(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "cafe".into(),
        active_range_chars: None,
    })]);
    assert!(!matches!(
        h.ui.command.take(),
        Some(Command::Control(111 | 112, 0))
    ));
    assert!(!matches!(h.enter(), Some(Command::Control(111 | 112, 0))));
}

#[test]
fn a_panel_key_and_an_explicit_toolbar_click_keep_separate_targets() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.favorites = vec![panel_link("Página A", 1), panel_link("Página B", 1)];
    h.ui.model.apply(Action::panel(Panel::Bookmarks));
    h.pass(vec![]);
    let page = h.target("Página B");
    let rail = h.target("Expandir abas  ·  Ctrl+B");
    h.pass(vec![assist(page, Access::Focus)]);
    let before = h.ui.view.scene.interactions;
    h.pass(vec![
        key_event(Key::ArrowDown, Modifiers::NONE, true),
        assist(rail, Access::Click),
    ]);
    assert_eq!(h.ui.view.scene.interactions, before + 1);
    assert!(matches!(
        h.ui.command.take(),
        Some(Command::Act(Action(op::EXPAND, 1)))
    ));
    h.pass(vec![key_event(Key::ArrowDown, Modifiers::NONE, false)]);
    assert!(h.ui.command.is_none());
    assert_eq!(h.focused_name(), Some("Página A"));
    assert!(matches!(h.enter(), Some(Command::Follow(p)) if p.title == "Página A"));
}

#[test]
fn global_search_shares_one_view_but_keeps_source_boundaries_and_stable_tab_stops() {
    use egui::accesskit::Action as Access;
    let mut h = Harness::accessible();
    h.ui.storage.profile.notes = vec![crate::store::Note {
        text: "Leitura".into(),
        space: 1,
        page: None,
    }];
    h.ui.storage.profile.favorites = (0..96)
        .map(|i| panel_link(&format!("Destino {i:02}"), 1))
        .collect();
    h.ui.model.apply(Action::panel(Panel::Search));
    let doc =
        h.ui.board
            .collection(
                &h.ui.model,
                &h.ui.storage.profile,
                "",
                std::iter::empty(),
                &[],
                &[],
            )
            .unwrap();
    assert_eq!(doc.rows[0].run as usize, doc.rows.len());
    assert_eq!(doc.rows.iter().filter(|row| row.run != 0).count(), 1);
    h.pass(vec![]);
    let note = h.target("Leitura");
    let favorite = h.target("Destino 95");
    h.pass(vec![assist(note, Access::Focus)]);
    assert!(h.key(Key::End, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Leitura"));
    assert!(h.key(Key::Tab, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Destino 95"));
    assert!(h.key(Key::Home, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Destino 95"));
    assert_eq!(h.target("Destino 95"), favorite);
    assert!(h.key(Key::Tab, Modifiers::SHIFT).is_none());
    assert_eq!(h.focused_name(), Some("Leitura"));
    assert_eq!(h.target("Leitura"), note);
}

#[test]
fn rail_hits_change_rows_without_replanning_or_reindexing_the_workspace() {
    let mut h = long_rail();
    assert!(h.ui.model.apply(Action(op::EXPAND, 1)));
    h.pass(vec![]);
    let rail = &h.ui.view.plan.rail;
    let x = rail.tabs.x + 65.;
    let top = rail.tabs.y + rail.stride;
    let gap = top + rail.tabs.h + 0.5;
    let scans = h.ui.view.scans;
    let plans = h.ui.view.plans;
    h.pass(vec![Event::PointerMoved(pos2(x, top + 2.))]);
    let close = h.target("Fechar aba 2");
    let builds = h.ui.view.scene.builds;
    for offset in [2.5, 10., 20.25, 30.] {
        h.pass(vec![Event::PointerMoved(pos2(x + offset, top + offset))]);
        assert_eq!(h.target("Fechar aba 2"), close);
        assert_eq!(h.ui.view.scene.builds, builds);
    }
    h.pass(vec![Event::PointerMoved(pos2(x, gap))]);
    assert!(
        !h.tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Fechar aba 2"))
    );
    let idle = h.ui.view.scene.builds;
    h.pass(vec![]);
    assert_eq!(h.ui.view.scene.builds, idle);
    assert_eq!((h.ui.view.scans, h.ui.view.plans), (scans, plans));
    assert!(h.ui.command.is_none());
}

#[test]
fn removing_a_visible_background_tab_from_the_workspace_preserves_real_ids_on_reveal() {
    use egui::accesskit::Action as Access;
    let mut h = long_rail();
    assert!(h.ui.model.apply(Action(op::PRESENT, 0)));
    h.ui.pages.get_mut(&3).unwrap().title = "Origem".into();
    h.ui.pages.get_mut(&4).unwrap().title = "Vizinha".into();
    h.pass(vec![]);
    let id = h.target("Vizinha");
    let count = h.ui.model.tabs.len();
    assert_eq!(h.ui.act(Action(56, 3), true, false).accepted, 1);
    assert_eq!(h.ui.model.tabs.len(), count);
    assert_eq!(h.ui.model.active(), 1);
    h.pass(vec![]);
    assert_eq!(h.ui.view.plan.rail.total, 19);
    assert_eq!(h.ui.view.tab_id(&h.ui.model, 0), None);
    assert_eq!(h.ui.view.tab_id(&h.ui.model, 20), None);
    assert_eq!(h.ui.view.tab_id(&h.ui.model, 19), Some(21));
    assert_eq!(h.target("Vizinha"), id);
    assert!(
        !h.tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Origem"))
    );
    h.pass(vec![assist(id, Access::Focus)]);
    let scans = h.ui.view.scans;
    let plans = h.ui.view.plans;
    assert!(h.key(Key::End, Modifiers::NONE).is_none());
    assert!(matches!(
        h.enter(),
        Some(Command::Act(Action(op::SELECT, 21)))
    ));
    assert!(h.key(Key::Home, Modifiers::NONE).is_none());
    assert!(h.key(Key::ArrowDown, Modifiers::NONE).is_none());
    assert_eq!(h.focused_name(), Some("Vizinha"));
    assert!(matches!(
        h.enter(),
        Some(Command::Act(Action(op::SELECT, 4)))
    ));
    assert_eq!((h.ui.view.scans, h.ui.view.plans), (scans, plans));
}

#[test]
fn a_wheel_in_the_row_gap_scrolls_once_without_replanning_at_different_densities() {
    for (width, density, wide) in [
        (1220., 1., true),
        (1220., 1.25, true),
        (620., 1.5, false),
        (620., 2., false),
    ] {
        let mut h = long_rail();
        assert!(h.ui.model.apply(Action(op::EXPAND, 1)));
        let pass = |h: &mut Harness, events| {
            h.frame += 1;
            let mut input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0., 0.), vec2(width, 754.))),
                time: Some(h.frame as f64 / 30.),
                focused: true,
                events,
                ..Default::default()
            };
            let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            viewport.native_pixels_per_point = Some(density);
            let mut output = h.context.run_ui(input, |root| {
                h.ui.paint(root);
            });
            assert_eq!(output.pixels_per_point, density);
            h.tree = output.platform_output.accesskit_update.take();
            output.textures_delta.clear();
        };
        pass(&mut h, vec![]);
        let rail = &h.ui.view.plan.rail;
        assert_eq!(rail.wide != 0, wide);
        let gap = pos2(22., rail.tabs.y + (rail.tabs.h + rail.stride) / 2.);
        let before = (h.ui.view.scans, h.ui.view.plans);
        let builds = h.ui.view.scene.builds;
        let second = h.target("Aba 2");
        pass(
            &mut h,
            vec![
                Event::PointerMoved(gap),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -3.),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert_eq!(h.ui.rail_start, 1);
        assert_eq!((h.ui.view.scans, h.ui.view.plans), before);
        assert_eq!(
            h.ui.view.scene.builds,
            builds + 1,
            "width={width} density={density}"
        );
        assert_eq!(h.target("Aba 2"), second);
        assert!(
            !h.tree()
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Fechar aba 3"))
        );
        assert_eq!(h.ui.model.active(), 1);
        assert!(h.ui.command.is_none());
    }
}

#[test]
fn transferring_an_offscreen_background_tab_invalidates_the_ordinal_index() {
    let mut h = long_rail();
    assert!(h.ui.model.apply(Action(op::PRESENT, 0)));
    h.pass(vec![]);
    let first = h.ui.view.plan.rail.first;
    assert_eq!(h.ui.view.plan.rail.total, 20);
    assert!(first + h.ui.view.plan.rail.visible < 19);
    let before = h.ui.view.scans;
    assert_eq!(h.ui.act(Action(56, 20), true, false).accepted, 1);
    assert_eq!(h.ui.model.active(), 1);
    h.pass(vec![]);
    assert_eq!(h.ui.view.plan.rail.total, 19);
    assert_eq!(h.ui.view.scans, before + 1);
    assert_eq!(h.ui.view.tab_id(&h.ui.model, 19), Some(21));
    assert!(h.ui.view.tab_id(&h.ui.model, 20).is_none());
    h.pass(vec![]);
    assert_eq!(h.ui.view.scans, before + 1);
}
