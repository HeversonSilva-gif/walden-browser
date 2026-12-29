use crate::{
    art::*,
    media,
    model::{Action, Panel, SPACES},
    network,
    ui::{Command, Interface, primary},
};
use egui::{Align2, FontId, Rect, Sense, Ui, UiBuilder, pos2, vec2};

fn row(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
fn caption(ui: &mut Ui, text: &str) {
    let r = row(ui, 22.);
    line(ui, r, text, 12.5, DIM);
}
fn prose(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).color(MUTED).size(14.)).wrap());
}
fn entry(ui: &mut Ui, name: &str, buf: &mut String, hint: &str, multiline: bool, focus: bool) {
    let width = ui.available_width();
    let edit = if multiline {
        egui::TextEdit::multiline(buf)
            .desired_rows(5)
            .char_limit(12000)
    } else {
        egui::TextEdit::singleline(buf).char_limit(180)
    };
    let input = ui.add(
        edit.id(egui::Id::unique(name))
            .hint_text(hint)
            .text_color(FG)
            .desired_width(width - 21.)
            .font(FontId::proportional(14.5))
            .frame(
                egui::Frame::new()
                    .fill(BASE)
                    .corner_radius(10)
                    .inner_margin(10)
                    .stroke((1., LINE)),
            ),
    );
    if focus {
        input.request_focus();
    }
}
fn button(ui: &mut Ui, s: &str) -> bool {
    let r = row(ui, 35.);
    primary(ui, r, s)
}
fn split(ui: &mut Ui) {
    ui.add_space(5.);
    let r = row(ui, 1.);
    fill(ui, r, 0, LINE);
    ui.add_space(4.)
}

fn computer_usage(ui: &mut Ui, usage: &crate::resources::Reading) {
    egui::CollapsingHeader::new(
        egui::RichText::new("Uso do computador")
            .size(14.)
            .color(ACCENT),
    )
    .show(ui, |ui| {
        let ram = match usage.available_mib {
            Some(0) => "< 1 MiB".into(),
            Some(mib) if mib < 1024 => format!("{mib} MiB"),
            Some(mib) => format!("{:.2} GiB", mib as f64 / 1024.).replace('.', ","),
            None => "—".into(),
        };
        let cpu = usage
            .system_cpu
            .map(|pct| format!("{pct:.2}%").replace('.', ","))
            .unwrap_or_else(|| "Medindo…".into());
        for (name, value) in [("RAM disponível", ram), ("CPU total", cpu)] {
            let r = row(ui, 22.);
            label(ui, r.left_center(), Align2::LEFT_CENTER, name, 13., MUTED);
            label(ui, r.right_center(), Align2::RIGHT_CENTER, value, 14., FG);
        }
        caption(ui, "Inclui o Walden e os demais programas.");
    });
}

impl Interface {
    pub fn panel(&mut self, ui: &mut Ui, rect: Rect) {
        fill(ui, rect, 14, PANEL);
        edge(ui, rect, 14, LINE);
        let pair = [
            (Panel::Options, "Menu", "sliders"),
            (Panel::Notes, "Notas rápidas", "note"),
            (Panel::Shield, "Proteção", "shield"),
            (Panel::Agent, "Agente local", "spark"),
            (Panel::Bookmarks, "Favoritos", "bookmark"),
            (Panel::Sessions, "Sessões", "layers"),
            (Panel::Resources, "Recursos", "meter"),
            (Panel::Spaces, "Espaços", "profile"),
            (Panel::Search, "Buscar no Walden", "search"),
            (Panel::Updates, "Atualizações", "download"),
        ]
        .into_iter()
        .find(|(k, _, _)| self.model.show(*k))
        .unwrap();
        let (panel, title, ic) = pair;
        let head = rect.min + vec2(25., 27.);
        self.art.icon(ui, ic, head, 18., ACCENT);
        label(
            ui,
            head + vec2(18., -1.),
            Align2::LEFT_CENTER,
            title,
            18.,
            FG,
        );
        if self.art.tool(
            ui,
            area(rect.right() - 41., rect.top() + 11., 30., 30.),
            "close",
            "Fechar painel  ·  Esc",
            false,
            true,
        ) {
            self.open_panel(Panel::None);
        }
        let mut child = ui.new_child(UiBuilder::new().id_salt(("panel", panel as u32)).max_rect(
            area(
                rect.left() + 15.,
                rect.top() + 55.,
                rect.width() - 30.,
                rect.height() - 70.,
            ),
        ));
        child.spacing_mut().item_spacing = vec2(4., 6.);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.set_min_width(ui.available_width());
                match panel {
                    Panel::Options => self.options(ui),
                    Panel::Spaces => self.spaces(ui),
                    Panel::Notes => self.notes(ui),
                    Panel::Agent => self.agent(ui),
                    Panel::Shield => self.shield(ui),
                    Panel::Bookmarks | Panel::Search => self.find(ui, panel == Panel::Search),
                    Panel::Sessions => self.sessions(ui),
                    Panel::Resources => self.resources(ui),
                    Panel::Updates => self.updates_panel(ui),
                    Panel::None => (),
                }
            });
    }

    fn options(&mut self, ui: &mut Ui) {
        for (ico, name, cmd) in [
            ("search", "Buscar no Walden", Action::Panel(Panel::Search)),
            ("profile", "Trocar de espaço", Action::Panel(Panel::Spaces)),
            (
                "meter",
                "Recursos e abas  ·  Shift+Esc",
                Action::Panel(Panel::Resources),
            ),
            (
                "download",
                if self.updates.ready() {
                    "Atualização pronta"
                } else {
                    "Atualizações"
                },
                Action::Panel(Panel::Updates),
            ),
            ("focus", "Modo foco  ·  F11", Action::Focus),
            (
                "privacy",
                if self.model.session.presentation == 0 {
                    "Modo apresentação"
                } else {
                    "Sair da apresentação"
                },
                Action::Present,
            ),
        ] {
            let r = row(ui, 35.);
            if self.art.row(ui, r, ico, ico, name, false) {
                self.command = Some(Command::Act(cmd))
            }
        }
        split(ui);
        caption(ui, "Picture-in-Picture");
        prose(
            ui,
            "Clique com o botão direito sobre um vídeo e escolha Abrir em Picture-in-Picture.",
        );
        for (url, title) in [
            (network::ORBIT, "Órbita baixa"),
            (network::SATURN, "Os anéis de Saturno"),
        ] {
            let r = row(ui, 36.);
            if self.art.row(ui, r, title, "play", title, false) {
                self.command = Some(Command::Open(url.into()))
            }
        }
        split(ui);
        caption(
            ui,
            concat!("Walden ", env!("CARGO_PKG_VERSION"), "  ·  Alpha"),
        );
        prose(
            ui,
            "Versão experimental. Use apenas páginas de confiança. O salvamento de senhas está desativado.",
        );
    }
    fn updates_panel(&mut self, ui: &mut Ui) {
        let ver = row(ui, 36.);
        label(
            ui,
            ver.left_center(),
            Align2::LEFT_CENTER,
            "Walden",
            22.,
            FG,
        );
        caption(
            ui,
            &format!(
                "Versão {}  ·  Alpha  ·  Windows x64",
                crate::updates::VERSION
            ),
        );
        split(ui);
        let installed = self.updates.launcher.is_some();
        if !installed {
            prose(
                ui,
                "As atualizações estão disponíveis no pacote portátil com o perfil gravável. Abra o Walden.exe da pasta principal.",
            );
            return;
        }
        let report = self.updates.report.as_ref();
        let source = report
            .map(|r| r.source.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(if self.updates.github {
                "GitHub Releases"
            } else {
                "Pasta local"
            });
        caption(ui, "Canal de atualização");
        prose(ui, source);
        ui.add_space(5.);
        let title = if self.updates.busy {
            "Verificando a versão…".into()
        } else {
            match report.map(|r| r.kind.as_str()) {
                Some("ready") => format!(
                    "Versão {} pronta",
                    report
                        .and_then(|r| r.version.as_deref())
                        .unwrap_or_default()
                ),
                Some("current") => "Walden atualizado".into(),
                Some("recovered") => "Versão anterior restaurada".into(),
                Some("error") => "Verificação interrompida".into(),
                Some("empty") => "Sem pacote disponível".into(),
                _ => "Atualizações assinadas".into(),
            }
        };
        let r = row(ui, 29.);
        label(ui, r.left_center(), Align2::LEFT_CENTER, title, 16., ACCENT);
        if self.updates.busy {
            prose(
                ui,
                "Você pode continuar navegando. O Walden confere os arquivos antes de preparar a instalação.",
            );
        } else {
            prose(ui,report.map(|s|s.detail.as_str()).unwrap_or("Uma nova versão é preparada em segundo plano e testada quando você reabre o Walden."));
            ui.add_space(4.);
            if self.updates.ready() {
                if self.updates.confirm {
                    prose(
                        ui,
                        "O navegador fechará as abas. Guarde sessões, formulários e notas em edição antes de continuar.",
                    );
                    if button(ui, "Confirmar e reiniciar") {
                        self.command = Some(Command::RestartUpdated)
                    }
                    if ui.button("Continuar navegando").clicked() {
                        self.updates.confirm = false
                    }
                } else if button(ui, "Reiniciar e atualizar") {
                    self.updates.confirm = true
                }
            } else if button(ui, "Verificar agora") {
                self.command = Some(Command::CheckUpdates);
            }
        }
        split(ui);
        let mut automatic = !self.storage.profile.manual_updates;
        if ui
            .checkbox(&mut automatic, "Baixar atualizações automaticamente")
            .changed()
        {
            self.command = Some(Command::AutomaticUpdates(automatic));
        }
        prose(
            ui,
            if automatic {
                "O Walden verifica o canal a cada 12 horas enquanto está aberto."
            } else {
                "A verificação fica a seu critério. Uma versão já preparada será aplicada na próxima abertura."
            },
        );
        if !self.updates.github {
            ui.add_space(7.);
            prose(
                ui,
                "Para usar o GitHub Releases, coloque o canal.json assinado junto ao Walden.exe e reabra o navegador.",
            );
        }
    }
    fn spaces(&mut self, ui: &mut Ui) {
        prose(
            ui,
            "Cada espaço separa abas, notas, sessões e favoritos. Os sites compartilham a mesma sessão de navegação.",
        );
        ui.add_space(6.);
        for (i, space) in SPACES.iter().enumerate() {
            let n = i as u32 + 1;
            let r = row(ui, 41.);
            if self.art.row(
                ui,
                r,
                space,
                ["profile", "bag", "book"][i],
                space,
                self.model.session.space == n,
            ) {
                self.command = Some(Command::Act(Action::Space(n)))
            }
        }
    }
    fn notes(&mut self, ui: &mut Ui) {
        let focus = std::mem::take(&mut self.note_focus);
        entry(
            ui,
            &format!("draft-{}", self.model.session.space),
            &mut self.note,
            "Anote uma ideia…",
            true,
            focus,
        );
        if let Some(link) = &self.note_source {
            let time = link
                .seconds
                .map(|t| format!("  ·  {}", media::timestamp(t)))
                .unwrap_or_default();
            caption(ui, &format!("{}{}", link.title, time));
        } else {
            caption(
                ui,
                if self.home() {
                    "Nota sem página"
                } else {
                    "Inclui a página e a posição atual"
                },
            );
        }
        if let Some(delay) = self.note_wait() {
            ui.ctx().request_repaint_after(delay);
            ui.add_enabled_ui(false, |ui| button(ui, "Lendo posição da página…"));
        } else if button(ui, "Salvar nota") {
            self.command = Some(Command::SaveNote);
        }
        split(ui);
        let mut empty = true;
        for (i, note) in self.storage.profile.notes.iter().enumerate().rev() {
            if note.space != self.model.session.space {
                continue;
            }
            empty = false;
            let r = row(ui, 26.);
            line(
                ui,
                r.with_max_x(r.right() - 65.),
                note.page.as_ref().map_or("Nota pessoal", |p| &p.title),
                13.,
                DIM,
            );
            if self.art.tool(
                ui,
                r.with_min_x(r.right() - 25.),
                "close",
                "Excluir nota",
                false,
                true,
            ) {
                self.pending_delete = if self.pending_delete == Some(i) {
                    None
                } else {
                    Some(i)
                };
            }
            if self.pending_delete == Some(i) && button(ui, "Confirmar exclusão") {
                self.command = Some(Command::DeleteNote(i))
            }
            prose(ui, &note.text);
            if let Some(page) = &note.page {
                let r = row(ui, 33.);
                let text = page
                    .seconds
                    .map(|t| format!("Retomar em {}", media::timestamp(t)))
                    .unwrap_or_else(|| "Voltar ao trecho".into());
                if self
                    .art
                    .row(ui, r, &format!("note-{i}"), "link", &text, true)
                {
                    self.command = Some(Command::Follow(page.clone()))
                }
            }
            split(ui);
        }
        if empty {
            prose(ui, "As notas salvas neste espaço aparecem aqui.")
        }
    }
    fn agent(&mut self, ui: &mut Ui) {
        if self.model.session.presentation != 0 {
            prose(ui, "Saia do modo apresentação para conversar com o agente.");
            return;
        }
        caption(ui, "Ollama  ·  neste computador");
        entry(
            ui,
            "model",
            &mut self.storage.profile.agent_model,
            "Nome do modelo instalado",
            false,
            false,
        );
        prose(
            ui,
            "O agente recebe a pergunta e o trecho que você escolher. Ele não pode executar ações na página.",
        );
        entry(
            ui,
            &format!("prompt-{}", self.model.session.space),
            &mut self.agent_query,
            "O que você quer perguntar?",
            true,
            false,
        );
        if self.selection.is_empty() {
            if !self.home() && button(ui, "Permitir ler a seleção uma vez") {
                self.command = Some(Command::Read)
            }
        } else {
            caption(ui, "Trecho que será enviado");
            prose(ui, &self.selection);
            let r = row(ui, 29.);
            if self
                .art
                .row(ui, r, "clear", "close", "Remover seleção", false)
            {
                self.selection.clear()
            }
        }
        if self.busy {
            prose(ui, "Aguardando resposta do modelo…")
        } else if button(ui, "Enviar ao modelo local") {
            self.command = Some(Command::Ask)
        }
        if !self.answer.is_empty() {
            split(ui);
            prose(ui, &self.answer)
        }
    }

    fn shield(&mut self, ui: &mut Ui) {
        if self.home() {
            prose(
                ui,
                "Abra uma página para ver os bloqueios e ajustar a proteção deste site.",
            );
            return;
        }
        let url = url::Url::parse(&self.active().url).ok();
        let host = url.as_ref().and_then(|u| u.host_str()).unwrap_or_default();
        let off = self.storage.profile.exceptions.iter().any(|s| s == host);
        caption(ui, host);
        let r = row(ui, 52.);
        label(
            ui,
            r.left_center(),
            Align2::LEFT_CENTER,
            self.active().blocked,
            38.,
            ACCENT,
        );
        prose(ui, "Requisições bloqueadas nesta página");
        split(ui);
        if button(
            ui,
            if off {
                "Ativar neste site"
            } else {
                "Desativar neste site"
            },
        ) {
            self.command = Some(Command::Shield)
        }
        prose(
            ui,
            "O ajuste recarrega esta página. O filtro de rede usa a biblioteca do Brave com uma lista local reduzida.",
        );
        split(ui);
        prose(
            ui,
            "Câmera, microfone e localização ficam bloqueados nesta versão.",
        );
    }
    fn find(&mut self, ui: &mut Ui, global: bool) {
        let focus = std::mem::take(&mut self.search_focus);
        entry(
            ui,
            "find",
            &mut self.search,
            "Pesquisar neste espaço",
            false,
            focus,
        );
        let q = self.search.trim().to_lowercase();
        let mut matches = 0;
        if global {
            caption(ui, "Abas");
            for t in self.model.current() {
                let p = &self.pages[&t.id];
                if !format!("{} {}", p.label(), p.url)
                    .to_lowercase()
                    .contains(&q)
                {
                    continue;
                }
                matches += 1;
                let r = row(ui, 34.);
                if self
                    .art
                    .row(ui, r, &format!("ta{}", t.id), "globe", p.label(), false)
                {
                    self.command = Some(Command::Act(Action::Select(t.id)))
                }
            }
            caption(ui, "Notas");
            for n in self.storage.profile.notes.iter().rev().filter(|n| {
                n.space == self.model.session.space && n.text.to_lowercase().contains(&q)
            }) {
                matches += 1;
                let r = row(ui, 35.);
                if self.art.row(ui, r, "note", "note", &n.text, false) {
                    self.command = Some(if let Some(p) = &n.page {
                        Command::Follow(p.clone())
                    } else {
                        Command::Act(Action::Panel(Panel::Notes))
                    });
                }
            }
            caption(ui, "Favoritos");
        }
        for page in self
            .storage
            .profile
            .favorites
            .iter()
            .rev()
            .filter(|p| p.space == self.model.session.space)
        {
            if !format!("{} {}", page.title, page.url)
                .to_lowercase()
                .contains(&q)
            {
                continue;
            }
            matches += 1;
            let r = row(ui, 36.);
            if self.art.row(ui, r, &page.url, "star", &page.title, false) {
                self.command = Some(Command::Follow(page.clone()))
            }
        }
        if matches == 0 {
            prose(
                ui,
                if q.is_empty() {
                    "Use Ctrl+D em uma página para guardá-la."
                } else {
                    "Nenhum resultado neste espaço."
                },
            )
        }
    }
    fn sessions(&mut self, ui: &mut Ui) {
        entry(
            ui,
            "session",
            &mut self.session_label,
            "Nome da sessão",
            false,
            false,
        );
        if button(ui, "Guardar abas deste espaço") {
            self.command = Some(Command::SaveSession)
        }
        prose(
            ui,
            "As sessões guardam os endereços e a posição de leitura. Ao restaurar, as páginas carregam conforme você abre as abas.",
        );
        split(ui);
        for (i, entry) in self.storage.profile.sessions.iter().enumerate().rev() {
            if entry.space != self.model.session.space {
                continue;
            }
            let r = row(ui, 38.);
            if self.art.row(
                ui,
                r.with_max_x(r.right() - 31.),
                "saved",
                "folder",
                &format!("{}  ·  {}", entry.label, entry.pages.len()),
                false,
            ) {
                self.command = Some(Command::Restore(i));
            }
            if self.art.tool(
                ui,
                r.with_min_x(r.right() - 30.),
                "close",
                "Excluir sessão",
                false,
                true,
            ) {
                self.pending_delete = if self.pending_delete == Some(i) {
                    None
                } else {
                    Some(i)
                };
            }
            if self.pending_delete == Some(i) && button(ui, "Confirmar exclusão") {
                self.command = Some(Command::RemoveSession(i))
            }
        }
    }
    fn resources(&mut self, ui: &mut Ui) {
        let usage = crate::resources::recent();
        let processes = if usage.processes == 1 {
            "1 processo".to_string()
        } else {
            format!("{} processos", usage.processes)
        };
        let header = row(ui, 20.);
        label(
            ui,
            header.left_center(),
            Align2::LEFT_CENTER,
            "RAM privada",
            13.,
            MUTED,
        );
        label(
            ui,
            header.right_center(),
            Align2::RIGHT_CENTER,
            "CPU do Walden",
            13.,
            MUTED,
        );
        let r = row(ui, 37.);
        label(
            ui,
            r.left_center(),
            Align2::LEFT_CENTER,
            if usage.processes == 0 {
                "Indisponível".to_string()
            } else if usage.mib == 0 {
                "< 1 MiB".to_string()
            } else {
                format!("{} MiB", usage.mib)
            },
            24.,
            ACCENT,
        );
        let cpu = match usage.cpu {
            Some(percent) => format!("{percent:.2}%").replace('.', ","),
            None if usage.partial => "—".into(),
            None => "Medindo…".into(),
        };
        label(
            ui,
            r.right_center(),
            Align2::RIGHT_CENTER,
            cpu,
            if usage.cpu.is_some() { 24. } else { 16. },
            ACCENT,
        );
        if usage.partial {
            caption(ui, "Leitura parcial dos processos do Walden");
        }
        let tabs = self.model.tabs.len();
        let noun = if tabs == 1 { "aba" } else { "abas" };
        let videos = 25 - self.model.slots();
        caption(
            ui,
            &format!("{processes}  ·  {tabs} {noun}  ·  PiP {videos}/25"),
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(2));
        computer_usage(ui, &usage);
        split(ui);
        let active = self.model.active();
        let pages = self.model.tabs.iter().filter_map(|t| {
            let info = &self.pages[&t.id];
            let eligible = t.sleeping == 0 && t.floating == 0 && t.id != active;
            (!info.url.is_empty()).then_some((t, info, eligible))
        });
        if pages.clone().any(|(_, _, eligible)| eligible) {
            prose(
                ui,
                "Suspender fecha o conteúdo da aba. Formulários não enviados serão perdidos. A página recarrega quando você voltar.",
            );
        } else {
            caption(ui, "Nenhuma aba disponível para suspender.");
        }
        for (t, info, eligible) in pages {
            let r = row(ui, 35.);
            line(ui, r.with_max_x(r.right() - 88.), info.label(), 14., MUTED);
            let text = if eligible {
                "Suspender"
            } else if t.sleeping != 0 {
                "Suspensa"
            } else if t.floating != 0 {
                "PiP"
            } else {
                "Ativa"
            };
            let b = r.with_min_x(r.right() - 85.);
            if eligible && tap(ui, ("sleep", t.id), b).clicked() {
                self.command = Some(Command::Act(Action::Sleep(t.id)))
            }
            label(
                ui,
                pos2(b.right() - 4., b.center().y),
                Align2::RIGHT_CENTER,
                text,
                13.,
                if eligible { ACCENT } else { DIM },
            );
        }
    }
}
