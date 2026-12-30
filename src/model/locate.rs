use super::{Model, checked, document, ffi};
pub use ffi::walden_LocateEvent as Event;

#[derive(Default)]
pub struct Find {
    pub state: ffi::walden_Locate,
    pub query: String,
    source: String,
    context: (usize, usize),
    hits: Vec<ffi::walden_LocateHit>,
}

impl Find {
    pub fn preview(&self) -> Option<(&str, &str, &str)> {
        let hit = self.hits.get(self.state.selected as usize)?;
        let first = hit.first as usize;
        let last = hit.last as usize;
        Some((
            self.source.get(self.context.0..first)?,
            self.source.get(first..last)?,
            self.source.get(last..self.context.1)?,
        ))
    }
}

impl Model {
    pub fn locate(&mut self, mut event: Event, text: String) -> ffi::walden_LocateStep {
        event.next = document::token();
        // The locate owner is a live tab. The event carries the clock of its
        // origin, and the gate measures that stamp against the delivery
        // clock; the delivery stamp reaches the core, re-applied after
        // validation.
        let now_ns = self.clock();
        let known = self.tab(event.id).is_some();
        if !super::gate(
            "locate",
            event.id,
            known,
            0,
            0,
            event.now_ns,
            now_ns,
            super::MESSAGE_WINDOW_NS,
        ) {
            return ffi::walden_LocateStep::default();
        }
        event.now_ns = now_ns;
        let search = &mut self.find;
        let source = if event.kind == 118 {
            &text
        } else {
            &search.source
        };
        if event.kind == 118 && event.ticket == search.state.ticket && search.state.phase == 1 {
            search.hits.resize(2048, Default::default());
        }
        // SAFETY: text and query are valid UTF-8 and live throughout this
        // call. The state and the initialized array are disjoint and owned.
        let step = checked(unsafe {
            ffi::walden_locate_v2(
                &mut search.state,
                &self.session,
                &event,
                search.query.as_ptr(),
                search.query.len(),
                source.as_ptr(),
                source.len(),
                search.hits.as_mut_ptr(),
                search.hits.len(),
            )
        });
        if step.show != 0 {
            search.context = (step.left as usize, step.right as usize);
        }
        if step.clear != 0 {
            search.source = String::new();
            search.hits.clear();
        }
        if step.retain != 0 {
            search.hits.truncate(search.state.count as usize);
            search.source = text;
        }
        step
    }
}
