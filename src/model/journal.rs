//! The DLL sees only metadata. Disk, address and security checks stay native.
use super::{Model, checked, ffi};
use crate::{
    store::{
        Link, Research,
        checkpoint::{Archive, eligible},
    },
    ui::Interface,
};
pub(crate) use ffi::walden_Journal as State;
use ffi::{walden_JournalCard as Card, walden_JournalEvent as Event, walden_JournalGroup as Group};
use std::io;

type Pages = [Vec<Link>; 3];

impl Model {
    fn journal_step(
        &self,
        mut event: Event,
        rows: &[Card],
        groups: &mut [Group; 3],
        text: &mut [u8],
    ) -> ffi::walden_JournalStep {
        // The journal panel is host UI; its metadata carries no page origin.
        // The event carries the clock of its creation, and the gate measures
        // that stamp against the delivery clock; the delivery stamp reaches
        // the core, re-applied after validation.
        let now_ns = self.clock();
        if !super::gate(
            "journal",
            super::HOST_ORIGIN,
            true,
            text.len() as u64,
            text.len() as u64,
            event.now_ns,
            now_ns,
            super::MESSAGE_WINDOW_NS,
        ) {
            return ffi::walden_JournalStep::default();
        }
        event.now_ns = now_ns;
        // SAFETY: the two bounded outputs are disjoint from each other and
        // the read-only metadata. No private page or pointer is retained.
        checked(unsafe {
            ffi::walden_journal_v3(
                &self.session,
                &self.journal,
                &event,
                rows.as_ptr(),
                rows.len(),
                groups.as_mut_ptr(),
                groups.len(),
                text.as_mut_ptr(),
                text.len(),
            )
        })
    }
}

impl Interface {
    pub(crate) fn load_journal(&mut self) {
        if self.storage.journal_available() {
            self.journal_action(169, 0);
        }
    }

    fn journal_cards(&self, event: &mut Event, pages: &mut Pages) -> Vec<Card> {
        let mut cards = Vec::new();
        for tab in &self.model.tabs {
            let Some(page) = self.pages.get(&tab.id) else {
                continue;
            };
            if page.url.is_empty() || page.url == "about:blank" {
                continue;
            }
            let Some(url) = eligible(&page.url) else {
                event.omitted = event.omitted.saturating_add(1);
                continue;
            };
            // A aba privada nunca entra na cópia de recuperação: a recusa é
            // da regra (tipo CHECKPOINT) e fica audível como omissão — o
            // passeio da sessão privada não deixa cópia em disco.
            if self.model.privado.is(tab.id)
                && super::privado::decide(super::privado::KIND_CHECKPOINT, true).allow == 0
            {
                event.omitted = event.omitted.saturating_add(1);
                continue;
            }
            let slot = tab.space.wrapping_sub(1) as usize;
            if slot >= pages.len() || cards.len() >= 256 {
                event.rejected = 1;
                break;
            }
            cards.push(Card {
                space: tab.space,
                pinned: tab.pinned,
                selected: tab.selected,
            });
            pages[slot].push(Link {
                title: url.host_str().unwrap_or_default().to_owned(),
                url: url.into(),
                space: tab.space,
                scroll: page.position,
                seconds: page.seconds,
                video: page.video,
            });
        }
        cards
    }

    fn write_checkpoint(
        &self,
        pages: Pages,
        groups: [Group; 3],
        data: &mut Archive,
    ) -> io::Result<()> {
        for (slot, (pages, group)) in pages.into_iter().zip(groups).enumerate() {
            if pages.len() != group.count as usize {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if !pages.is_empty() {
                data.sessions.push(Research {
                    label: "Recuperada".into(),
                    space: slot as u32 + 1,
                    pages,
                    selected: group.selected as usize,
                    pinned: group.pinned as usize,
                });
            }
        }
        if self.archive != *data {
            self.storage.write_journal(data)?;
        }
        Ok(())
    }

    pub(crate) fn journal_action(&mut self, kind: u32, answer: u32) {
        let mut event = Event {
            kind,
            answer,
            now_ns: self.model.clock(),
            ..Default::default()
        };
        let mut data = Archive::default();
        let mut pages = Pages::default();
        let mut cards = Vec::new();
        if kind == 169 {
            event.loaded = match self.storage.read_journal() {
                Ok(None) => 1,
                Ok(Some(copy)) => {
                    event.groups = copy.sessions.len() as u32;
                    event.pages = copy.sessions.iter().map(|s| s.pages.len() as u32).sum();
                    event.omitted = copy.omitted;
                    data = copy;
                    2
                }
                Err(_) => 3,
            };
        } else if kind == 167 {
            cards = self.journal_cards(&mut event, &mut pages);
        }
        let mut text = [0; 128];
        let mut groups = Default::default();
        let mut step = self
            .model
            .journal_step(event, &cards, &mut groups, &mut text);
        // Bind each disk operation to the request that authorized it.
        let result = match (kind, answer, step.effect) {
            (_, _, 0) | (169, _, 169) => Ok(()),
            (164, 160, 160) | (164, 162, 162) | (168, _, 162) => self.storage.write_journal(&data),
            (164, 161, 161) => self.storage.import_journal(&self.archive),
            (164, 163, 163) => self.storage.disable_journal(),
            (167, _, 167) if event.rejected == 0 => {
                data.omitted = event.omitted;
                self.write_checkpoint(pages, groups, &mut data)
            }
            _ => return,
        };
        if result.is_err() {
            let failure = Event {
                kind: 170,
                answer: step.effect,
                now_ns: self.model.clock(),
                ..Default::default()
            };
            step = self
                .model
                .journal_step(failure, &[], &mut groups, &mut text);
        } else if step.effect != 0 {
            self.archive = data;
            if step.effect == 161 {
                self.pending_delete = None;
                self.model.restore_review = None;
            }
        }
        self.model.journal = step.next;
        if let Some(message) = text
            .get(..step.bytes as usize)
            .and_then(|s| std::str::from_utf8(s).ok())
            .filter(|s| !s.is_empty())
        {
            self.toast(message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Tab, store::Storage, ui::Info};
    use std::time::{Duration, Instant};

    fn fixture() -> Interface {
        // No folder or lock. Saving the in-memory profile succeeds, but every
        // protected journal operation fails before it can open a file.
        let mut ui = Interface::new(&egui::Context::default(), Storage::open(None));
        ui.model.tabs.clear();
        ui.pages.clear();
        ui.model.session.panel = 5;
        ui.model.epoch = Instant::now() - Duration::from_secs(6);
        ui.model.journal = State {
            mode: 2,
            since_ns: 1,
            ..Default::default()
        };
        ui
    }

    fn tab(ui: &mut Interface, space: u32, pinned: u32, selected: u32) {
        let id = ui.model.tabs.len() as u32 + 1;
        ui.model.tabs.push(Tab {
            id,
            space,
            pinned,
            selected,
            ..Default::default()
        });
        ui.pages.insert(
            id,
            Info {
                title: "Private tab title".into(),
                url: format!("https://site.invalid/{id}"),
                position: id,
                ..Default::default()
            },
        );
    }

    fn session(space: u32, ids: &[u32], pinned: usize, selected: usize) -> Research {
        let pages = ids
            .iter()
            .map(|&id| Link {
                space,
                title: "site.invalid".into(),
                url: format!("https://site.invalid/{id}"),
                scroll: id,
                seconds: None,
                video: None,
            })
            .collect();
        Research {
            label: "Recuperada".into(),
            space,
            pages,
            pinned,
            selected,
        }
    }

    #[test]
    fn interleaved_pages_match_the_saved_order_and_an_unchanged_copy_needs_no_disk() {
        let mut ui = fixture();
        tab(&mut ui, 2, 1, 0);
        tab(&mut ui, 1, 1, 0);
        tab(&mut ui, 2, 0, 1);
        tab(&mut ui, 3, 0, 1);
        tab(&mut ui, 1, 0, 1);
        tab(&mut ui, 2, 0, 0);
        ui.pages.get_mut(&3).unwrap().url.push_str("?excluded=1");
        ui.archive = Archive {
            sessions: vec![
                session(1, &[2, 5], 1, 1),
                session(2, &[1, 6], 1, 0),
                session(3, &[4], 0, 0),
            ],
            omitted: 1,
        };
        ui.journal_action(167, 0);
        let saved = ui.model.journal;
        assert_eq!(
            (
                saved.mode,
                saved.pages,
                saved.groups,
                saved.omitted,
                saved.since_ns
            ),
            (2, 5, 3, 1, 0)
        );
        assert!(ui.message.is_none());
        ui.pages.get_mut(&2).unwrap().position = 99;
        ui.model.journal.since_ns = 1;
        ui.journal_action(167, 0);
        assert_eq!((ui.model.journal.mode, ui.model.journal.pages), (4, 5));
        assert_eq!(ui.archive.sessions[0].pages[0].scroll, 2);
        assert!(
            ui.message
                .as_ref()
                .unwrap()
                .0
                .contains("Falha ao atualizar")
        );
    }

    #[test]
    fn metadata_refusal_is_visible_and_does_not_keep_a_disable_prompt_armed() {
        let mut ui = fixture();
        tab(&mut ui, 1, 0, 1);
        tab(&mut ui, 1, 0, 1);
        ui.journal_action(163, 0);
        assert_eq!(ui.model.journal.question, 163);
        ui.journal_action(167, 0);
        let stopped = ui.model.journal;
        assert_eq!(
            (stopped.mode, stopped.since_ns, stopped.question),
            (4, 0, 0)
        );
        assert!(
            ui.message
                .as_ref()
                .unwrap()
                .0
                .contains("Falha ao atualizar")
        );
        ui.journal_action(166, 0);
        assert_eq!(ui.model.journal.mode, 2);
        assert!(ui.model.journal.since_ns > 0);
    }

    #[test]
    fn a_rejected_prefix_is_never_written_and_every_slot_is_checked() {
        let mut ui = fixture();
        for _ in 0..256 {
            tab(&mut ui, 3, 0, 0);
        }
        let mut event = Event {
            kind: 167,
            ..Default::default()
        };
        let mut pages = Pages::default();
        let rows = ui.journal_cards(&mut event, &mut pages);
        let mut groups = [Group::default(); 3];
        let plan = ui
            .model
            .journal_step(event, &rows, &mut groups, &mut [0; 128]);
        assert_eq!(
            (event.rejected, plan.effect, groups[2].count),
            (0, 167, 256)
        );
        groups[0].count = 1;
        let error = ui
            .write_checkpoint(pages, groups, &mut Archive::default())
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        tab(&mut ui, 1, 0, 0);
        let prefix = ui.journal_cards(&mut event, &mut Pages::default());
        assert_eq!((event.rejected, prefix.len()), (1, 256));
        let denied = ui
            .model
            .journal_step(event, &prefix, &mut groups, &mut [0; 128]);
        assert_eq!(
            (denied.effect, denied.next.mode, denied.next.pages),
            (0, 4, 0)
        );
        assert!(denied.bytes > 0);
    }

    #[test]
    fn a_private_tab_is_refused_by_the_rule_and_never_reaches_the_copy() {
        let mut ui = fixture();
        tab(&mut ui, 1, 0, 1);
        tab(&mut ui, 2, 0, 1);
        ui.model.privado.mark(1);
        let mut event = Event {
            kind: 167,
            ..Default::default()
        };
        let mut pages = Pages::default();
        let rows = ui.journal_cards(&mut event, &mut pages);
        // A aba comum segue para a cópia; a privada vira omissão audível e
        // não deixa página, título nem endereço em nenhum espaço.
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].space, 2);
        assert_eq!(event.omitted, 1);
        assert!(pages[0].is_empty() && pages[1].len() == 1);
    }

    #[test]
    fn failed_cleanup_keeps_the_copy_spends_consent_and_allows_idempotent_import() {
        let mut ui = fixture();
        ui.archive.sessions.push(session(2, &[7], 0, 0));
        ui.model.journal = State {
            mode: 3,
            pages: 1,
            groups: 1,
            ..Default::default()
        };
        for _ in 0..2 {
            ui.journal_action(161, 0);
            assert_eq!(ui.model.journal.question, 161);
            ui.journal_action(164, 161);
            let kept = ui.model.journal;
            assert_eq!(
                (kept.mode, kept.pages, kept.question, kept.until_ns),
                (3, 1, 0, 0)
            );
            assert_eq!(ui.archive.sessions.len(), 1);
            assert!(ui.storage.profile.sessions == ui.archive.sessions);
            assert!(ui.message.take().unwrap().0.contains("preservada"));
            ui.journal_action(164, 161);
            assert!(ui.message.is_none());
        }
    }
}
