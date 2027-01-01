use super::*;
use crate::{
    model::library::{self, Facts},
    model::pagina_imagem,
    store::{Edit, MAX_PERMISSIONS, PermissionRule, Profile},
};

const LIBRARY_ERROR: &str = "Não foi possível gravar no perfil local.";

impl Browser {
    pub(super) fn capture_note(&mut self, id: Id, hit: Option<u64>) {
        self.ui.note_source = self.link(id);
        self.ui.note_request = None;
        if let (Some(page), Some(link)) = (self.views.get(&id), self.ui.note_source.as_mut())
            && page.can_sample(link)
        {
            // An earlier video's timestamp is not a fallback for this request.
            link.seconds = None;
            link.video = None;
            let request = Instant::now();
            self.ui.note_request = Some(request);
            page.capture(link.clone(), Capture::Note(request, hit));
        }
    }

    pub(crate) fn capture(&self, id: Id, kind: Capture) {
        if let (Some(page), Some(link)) = (self.views.get(&id), self.link(id))
            && page.can_sample(&link)
        {
            page.capture(link, kind)
        }
    }

    pub(super) fn remember_position(&mut self, id: Id, link: &Link) {
        if let Some(info) = self.ui.pages.get_mut(&id) {
            self.ui.model.journal_dirty = true;
            info.position = link.scroll;
            info.seconds = link.seconds;
            info.video = link.video;
        }
    }

    pub(super) fn captured(
        &mut self,
        events: &ActiveEventLoop,
        id: Id,
        generation: u64,
        kind: Capture,
        mut link: Link,
    ) {
        let model = &self.ui.model;
        let reply = self.reply(id, generation);
        let stable = self.views.get(&id).is_some_and(|p| p.can_sample(&link));
        let mut idle = domain::Save::default();
        let (mut plan, mut rows): (_, &mut [domain::SessionRow]) = (&mut idle, &mut []);
        let mut session_page = None;
        let mut facts = domain::CaptureFacts {
            source_space: link.space,
            unsettled: (!stable).into(),
            ..Default::default()
        };
        match kind {
            Capture::Inspect(ticket, risk, pedido_ns) => {
                self.inspect(
                    events,
                    model::leaving::Event {
                        kind: 2,
                        id,
                        generation,
                        ticket,
                        risk: if stable { risk } else { 8 },
                        // A hora veio do pedido (a chamada do probe), não da
                        // chegada: a janela do gate mede a demora real.
                        now_ns: pedido_ns,
                        ..Default::default()
                    },
                    Some(link),
                );
                return;
            }
            Capture::Sample(_) => {
                if stable
                    && generation == reply.current_generation
                    && let (Some(test), Some(seconds)) = (self.test.as_mut(), link.seconds)
                {
                    test.samples.insert(id, seconds);
                    self.remember_position(id, &link);
                }
                return;
            }
            Capture::Note(request, _) => {
                facts.kind = 2;
                facts.same_request = (self.ui.note_request == Some(request)).into();
                facts.note_expired = self.ui.note_wait().is_none().into();
            }
            Capture::Favorite(ticket) => {
                use std::collections::hash_map::Entry;
                let Entry::Occupied(slot) = self.pending_favorites.entry((link.space, link.url))
                else {
                    return;
                };
                if *slot.get() != (id, ticket) {
                    return;
                }
                let (key, _) = slot.remove_entry();
                facts.kind = 3;
                facts.same_request = 1;
                facts.owner = model.tab(id).map_or(0, |tab| tab.space);
                let favorites = &self.ui.storage.profile.favorites;
                facts.bookmarked = library::favorite_indices(favorites, &key)
                    .next()
                    .is_some()
                    .into();
                link.url = key.1;
            }
            Capture::Session(serial, index) => {
                let Some(save) = &mut self.pending_session else {
                    return;
                };
                facts.kind = 4;
                facts.serial = serial;
                facts.index = index as u64;
                plan = &mut save.plan;
                rows = &mut save.rows;
                session_page = save.pages.get_mut(index);
            }
        }
        let result = domain::capture(
            &model.session,
            reply,
            facts,
            plan,
            rows,
            model.tab(reply.id).is_some(),
        );
        if result.update_position != 0 {
            if let Some(page) = session_page {
                (page.scroll, page.seconds, page.video) = (link.scroll, link.seconds, link.video);
            }
            self.remember_position(id, &link);
        }
        if result.release_note != 0 {
            self.ui.note_request = None;
        }
        if result.bind_note != 0 {
            self.ui.note_source = Some(link);
        } else if result.add_favorite != 0 {
            self.commit(|p| &mut p.favorites, Edit::Append { record: link });
        } else if result.commit != 0 {
            self.finish_session(result.clear_label != 0);
        }
    }

    fn commit<T>(&mut self, collection: fn(&mut Profile) -> &mut Vec<T>, edit: Edit<T>) -> bool {
        if self.ui.storage.commit(collection, edit).is_err() {
            self.ui.toast(LIBRARY_ERROR);
            return false;
        }
        // Qualquer edição do perfil muda os índices da lista: a confirmação
        // de exclusão pendente passa a apontar para outro favorito. Só pode
        // sobreviver a um commit de perfil falho.
        self.ui.pending_delete = None;
        true
    }

    pub(super) fn finish_session(&mut self, clear_label: bool) {
        let Some(save) = self.pending_session.take() else {
            return;
        };
        let unchanged = self.ui.session_label.trim() == save.label;
        let record = Research {
            label: save.label,
            space: save.plan.space,
            selected: save.plan.selected as usize,
            pinned: save.plan.pinned as usize,
            pages: save.pages,
        };
        if self.commit(|p| &mut p.sessions, Edit::Append { record }) && clear_label && unchanged {
            self.ui.session_label.clear();
        }
    }

    fn note_action(&mut self, kind: u32, index: usize) {
        let record = self.ui.storage.profile.notes.get(index);
        let page = record.and_then(|n| n.page.as_ref());
        let event = library::NoteEvent {
            kind,
            index: index as u64,
            owner: record.map_or(0, |n| n.space),
            written: (!self.ui.note.is_empty()).into(),
            linked: page.is_some().into(),
            page_space: page.map_or(0, |p| p.space),
            available: (!self.ui.home()).into(),
        };
        let plan = self.ui.model.edit_note(event);
        self.ui.pending_delete = None;
        if plan.load != 0 || plan.unlink != 0 || plan.clear != 0 {
            self.ui.note_request = None;
            self.ui.note_source = None;
        }
        if plan.load != 0
            && let Some(note) = record
        {
            self.ui.note.clone_from(&note.text);
            self.ui.note_source.clone_from(&note.page);
        }
        if plan.clear != 0 {
            self.ui.note.clear();
        }
        if plan.capture != 0 {
            self.capture_note(self.ui.model.active(), None);
        }
        if plan.focus != 0 {
            self.ui.editor = model::visual::Editor::NOTE;
        }
    }

    fn library_command(
        &mut self,
        events: &ActiveEventLoop,
        cmd: Command,
    ) -> std::result::Result<(), String> {
        let model = &self.ui.model;
        let state = &model.session;
        let id = model.active();
        let profile = &self.ui.storage.profile;
        match cmd {
            Command::Control(op::BOOKMARK, _) => {
                let url = &self.ui.active().url;
                if url == "about:blank" {
                    return Ok(());
                }
                let key = (state.space, url.clone());
                self.pending_favorites.remove(&key);
                let indices: Vec<_> = library::favorite_indices(&profile.favorites, &key).collect();
                let mut facts = Facts {
                    kind: op::BOOKMARK,
                    source: key.0,
                    count: indices.len() as u64,
                    empty: url.is_empty().into(),
                    ..Default::default()
                };
                let mut target = None;
                if indices.is_empty()
                    && let Some(page) = self.views.get(&id)
                    && let Some(link) = self.link(id)
                {
                    facts.owner = link.space;
                    facts.live = 1;
                    facts.ready = page.can_sample(&link).into();
                    target = Some((page, link));
                }
                let (result, _) = library::plan(state, facts, &[])?;
                let edit = match (result.edit, target) {
                    (library::REMOVE, None) => Edit::Remove { indices },
                    (library::CAPTURE, Some((page, link))) => {
                        let ticket = model::document::token();
                        self.pending_favorites.insert(key, (id, ticket));
                        page.capture(link, Capture::Favorite(ticket));
                        return Ok(());
                    }
                    (library::APPEND, Some((_, link))) => Edit::Append { record: link },
                    _ => return Err(LIBRARY_ERROR.into()),
                };
                self.commit(|p| &mut p.favorites, edit);
            }
            Command::Control(op::SAVE_NOTE, _) => {
                let edit = library::note(
                    model,
                    &profile.notes,
                    &self.ui.note,
                    self.ui.note_source.as_ref(),
                    self.ui.note_wait().is_some(),
                )?;
                if self.commit(|p| &mut p.notes, edit) {
                    self.note_action(49, 0)
                }
            }
            Command::Control(
                kind @ (op::REMOVE_NOTE | op::REMOVE_SESSION | op::REMOVE_FAVORITE),
                index,
            ) => {
                let index = index as usize;
                let note = kind == op::REMOVE_NOTE;
                let favorite = kind == op::REMOVE_FAVORITE;
                let mut facts = Facts {
                    kind,
                    index: index as u64,
                    ..Default::default()
                };
                if note {
                    facts.owner = profile.notes.get(index).map_or(0, |n| n.space);
                    facts.editing = model.sheet().editing;
                } else if favorite {
                    facts.owner = profile.favorites.get(index).map_or(0, |f| f.space);
                    facts.count = profile.favorites.len() as u64;
                } else {
                    facts.owner = profile.sessions.get(index).map_or(0, |s| s.space);
                }
                library::plan(state, facts, &[])?;
                let indices = vec![index];
                if note {
                    if self.commit(|p| &mut p.notes, Edit::Remove { indices }) {
                        self.note_action(50, index)
                    }
                } else if favorite {
                    // A captura em voo daquele favorito não pode recriá-lo
                    // depois que o painel o excluiu.
                    if let Some(link) = profile.favorites.get(index) {
                        self.pending_favorites
                            .remove(&(link.space, link.url.clone()));
                    }
                    if self.commit(|p| &mut p.favorites, Edit::Remove { indices }) {
                        self.ui.pending_delete = None;
                    }
                } else if self.commit(|p| &mut p.sessions, Edit::Remove { indices }) {
                    self.ui.pending_delete = None;
                    self.ui.model.restore_review = None;
                }
            }
            Command::Follow(link) => {
                let rows: Vec<_> = model
                    .current()
                    .filter_map(|t| {
                        let info = &self.ui.pages[&t.id];
                        (info.url == link.url).then(|| domain::SessionRow {
                            id: t.id,
                            space: t.space,
                            live: self.views.get(&t.id).is_some_and(|p| p.ready).into(),
                            failed: info.failed.into(),
                            ..Default::default()
                        })
                    })
                    .collect();
                let (result, _) = library::plan(
                    state,
                    Facts {
                        kind: 101,
                        owner: link.space,
                        empty: link.url.is_empty().into(),
                        ..Default::default()
                    },
                    &rows,
                )?;
                let tab = result.id;
                if tab == 0 {
                    self.open_link(events, link);
                } else if self.ui.pages.contains_key(&tab) {
                    self.remember_position(tab, &link);
                    self.act(events, Action(op::SELECT, tab));
                    if let Some(page) = self.views.get_mut(&tab) {
                        if result.seek != 0 && page.can_sample(&link) {
                            page.script(media::seek(link.scroll, link.seconds, link.video));
                        } else if !page.ready {
                            page.resume = Some(link);
                        }
                    }
                }
            }
            Command::Control(op::SAVE_SESSION, _) => {
                let pending = self.pending_session.is_some();
                let (rows, pages): (Vec<_>, Vec<_>) = model
                    .current()
                    .take_while(|_| !pending)
                    .filter_map(|tab| {
                        // A aba privada não entra em sessão salva: a decisão
                        // é da regra, aplicada aqui — nada do passeio vira
                        // registro em disco.
                        if model.privado.is(tab.id)
                            && privado::decide(privado::KIND_SESSION, true).allow == 0
                        {
                            return None;
                        }
                        let page = self.link_in_space(tab.id, tab.space)?;
                        let row = domain::SessionRow {
                            id: tab.id,
                            space: page.space,
                            pinned: tab.pinned,
                            live: self
                                .views
                                .get(&tab.id)
                                .is_some_and(|v| v.can_sample(&page))
                                .into(),
                            ..Default::default()
                        };
                        Some((row, page))
                    })
                    .unzip();
                let label = self.ui.session_label.trim();
                let serial = model::document::token();
                let (result, fallback) = library::plan(
                    state,
                    Facts {
                        kind: op::SAVE_SESSION,
                        serial,
                        waiting: pending.into(),
                        count: profile.sessions.len() as u64,
                        empty: label.is_empty().into(),
                        ..Default::default()
                    },
                    &rows,
                )?;
                let plan = result.save;
                let count = rows.len() as u64;
                if plan.serial != serial
                    || plan.selected >= count
                    || plan.pinned > count
                    || plan.pending > count
                    || plan.space != state.space
                {
                    return Err(LIBRARY_ERROR.into());
                }
                // Register every slot before the first callback can arrive.
                let save = self.pending_session.insert(PendingSession {
                    plan,
                    rows,
                    pages,
                    started: Instant::now(),
                    label: if plan.default_label != 0 {
                        fallback
                    } else {
                        label.into()
                    },
                });
                if plan.pending == 0 {
                    self.finish_session(true);
                    return Ok(());
                }
                for (index, (row, link)) in save.rows.iter().zip(&save.pages).enumerate() {
                    if row.live != 0
                        && let Some(view) = self.views.get(&row.id)
                    {
                        view.capture(link.clone(), Capture::Session(plan.serial, index))
                    }
                }
            }
            Command::Restore(index, ticket) => {
                self.ui.install_session(index, ticket)?;
                self.display(events, timing::RESUME, None);
            }
            Command::Control(op::SHIELD, _) => {
                let origin = Url::parse(&self.ui.active().url)
                    .ok()
                    .filter(model::web_url);
                let Some(host) = origin.as_ref().and_then(Url::host_str) else {
                    return Ok(());
                };
                let sites = &profile.exceptions;
                let index = sites.iter().position(|s| s == host).unwrap_or(sites.len());
                let (choice, _) = library::plan(
                    state,
                    Facts {
                        kind: op::SHIELD,
                        index: index as u64,
                        count: sites.len() as u64,
                        empty: host.is_empty().into(),
                        floating: model.tab(id).is_some_and(|t| t.floating == 1).into(),
                        ..Default::default()
                    },
                    &[],
                )?;
                let edit = match choice.edit {
                    library::REMOVE if index < sites.len() => Edit::Remove {
                        indices: vec![index],
                    },
                    library::APPEND if index == sites.len() => Edit::Append {
                        record: host.into(),
                    },
                    _ => return Err(LIBRARY_ERROR.into()),
                };
                if let Some(site) = self.link(id) {
                    self.before_leaving(
                        events,
                        93,
                        id,
                        Some(leaving::Destination::Shield(site, edit)),
                    );
                }
            }
            _ => return Ok(()),
        }
        Ok(())
    }

    pub(super) fn apply_shield(&mut self, id: Id, site: &Link, edit: Edit<String>) -> bool {
        if self.ui.model.active() != id
            || self.ui.model.session.space != site.space
            || self.ui.active().url != site.url
            || !self
                .views
                .get(&id)
                .is_some_and(|page| page.can_sample(site))
        {
            self.ui
                .toast("A página mudou. Confira o site antes de ajustar a proteção.");
            return false;
        }
        if !self.commit(|p| &mut p.exceptions, edit) {
            return false;
        }
        self.shield
            .exceptions
            .replace(self.ui.storage.profile.exceptions.clone());
        true
    }

    // Uma primeira negação chegou do delegate: registra a decisão (2,
    // negado) para a origem exata, sem duplicar o que já está salvo. O
    // teto protege o perfil de origens que pedem permissão em excesso; o
    // espelho para os delegates é substituído junto.
    pub(super) fn record_permission_denial(
        &mut self,
        id: Id,
        instance: u64,
        feature: u32,
        origin: String,
    ) {
        if self
            .views
            .get(&id)
            .is_none_or(|page| page.instance() != instance)
            || self.ui.model.tab(id).is_none()
            || feature != u32::from(feature as u8)
            || feature == 0
            || origin.is_empty()
        {
            return;
        }
        let profile = &self.ui.storage.profile;
        let known = profile
            .permissions
            .iter()
            .any(|rule| rule.feature as u32 == feature && rule.origin == origin);
        if known || profile.permissions.len() >= MAX_PERMISSIONS {
            return;
        }
        let record = PermissionRule {
            origin,
            feature: feature as u8,
            state: 2,
        };
        if !self.commit(|p| &mut p.permissions, Edit::Append { record }) {
            return;
        }
        self.permissions
            .replace(self.ui.storage.profile.permissions.clone());
    }

    // Painel Permissões: 190 alterna a decisão salva (permitir/negar),
    // 191 revoga — o registro some e a origem volta à negação padrão.
    pub(super) fn permission_action(&mut self, code: u32, index: usize) {
        let Some(rule) = self.ui.storage.profile.permissions.get(index).cloned() else {
            return;
        };
        let edit = match code {
            190 => match rule.state {
                // Estado fora do contrato (ex.: registro corrompido com
                // state=7) não pode virar permitido com um toque: trata
                // como revogação — a origem volta à negação padrão.
                1 | 2 => Edit::Replace {
                    index,
                    record: PermissionRule {
                        state: if rule.state == 1 { 2 } else { 1 },
                        ..rule
                    },
                },
                _ => Edit::Remove {
                    indices: vec![index],
                },
            },
            191 => Edit::Remove {
                indices: vec![index],
            },
            _ => return,
        };
        if !self.commit(|p| &mut p.permissions, edit) {
            return;
        }
        self.permissions
            .replace(self.ui.storage.profile.permissions.clone());
        if code == 191 {
            // O motor guarda a resposta no documento aberto e não pergunta
            // de novo: a revogação alcança as páginas da origem quando a
            // aba recarrega — o painel não recarrega nada por conta própria.
            self.ui
                .toast("A revogação vale depois de recarregar as abas da origem.");
        }
    }

    pub(super) fn panel_action(&mut self, events: &ActiveEventLoop, cmd: Command) {
        let id = self.ui.model.active();
        match cmd {
            Command::Control(op::UPDATE, _) => {
                self.ui
                    .updates
                    .check(&self.ui.model.session, &self.waker.0, true);
            }
            Command::Control(op::AUTOMATIC, value @ 0..=1) => {
                let enabled = value != 0;
                if self
                    .ui
                    .updates
                    .set_automatic(&self.ui.model.session, enabled)
                {
                    self.ui.storage.profile.manual_updates = !enabled;
                    self.ui.save();
                }
            }
            Command::Control(op::COOKIE_DISCARD_OPT, value @ 0..=1) => {
                // A decisão é do painel Espaços; o estado vive no núcleo
                // (Session.cookie_discard) e nasce desligado. O host
                // despacha, guarda a escolha no perfil (como manual_updates:
                // sobrevive ao fechamento) e repinta.
                self.ui.model.dispatch(
                    Action(op::COOKIE_DISCARD_OPT, value),
                    domain::ActionFacts::default(),
                );
                self.ui.storage.profile.cookie_discard = value == 1;
                self.ui.save();
                self.pending.redraw = true;
            }
            Command::Control(op::BUSCA, value @ 1..=2) => {
                // A rota do painel só emite 1 (DuckDuckGo HTML) ou 2 (Lite);
                // a validação do id configurado é de walden_busca_v1, que
                // mantém o padrão com omissão audível em id desconhecido.
                self.ui.storage.profile.search_engine = value;
                self.ui.save();
            }
            Command::Control(code @ 180..=182, arg) => {
                self.ui.history_action(code, arg);
            }
            Command::Control(code @ 190..=191, arg) => {
                self.permission_action(code, arg as usize);
            }
            Command::Control(op::RESTART, _) => self.before_leaving(events, 98, id, None),
            Command::Control(kind @ 43..=48, index) => self.note_action(kind, index as usize),
            Command::Control(kind @ (op::READ | op::STOP | op::ASK), _) => {
                self.exchange(
                    model::LocalEvent {
                        id,
                        kind,
                        ticket: model::document::token(),
                        valid_model: agent::valid_model(&self.ui.storage.profile.agent_model)
                            .into(),
                        empty: self.ui.agent_query.trim().is_empty().into(),
                        occupied: self
                            .ui
                            .local_job
                            .as_ref()
                            .is_some_and(|job| Arc::strong_count(job) > 1)
                            .into(),
                        now_ns: self.ui.model.clock(),
                        ..Default::default()
                    },
                    None,
                );
            }
            cmd => {
                if let Err(message) = self.library_command(events, cmd)
                    && !message.is_empty()
                {
                    self.ui.toast(message);
                }
            }
        }
    }

    pub(super) fn exchange(&mut self, mut event: model::LocalEvent, data: Option<String>) {
        let model::LocalEvent { id, ticket, .. } = event;
        let page = self.views.get(&id);
        let generation = page.map_or(0, Page::generation);
        let current = event.generation == 0 || event.generation == generation;
        event.generation = generation;
        event.ready = (current
            && page.is_some_and(|p| self.link(id).is_some_and(|link| p.can_sample(&link))))
        .into();
        let plan = self.ui.model.assist(event);
        if plan.clear != 0 {
            self.ui.stop_job();
        } else if plan.read != 0
            && let Some(page) = page
        {
            page.selection(ticket);
        } else if plan.preview != 0 {
            self.ui.selection = data.unwrap_or_default();
        } else if plan.show != 0 {
            self.ui.answer = data.unwrap_or_default();
        } else if plan.submit != 0 {
            let model = self.ui.storage.profile.agent_model.trim().to_owned();
            let query = self.ui.agent_query.trim().to_owned();
            let mut excerpt = std::mem::take(&mut self.ui.selection);
            if plan.include_excerpt == 0 {
                excerpt.clear();
            }
            self.ui.answer.clear();
            self.ui.save();
            let proxy = self.waker.0.clone();
            let cancel = Arc::new(AtomicBool::new(false));
            self.ui.local_job = Some(cancel.clone());
            // A resposta leva a hora do pedido (o evento que a abriu), não
            // a da chegada: a janela do gate mede a demora real.
            let pedido_ns = event.now_ns;
            let started = std::thread::Builder::new()
                .name("walden-local".into())
                .spawn(move || {
                    let answer = agent::ask(&model, &query, &excerpt, &cancel);
                    if !cancel.load(Ordering::Acquire) {
                        drop(cancel);
                        let _ = proxy.send_event(Wake::Answer(id, ticket, pedido_ns, answer));
                    }
                });
            if started.is_err() {
                self.ui.model.assist(model::LocalEvent {
                    kind: 2,
                    failed: 1,
                    now_ns: self.ui.model.clock(),
                    ..event
                });
                self.ui.stop_job();
            }
        }
        self.pending.redraw = true;
    }

    pub(super) fn return_pip(&mut self, id: Id) {
        if let Some(p) = self.views.get_mut(&id) {
            if let Err(e) = p.return_pip(&self.shell.window) {
                self.ui.toast(e);
                return;
            }
            self.ui.model.apply(Action(op::RETURN, id));
            self.ui.left_page(id);
            self.pending.layout = true;
        }
        self.pending.redraw = true;
    }

    pub(super) fn float(
        &mut self,
        events: &ActiveEventLoop,
        id: Id,
        generation: u64,
        ticket: u64,
        pedido_ns: u64,
        ok: bool,
    ) {
        // Uma resposta de vídeo para uma aba privada não abre janela: a
        // decisão é da regra; o host devolve o vídeo à aba e nada flutua.
        if self.ui.model.privado.is(id) && privado::decide(privado::KIND_PIP, true).allow == 0 {
            if let Some(p) = self.views.get(&id) {
                p.script(media::restore(ticket));
            }
            return;
        }
        let plan = self
            .ui
            .model
            .player_event(domain::PlayerEvent {
                kind: op::DETACH,
                reply: self.reply(id, generation),
                ticket,
                compatible: ok.into(),
                // A hora veio do pedido (a escolha do menu), não da chegada:
                // a janela do gate mede a demora real.
                now_ns: pedido_ns,
                ..Default::default()
            })
            .player;
        if plan.revert != 0
            && let Some(p) = self.views.get(&id)
        {
            p.script(media::restore(ticket));
        }
        if plan.missing != 0 {
            self.ui
                .toast("Não encontrei um vídeo compatível neste ponto.");
        }
        if plan.open == 0 {
            return;
        }
        let occupied: Vec<_> = self
            .views
            .values()
            .filter_map(Page::player_bounds)
            .collect();
        if let Some(p) = self.views.get_mut(&id) {
            p.pip_ticket = Some(ticket);
            if let Err(e) = p.open_pip(
                events,
                &self.shell.window,
                plan.offset,
                plan.mask_title != 0,
                &occupied,
            ) {
                self.return_pip(id);
                self.ui.toast(e);
            }
        }
        self.pending.layout = true;
    }

    pub(super) fn show_context(
        &mut self,
        events: &ActiveEventLoop,
        id: Id,
        at: PhysicalPosition<f64>,
        index: Option<u32>,
        hit: u64,
    ) {
        let Some(page) = self.views.get(&id) else {
            return;
        };
        let chosen = if let Some(test) = &mut self.test {
            test.context(index)
        } else {
            let items = domain::menu(
                &self.ui.model,
                domain::MenuFacts {
                    live: 1,
                    video: index.is_some().into(),
                    floating: page.pip.is_some().into(),
                    ..Default::default()
                },
            );
            desktop::menu(&page.window, at, &items)
        };
        let Some(chosen) = chosen else { return };
        if chosen == op::SAVE_PAGE_IMAGE {
            self.save_page_image(id);
            return;
        }
        let hit = index.map(|_| hit);
        let ticket = model::document::token();
        let pedido_ns = self.ui.model.clock();
        let decision = self.ui.model.player_event(domain::PlayerEvent {
            kind: 2,
            ticket,
            now_ns: pedido_ns,
            reply: self.reply(id, page.generation()),
            menu: domain::Context {
                chosen,
                id,
                video: index.is_some().into(),
                draft: self.ui.keep_note().into(),
                ..Default::default()
            },
            ..Default::default()
        });
        if decision.occupied != 0 {
            self.ui.toast("O vídeo desta aba já está sendo aberto.");
            return;
        }
        let plan = decision.choice;
        if plan.pip_full != 0 {
            self.ui.toast("Já há 25 vídeos flutuantes.");
        }
        if plan.begin_pip != 0 {
            // PiP é desabilitado em aba privada: a decisão é da regra e a
            // aplicação é do host — a recusa fica visível, sem janela nova.
            let private = self.ui.model.privado.is(id);
            if privado::decide(privado::KIND_PIP, private).allow != 0
                && let Some(hit) = hit
            {
                page.begin_pip(hit, ticket, pedido_ns);
            } else if private {
                self.ui.toast("O modo privado não abre vídeo flutuante.");
                return;
            }
        }
        if (plan.play != 0 || plan.mute != 0) && hit.is_some() {
            page.script(media::control(hit, plan.mute != 0));
        }
        if plan.return_video != 0 {
            self.return_pip(id);
        }
        if plan.select_tab != 0 {
            self.act(events, Action(op::SELECT, id));
        }
        if plan.keep_draft != 0 {
            self.ui
                .toast("Há uma nota em edição. O vínculo atual foi mantido.");
        }
        if plan.open_notes != 0 {
            self.act_from(events, Action::panel(Panel::Notes), hit);
        } else if plan.capture != 0 {
            self.capture_note(id, hit)
        }
        if plan.travel != 0 {
            self.before_leaving(events, plan.travel, id, None);
            self.pending.spin = true;
        }
        if plan.copy_url != 0
            && let Some(link) = self.link(id)
        {
            self.shell.gui.copy_text(link.url)
        }
    }

    // A captura é permitida pela regra (core/pagina_imagem.blood) antes do
    // diálogo: aba privada nega — nada toca o disco — e estado fora do
    // contrato nega em falha fechada. O quadro é capturado antes do diálogo
    // (o caminho imediato do snapshot), o diálogo abre em thread própria e
    // o resultado — sucesso ou falha — volta como aviso na tela.
    pub(super) fn save_page_image(&mut self, id: Id) {
        let private = self.ui.model.privado.is(id);
        let live = self.views.contains_key(&id);
        let decision = pagina_imagem::decide(private, live);
        if decision.allow == 0 {
            if decision.reason == pagina_imagem::MOTIVO_PRIVADA {
                self.ui
                    .toast("O modo privado não salva páginas como imagem.");
            }
            return;
        }
        let Some(page) = self.views.get(&id) else {
            return;
        };
        // Captura imediata: o quadro é do momento do pedido — nome e imagem
        // saem da mesma página, e a captura não depende da prontidão do
        // documento (um quadro cancelado pelo escudo nunca terminaria a
        // espera da captura pedida depois do diálogo).
        let Some(image) = page.capture_frame() else {
            self.ui.toast("Não consegui capturar a página agora.");
            return;
        };
        let suggested = pagina_imagem::file_name(page.view.page_title().as_deref());
        let proxy = self.waker.0.clone();
        let owner = desktop::hwnd(&page.window) as isize;
        // O diálogo em thread própria: as outras abas e vídeos seguem
        // vivos enquanto ele está aberto, e a imagem já capturada não
        // depende do que a aba fizer depois.
        let started = std::thread::Builder::new()
            .name("walden-captura".into())
            .spawn(move || {
                let Some(path) = desktop::save_image(owner, &suggested) else {
                    return; // Cancelamento: nada acontece (nem aviso).
                };
                let message = match pagina_imagem::Export(path.clone()).save(image) {
                    Ok(()) => match path.file_name().and_then(|n| n.to_str()) {
                        Some(name) => format!("Captura da página gravada como {name}."),
                        None => "Captura da página gravada.".into(),
                    },
                    Err(e) => {
                        eprintln!("walden: falha ao gravar a captura: {e}");
                        "Não consegui gravar a captura da página.".into()
                    }
                };
                let _ = proxy.send_event(Wake::Exported(message));
            });
        if started.is_err() {
            self.ui.toast("Não consegui abrir o diálogo de captura.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_uses_the_integrated_model_flag_and_a_live_view() {
        let mut model = model::Model::new(false);
        let first = model.active();
        assert!(model.apply(Action(op::NEW, 0)));
        let choices = |model: &model::Model, live: u32| {
            domain::menu(
                model,
                domain::MenuFacts {
                    tab_menu: first,
                    live,
                    ..Default::default()
                },
            )
            .into_iter()
            .map(|(choice, _)| choice)
            .collect::<Vec<_>>()
        };
        assert_eq!(choices(&model, 1), [2, 12, 53, 56, 57, 59]);
        assert_eq!(choices(&model, 0), [2, 53, 56, 57, 59]);
        assert!(model.apply(Action(op::DETACH, first)));
        assert_eq!(model.tab(first).unwrap().suspendable, 0);
        assert_eq!(choices(&model, 1), [20, 2, 53, 56, 57, 59]);
        assert!(model.apply(Action(op::RETURN, first)));
        assert_eq!(choices(&model, 1), [2, 12, 53, 56, 57, 59]);
        assert!(model.apply(Action(op::SLEEP, first)));
        assert_eq!(choices(&model, 1), [2, 53, 56, 57]);
        assert!(model.apply(Action(op::SELECT, first)));
        assert_eq!(choices(&model, 1), [2, 53, 56, 57, 59]);
    }
}
