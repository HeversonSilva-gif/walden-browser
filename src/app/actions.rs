use super::*;

impl Browser {
    pub(super) fn capture_note(&mut self, id: Id, index: Option<u32>) {
        self.ui.note_source = self.link(id);
        self.ui.note_request = None;
        if let (Some(page), Some(link)) = (self.views.get(&id), self.ui.note_source.as_mut()) {
            // An earlier video's timestamp is not a fallback for this request.
            link.seconds = None;
            let request = Instant::now();
            self.ui.note_request = Some(request);
            page.capture(link.clone(), Capture::Note(request), index);
        }
    }

    pub(crate) fn capture(&self, id: Id, kind: Capture, index: Option<u32>) {
        if let (Some(page), Some(link)) = (self.views.get(&id), self.link(id)) {
            page.capture(link, kind, index)
        }
    }

    pub(super) fn captured(&mut self, id: Id, generation: u64, kind: Capture, link: Link) {
        if matches!(&kind, Capture::Note(request) if self.ui.note_request != Some(*request)) {
            return;
        }
        let valid = self
            .views
            .get(&id)
            .is_some_and(|p| p.generation() == generation);
        if valid && let Some(info) = self.ui.pages.get_mut(&id) {
            info.position = link.scroll;
            info.seconds = link.seconds;
        }
        match kind {
            Capture::Sample if valid => {
                if let Some(check) = self.test.as_mut() {
                    if let Some(seconds) = link.seconds {
                        check.samples.insert(id, seconds);
                    }
                }
            }
            Capture::Note(_) => {
                self.ui.note_request = None;
                if valid && id == self.ui.model.active() && self.ui.model.show(Panel::Notes) {
                    self.ui.note_source = Some(link);
                }
            }
            Capture::Favorite if valid => {
                if !self
                    .ui
                    .storage
                    .profile
                    .favorites
                    .iter()
                    .any(|p| p.url == link.url && p.space == link.space)
                {
                    self.ui.storage.profile.favorites.push(link);
                    self.ui.save();
                }
            }
            Capture::Session(serial, index) => {
                if let Some((n, session, pending)) = &mut self.pending_session
                    && *n == serial
                {
                    if valid {
                        session.pages[index] = link
                    }
                    *pending = pending.saturating_sub(1);
                    self.finish_session();
                }
            }
            _ => (),
        }
    }
    fn finish_session(&mut self) {
        if self.pending_session.as_ref().is_some_and(|p| p.2 == 0) {
            let (_, s, _) = self.pending_session.take().unwrap();
            if !s.pages.is_empty() {
                if s.space == self.ui.model.session.space {
                    self.ui.session_label.clear();
                }
                self.ui.storage.profile.sessions.push(s);
                self.ui.save();
            }
        }
    }
    fn session(&mut self) {
        let ids = self
            .ui
            .model
            .current()
            .filter_map(|t| self.link(t.id).map(|l| (t.id, l)))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            self.ui.toast("Abra uma página para salvar a sessão.");
            return;
        }
        let title = self.ui.session_label.trim();
        let label = if title.is_empty() {
            format!("Sessão {}", self.ui.storage.profile.sessions.len() + 1)
        } else {
            title.to_owned()
        };
        self.save_serial += 1;
        let selected = ids
            .iter()
            .position(|(id, _)| *id == self.ui.model.active())
            .unwrap_or(0);
        let mut pages = Vec::with_capacity(ids.len());
        let mut pending = 0;
        for (index, (id, link)) in ids.into_iter().enumerate() {
            pages.push(link.clone());
            if let Some(view) = self.views.get(&id) {
                pending += 1;
                view.capture(link, Capture::Session(self.save_serial, index), None)
            }
        }
        self.pending_session = Some((
            self.save_serial,
            Research {
                space: self.ui.model.session.space,
                label,
                pages,
                selected,
            },
            pending,
        ));
        self.finish_session();
    }
    fn restore(&mut self, events: &ActiveEventLoop, index: usize) {
        let Some(s) = self.ui.storage.profile.sessions.get(index).cloned() else {
            return;
        };
        if s.space != self.ui.model.session.space
            || !s
                .pages
                .iter()
                .all(|p| p.space == s.space && Url::parse(&p.url).is_ok_and(|u| model::web_url(&u)))
        {
            self.ui.toast("Esta sessão contém endereços inválidos.");
            return;
        }
        self.revoke(self.ui.model.active());
        let Some(ids) = self.ui.model.restore(s.pages.len(), s.selected) else {
            self.ui.toast("Não foi possível restaurar a sessão.");
            return;
        };
        for (id, p) in ids.into_iter().zip(s.pages) {
            self.ui.pages.insert(
                id,
                Info {
                    title: p.title,
                    url: p.url,
                    position: p.scroll,
                    seconds: p.seconds,
                    ..Default::default()
                },
            );
        }
        let id = self.ui.model.active();
        self.ui.rail_start = self
            .ui
            .model
            .current()
            .position(|t| t.id == id)
            .unwrap_or(0);
        if let Some(link) = self.link(id) {
            self.go(events, link);
        }
    }
    pub(super) fn panel_action(&mut self, events: &ActiveEventLoop, cmd: Command) {
        let id = self.ui.model.active();
        match cmd {
            Command::CheckUpdates => {
                self.ui.updates.check(&self.waker.0, true);
            }
            Command::AutomaticUpdates(enabled) => {
                self.ui.storage.profile.manual_updates = !enabled;
                self.ui
                    .updates
                    .schedule(enabled, self.ui.storage.profile.last_update_check);
                self.ui.save();
            }
            Command::RestartUpdated => {
                if self.ui.model.show(Panel::Updates)
                    && self.ui.updates.ready()
                    && self.ui.updates.confirm
                    && let Some(exe) = self.ui.updates.launcher.clone()
                {
                    self.restart = Some(exe);
                    events.exit();
                }
            }
            Command::Favorite => {
                let url = self.ui.active().url.clone();
                let space = self.ui.model.session.space;
                if self.ui.favorite() {
                    self.ui
                        .storage
                        .profile
                        .favorites
                        .retain(|p| p.url != url || p.space != space);
                    self.ui.save();
                } else {
                    self.capture(id, Capture::Favorite, None)
                }
            }
            Command::SaveNote => {
                if self.ui.note_wait().is_some() {
                    self.ui
                        .toast("Lendo a posição da página. A nota continua em edição.");
                    return;
                }
                let text = self.ui.note.trim();
                if text.is_empty() {
                    self.ui.toast("Escreva algo antes de salvar.");
                    return;
                }
                let page = self.ui.note_source.clone();
                let space = page
                    .as_ref()
                    .map_or(self.ui.model.session.space, |p| p.space);
                self.ui.storage.profile.notes.push(Note {
                    text: text.to_owned(),
                    page,
                    space,
                });
                self.ui.note.clear();
                self.ui.pending_delete = None;
                self.ui.save();
                self.capture_note(id, None);
            }
            Command::DeleteNote(i) => {
                if i < self.ui.storage.profile.notes.len() {
                    self.ui.storage.profile.notes.remove(i);
                    self.ui.pending_delete = None;
                    self.ui.save();
                }
            }
            Command::SaveSession => self.session(),
            Command::Restore(i) => self.restore(events, i),
            Command::RemoveSession(i) => {
                if i < self.ui.storage.profile.sessions.len() {
                    self.ui.storage.profile.sessions.remove(i);
                    self.ui.pending_delete = None;
                    self.ui.save();
                }
            }
            Command::Shield => {
                let Ok(url) = Url::parse(&self.ui.active().url) else {
                    return;
                };
                let Some(host) = url.host_str() else { return };
                if self.ui.model.tab(id).is_some_and(|t| t.floating == 1) {
                    self.ui.toast("Devolva o vídeo à aba antes de recarregar.");
                    return;
                }
                let list = &mut self.ui.storage.profile.exceptions;
                if let Some(index) = list.iter().position(|s| s == host) {
                    list.remove(index);
                } else {
                    list.push(host.to_owned())
                }
                self.shield.exceptions.replace(list.clone());
                self.ui.save();
                self.perform(events, Command::Reload)
            }
            Command::Read => {
                if let Some(p) = self.views.get(&id)
                    && self.ui.model.apply(Action::Grant(id))
                    && self.ui.model.apply(Action::Consume(id))
                {
                    self.rev = self.rev.wrapping_add(1);
                    p.selection(self.rev)
                }
            }
            Command::Ask => {
                let model = self.ui.storage.profile.agent_model.trim().to_owned();
                let query = self.ui.agent_query.trim().to_owned();
                if self.ui.busy
                    || !self.ui.model.show(Panel::Agent)
                    || self.ui.model.session.presentation != 0
                {
                    return;
                }
                if !agent::valid_model(&model) || query.is_empty() {
                    self.ui.answer = "Preencha o nome do modelo local e a pergunta.".into();
                    return;
                }
                let selection = std::mem::take(&mut self.ui.selection);
                self.ui.save();
                self.rev = self.rev.wrapping_add(1);
                let rev = self.rev;
                self.ui.busy = true;
                self.ui.answer.clear();
                let proxy = self.waker.0.clone();
                std::thread::spawn(move || {
                    let answer = agent::ask(&model, &query, &selection);
                    let _ = proxy.send_event(Wake::Answer(id, rev, answer));
                });
            }
            _ => unreachable!("comando já consumido"),
        }
    }

    pub(super) fn return_pip(&mut self, id: Id) {
        if let Some(p) = self.views.get_mut(&id) {
            if let Err(e) = p.return_pip(&self.shell.window) {
                self.ui.toast(e);
                return;
            }
            self.ui.model.apply(Action::Return(id));
            self.sync();
        }
        self.shell.window.request_redraw();
    }

    pub(super) fn float(&mut self, events: &ActiveEventLoop, id: Id, ok: bool) {
        if !ok {
            self.ui
                .toast("Não encontrei um vídeo compatível neste ponto.");
            return;
        }
        if !self.ui.model.apply(Action::Detach(id)) {
            if let Some(p) = self.views.get(&id) {
                p.script(media::RESTORE)
            }
            self.ui.toast("Já há 25 vídeos flutuantes.");
            return;
        }
        let offset = 24 - self.ui.model.slots();
        if let Some(p) = self.views.get_mut(&id) {
            if let Err(e) = p.open_pip(events, &self.shell.window, offset) {
                self.return_pip(id);
                self.ui.toast(e);
            } else if self.ui.model.session.presentation != 0
                && let Some(win) = &p.pip
            {
                win.set_title("Walden  ·  Vídeo");
            }
        }
    }
    pub(super) fn show_context(
        &mut self,
        events: &ActiveEventLoop,
        id: Id,
        at: PhysicalPosition<f64>,
        index: Option<u32>,
    ) {
        let Some(page) = self.views.get(&id) else {
            return;
        };
        let mut items = vec![];
        if index.is_some() {
            if page.pip.is_some() {
                items.push((Menu::Return, "Voltar vídeo à aba"))
            } else {
                items.push((Menu::Pip, "Abrir em Picture-in-Picture"))
            }
            items.extend([
                (Menu::Play, "Reproduzir ou pausar"),
                (Menu::Mute, "Ativar ou silenciar o áudio"),
                (Menu::Note, "Anotar este momento"),
            ]);
        } else {
            items.extend([
                (Menu::Note, "Criar nota desta página"),
                (Menu::Back, "Voltar"),
                (Menu::Reload, "Recarregar"),
            ]);
        }
        items.push((Menu::Copy, "Copiar endereço da página"));
        let chosen = if let Some(test) = &mut self.test {
            test.context(index)
        } else {
            desktop::menu(&page.window, at, &items)
        };
        match chosen {
            Some(Menu::Pip) if self.ui.model.slots() == 0 => {
                self.ui.toast("Já há 25 vídeos flutuantes.")
            }
            Some(Menu::Pip) => {
                if let Some(ix) = index {
                    page.begin_pip(ix)
                }
            }
            Some(Menu::Play | Menu::Mute) => page.script(media::control(
                index.unwrap_or(0),
                chosen == Some(Menu::Mute),
            )),
            Some(Menu::Return) => {
                self.return_pip(id);
                self.act(events, Action::Select(id))
            }
            Some(Menu::Note) => {
                if !self.ui.note.is_empty() {
                    self.ui
                        .toast("Há uma nota em edição. O vínculo atual foi mantido.");
                    if !self.ui.model.show(Panel::Notes) {
                        self.act(events, Action::Panel(Panel::Notes))
                    }
                    return;
                }
                if self.ui.model.active() != id {
                    self.act(events, Action::Select(id))
                }
                if !self.ui.model.show(Panel::Notes) {
                    self.ui.note_index = index;
                    self.act(events, Action::Panel(Panel::Notes))
                } else {
                    self.capture_note(id, index)
                }
            }
            Some(Menu::Back) => self.perform(events, Command::History(-1)),
            Some(Menu::Reload) => self.perform(events, Command::Reload),
            Some(Menu::Copy) => {
                if let Some(link) = self.link(id) {
                    self.shell.gui.copy_text(link.url)
                }
            }
            _ => (),
        }
    }
}
