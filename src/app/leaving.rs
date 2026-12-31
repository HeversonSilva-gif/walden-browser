//! Bridge user gestures to a single inspection / commit path. The address
//! to open, if present, stays native and is consumed at most once.
use super::*;
use crate::model::leaving::{Event, Snapshot};

pub(super) enum Destination {
    Address(Link),
    Shield(Link, crate::store::Edit<String>),
}

impl Browser {
    pub(super) fn before_leaving(
        &mut self,
        events: &ActiveEventLoop,
        kind: u32,
        id: Id,
        address: Option<Destination>,
    ) {
        if self.ui.model.leaving.verb != 0 {
            return;
        }
        self.destination = address;
        self.gesture(events, kind, id, 0);
    }

    pub(super) fn gesture(&mut self, events: &ActiveEventLoop, kind: u32, id: Id, ticket: u64) {
        self.inspect(
            events,
            Event {
                kind,
                id,
                ticket,
                ..Default::default()
            },
            None,
        )
    }

    fn departing_pages(&self, event: &Event, starting: bool) -> Vec<Snapshot> {
        let pending = self.ui.model.leaving;
        if !starting && pending.verb == 0 {
            return Vec::new();
        }
        let (kind, id) = if starting {
            (event.kind, event.id)
        } else {
            (pending.verb, pending.id)
        };
        let all = matches!(kind, 97 | 98);
        self.ui
            .model
            .tabs
            .iter()
            .filter(|t| all || t.id == id)
            .map(|t| {
                let mut item = Snapshot {
                    id: t.id,
                    pinned: t.pinned,
                    ..Default::default()
                };
                if let Some(page) = self.views.get(&t.id) {
                    item.generation = page.generation();
                    item.ready = page.ready.into();
                    item.interrupted = self
                        .ui
                        .pages
                        .get(&t.id)
                        .is_some_and(|info| info.cert)
                        .into();
                    item.floating = page.pip.is_some().into();
                    item.back = page.view.can_go_back().into();
                    item.forward = page.view.can_go_forward().into();
                }
                item
            })
            .collect()
    }

    pub(super) fn inspect(
        &mut self,
        events: &ActiveEventLoop,
        mut event: Event,
        sample: Option<Link>,
    ) {
        let starting = (92..=98).contains(&event.kind);
        let pages = self.departing_pages(&event, starting);
        if !pages.is_empty() {
            event.drafts = self.ui.draft_count();
        }
        let model = &mut self.ui.model;
        if event.kind == 60 && model.batch.phase == 0 && event.ticket == 0 {
            model.candidates.clear();
            model.candidates.extend(model.tabs.iter().map(|tab| {
                let id = tab.id;
                let Some(page) = self.views.get(&id) else {
                    return suspension::Candidate::default();
                };
                suspension::Candidate {
                    id,
                    generation: page.generation(),
                    away: self.ui.pages.get(&id).map_or(0, |p| p.minutes_away()),
                    ..Default::default()
                }
            }));
        }
        event.current = self.views.get(&event.id).map_or(0, Page::generation);
        let step = if starting {
            self.departing = pages;
            model.inspect(&self.departing, &self.departing, event)
        } else {
            model.inspect(&self.departing, &pages, event)
        };
        if step.remember != 0
            && let Some(link) = sample
        {
            self.remember_position(event.id, &link)
        }
        if step.pause != 0 {
            self.act(events, Action(op::SLEEP, step.pause))
        }
        if step.probe != 0 {
            self.capture(step.probe, Capture::Inspect(step.ticket, 8));
            self.pending.spin = true;
        }
        if step.resources != 0 {
            self.act(events, Action::panel(Panel::Resources))
        }
        self.pending.redraw = true;
        if step.run == 0 && step.review == 0 && step.cancelled == 0 {
            return;
        }
        if step.review != 0 {
            self.ui.model.restore_review = None;
            self.ui.pending_delete = None;
            self.ui.discard_context();
            self.ui.editor = Default::default();
            if !self.testing {
                self.pending.focus = Some(0);
            }
        }
        if step.run != 0 || step.cancelled != 0 {
            self.departing.clear();
            let link = self.destination.take();
            if step.protected_tab != 0 {
                self.ui.toast("Desafixe a aba antes de fechá-la.");
            }
            let target = step.target;
            match step.run {
                92 => self.act(events, Action(op::CLOSE, target)),
                93..=95 => {
                    if let Some(Destination::Shield(site, edit)) = link {
                        if step.run != 93 || !self.apply_shield(target, &site, edit) {
                            return;
                        }
                    }
                    if let Some(rec) = self.ui.model.timing.active.as_mut() {
                        rec.signal(timing::CANCEL, target, 0);
                    }
                    self.revoke(target, false);
                    if let Some(page) = self.views.get(&target)
                        && let Some(info) = self.ui.pages.get_mut(&target)
                        && info.cert
                        && info.cert_from_gen == 0
                    {
                        info.cert_from_gen = page.generation();
                    }
                    if let Some(info) = self.ui.pages.get_mut(&target) {
                        if info.cert && !info.cert_wait {
                            (info.cert_nav, info.cert_load, info.cert_restored) = (0, false, false);
                        }
                        info.cert_wait =
                            page_security::cert_wait(info.cert_wait, info.cert, true, false);
                    }
                    if let Some(page) = self.views.get_mut(&target) {
                        if step.run == 93 {
                            page.reload();
                        } else {
                            let trip = page.history(step.run == 94);
                            page.watch_trip(trip);
                        }
                        // Reload marks Started before any notice. Back does not.
                        if let Some(info) = self.ui.pages.get_mut(&target) {
                            info.cert_nav = page.generation();
                            if !matches!(
                                page.view.load_status(),
                                servo::LoadStatus::Complete | servo::LoadStatus::Stopped
                            ) {
                                page.note_load();
                                info.cert_load = info.cert_wait;
                            }
                        }
                    } else if step.run == 93
                        && let Some(link) = self.link(target)
                    {
                        self.display(events, timing::OPEN, Some(link));
                    }
                }
                96 => {
                    if let Some(Destination::Address(link)) = link {
                        self.display(events, timing::OPEN, Some(link));
                    }
                }
                97 => events.exit(),
                98 => {
                    if let Some(exe) = self.ui.updates.restart(&self.ui.model.session) {
                        self.restart = Some(exe);
                        events.exit();
                    }
                }
                _ => {}
            }
        }
        self.pending.layout = true;
        self.pending.spin = true;
    }
}
