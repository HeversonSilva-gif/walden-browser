use super::*;
use crate::model::locate::Event;

impl Browser {
    pub(super) fn clear_find(&mut self) {
        let search = std::mem::take(&mut self.ui.model.find);
        if search.state.snapshot != 0
            && let Some(page) = self.views.get(&search.state.owner)
        {
            page.clear_locate(search.state.snapshot);
            self.pending.spin = true;
        }
    }

    pub(super) fn find_action(&mut self, kind: u32) {
        let id = self.ui.model.active();
        let generation = self.views.get(&id).map_or(0, Page::generation);
        self.locate_event(
            Event {
                kind,
                id,
                generation,
                now_ns: self.ui.model.clock(),
                ..Default::default()
            },
            String::new(),
        );
    }

    pub(super) fn locate_event(&mut self, mut event: Event, text: String) {
        let owner = self.ui.model.find.state.owner;
        let page = self.views.get(&event.id);
        event.available = page
            .is_some_and(|p| {
                p.ready
                    && p.pip.is_none()
                    && p.generation() == event.generation
                    && self.link(event.id).is_some_and(|link| p.can_sample(&link))
            })
            .into();
        let effect = self.ui.model.locate(event, text);
        if effect.release != 0
            && let Some(old) = self.views.get(&owner)
        {
            old.clear_locate(effect.release);
        }
        if let Some(page) = page {
            if effect.collect != 0 {
                page.locate_text(effect.collect);
            } else if effect.show != 0 {
                let snapshot = self.ui.model.find.state.snapshot;
                page.locate_range(snapshot, effect.show, effect.hit.start, effect.hit.end);
            }
        }
        self.pending.spin = true;
        self.pending.redraw = true;
    }
}
