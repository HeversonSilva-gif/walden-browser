use super::*;
use crate::{
    model::{
        library::{self, Facts},
        site_data,
    },
    store::{Edit, Profile},
};
use servo::{CookieSource, StorageType};
use url::Url;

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
            Capture::Inspect(ticket, risk) => {
                self.inspect(
                    events,
                    model::leaving::Event {
                        kind: 2,
                        id,
                        generation,
                        ticket,
                        risk: if stable { risk } else { 8 },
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
        let result = domain::capture(&model.session, reply, facts, plan, rows);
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
            Command::Control(kind @ (op::REMOVE_NOTE | op::REMOVE_SESSION), index) => {
                let index = index as usize;
                let note = kind == op::REMOVE_NOTE;
                let mut facts = Facts {
                    kind,
                    index: index as u64,
                    ..Default::default()
                };
                if note {
                    facts.owner = profile.notes.get(index).map_or(0, |n| n.space);
                    facts.editing = model.sheet().editing;
                } else {
                    facts.owner = profile.sessions.get(index).map_or(0, |s| s.space);
                }
                library::plan(state, facts, &[])?;
                let indices = vec![index];
                if note {
                    if self.commit(|p| &mut p.notes, Edit::Remove { indices }) {
                        self.note_action(50, index)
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
            Command::Control(op::RESTART, _) => self.before_leaving(events, 98, id, None),
            Command::Control(kind @ 170..=172, _) => self.site_data_action(kind),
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
            let started = std::thread::Builder::new()
                .name("walden-local".into())
                .spawn(move || {
                    let answer = agent::ask(&model, &query, &excerpt, &cancel);
                    if !cancel.load(Ordering::Acquire) {
                        drop(cancel);
                        let _ = proxy.send_event(Wake::Answer(id, ticket, answer));
                    }
                });
            if started.is_err() {
                self.ui.model.assist(model::LocalEvent {
                    kind: 2,
                    failed: 1,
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
        ok: bool,
    ) {
        let plan = self
            .ui
            .model
            .player_event(domain::PlayerEvent {
                kind: op::DETACH,
                reply: self.reply(id, generation),
                ticket,
                compatible: ok.into(),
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
        let hit = index.map(|_| hit);
        let ticket = model::document::token();
        let decision = self.ui.model.player_event(domain::PlayerEvent {
            kind: 2,
            ticket,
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
        if plan.begin_pip != 0
            && let Some(hit) = hit
        {
            page.begin_pip(hit, ticket);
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

    pub(super) fn refresh_site_data(&mut self) {
        let open = self.ui.model.show(Panel::SiteData);
        let parsed = Url::parse(&self.ui.active().url).ok().filter(model::web_url);
        let origin = parsed.as_ref().and_then(site_data::origin_of).unwrap_or_default();
        let same = origin == self.ui.site_data.armed_origin;
        if !site_data::armed(open, self.ui.site_data.confirm, same) {
            self.ui.site_data.confirm = false;
            self.ui.site_data.armed_origin.clear();
        }
        if !open { return; }
        let host = parsed.as_ref().and_then(Url::host_str).unwrap_or("").to_owned();
        let mut view = crate::ui::SiteDataView {
            origin: origin.clone(), site: host.clone(), confirm: self.ui.site_data.confirm,
            armed_origin: self.ui.site_data.armed_origin.clone(), engine: self.servo.is_some(),
            ..Default::default()
        };
        let mut facts = site_data::Facts { engine: view.engine.into(), ..Default::default() };
        if let (Some(servo), Some(url)) = (self.servo.as_ref(), parsed.as_ref()) {
            let manager = servo.site_data_manager();
            let listed = manager.site_data(StorageType::all());
            let names: Vec<String> = listed.iter().map(|site| site.name()).collect();
            if let Some(site) = site_data::site_of(&host, &names) {
                facts.listed = 1;
                view.site = site.clone();
                if let Some(found) = listed.iter().find(|entry| entry.name().eq_ignore_ascii_case(&site)) {
                    let kinds = found.storage_types();
                    facts.cookies = kinds.contains(StorageType::Cookies).into();
                    facts.local = kinds.contains(StorageType::Local).into();
                    facts.session = kinds.contains(StorageType::Session).into();
                }
            }
            let cookies = manager.cookies_for_url(url.clone(), CookieSource::NonHTTP);
            let (count, names) = site_data::cookie_names(cookies.into_iter().map(|c| c.name().to_owned()));
            view.cookie_count = count;
            view.cookies = names;
            facts.visible = (count != 0).into();
        }
        let shown = site_data::view(facts);
        view.known = shown.known != 0;
        view.cookies_present = shown.cookies != 0;
        view.local = shown.local != 0;
        view.session = shown.session != 0;
        if view.site.is_empty() { view.site = "Site ainda não identificado.".into(); }
        if view.origin.is_empty() { view.origin = "Origem indisponível.".into(); }
        if view.cookies.is_empty() { view.cookies = "Nenhum nome de cookie foi listado para esta origem.".into(); }
        self.ui.site_data = view;
    }

    fn site_facts(&self, event: u32) -> site_data::Input {
        let origin = Url::parse(&self.ui.active().url).ok().and_then(|url| site_data::origin_of(&url)).unwrap_or_default();
        site_data::Input {
            event, panel: self.ui.model.session.panel, presentation: self.ui.model.session.presentation,
            origin_ok: (!origin.is_empty()).into(), engine_ready: self.servo.is_some().into(),
            site_known: self.ui.site_data.known.into(), confirm: self.ui.site_data.confirm.into(),
            origin_same: (origin == self.ui.site_data.armed_origin).into(),
        }
    }

    pub(super) fn site_data_action(&mut self, command: u32) {
        self.refresh_site_data();
        let plan = site_data::decide(self.site_facts(site_data::event(command)));
        match plan.action {
            site_data::HOLD => {
                self.ui.site_data.confirm = false;
                self.ui.site_data.armed_origin.clear();
                self.ui.toast("Os cookies e os dados deste site foram mantidos.");
            }
            site_data::ARM => {
                self.ui.site_data.confirm = true;
                self.ui.site_data.armed_origin = self.ui.site_data.origin.clone();
                self.ui.toast("Confirme para limpar os dados deste site nos três espaços.");
            }
            site_data::DISARM => {
                self.ui.site_data.confirm = false;
                self.ui.site_data.armed_origin.clear();
            }
            site_data::APPLY => self.apply_site_clear(),
            _ => self.ui.toast(site_refusal(plan.reason)),
        }
        self.pending.redraw = true;
    }

    fn apply_site_clear(&mut self) {
        let site = self.ui.site_data.site.clone();
        let origin = self.ui.site_data.origin.clone();
        let current = Url::parse(&self.ui.active().url).ok().and_then(|url| site_data::origin_of(&url)).unwrap_or_default();
        if current != origin || origin != self.ui.site_data.armed_origin {
            self.ui.site_data.confirm = false;
            self.ui.site_data.armed_origin.clear();
            self.ui.toast("A origem mudou. Confira o site antes de limpar.");
            return;
        }
        let Some(servo) = self.servo.as_ref() else {
            self.ui.toast("O motor ainda não iniciou. Nada foi apagado.");
            return;
        };
        if site.is_empty() || !self.ui.site_data.known {
            self.ui.toast("O motor não listou este site. Nada foi apagado.");
            return;
        }
        servo.site_data_manager().clear_site_data(&[site.as_str()], StorageType::all());
        self.spin();
        if let Some(page) = self.views.get_mut(&self.ui.model.active()) {
            page.reload();
        }
        self.ui.site_data.confirm = false;
        self.ui.site_data.armed_origin.clear();
        self.refresh_site_data();
        self.ui.toast(format!("Cookies e dados de {site} limpos. Os espaços continuam compartilhando o motor."));
    }
}

fn site_refusal(reason: u32) -> &'static str {
    match reason {
        1 => "Abra o painel de dados do site para decidir.",
        2 => "Saia da apresentação para ver os dados do site.",
        3 => "Abra uma página HTTP ou HTTPS.",
        4 => "O motor ainda não iniciou. Nada foi apagado.",
        5 => "O motor não listou este site. Nada foi apagado.",
        6 => "A confirmação não está mais ativa.",
        8 => "A origem mudou. Confira o site antes de limpar.",
        _ => "Nada foi alterado.",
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
