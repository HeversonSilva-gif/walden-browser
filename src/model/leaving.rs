//! One command channel for page inspections. A DOM callback may report
//! risk and position, never the action that may run after the probe.
use super::{Model, checked, document, ffi};
pub use ffi::{walden_InspectEvent as Event, walden_LeavePage as Snapshot};

impl Model {
    pub fn inspect(
        &mut self,
        original: &[Snapshot],
        current: &[Snapshot],
        mut event: Event,
    ) -> ffi::walden_InspectStep {
        event.next = document::token();
        event.now_ns = self.epoch.elapsed().as_nanos() as u64;
        // The probe reports from a live page context, and the host stamped the
        // clock on delivery; only a replayed event falls outside the window.
        let known = self.tab(event.id).is_some();
        if !super::gate(
            "inspect",
            event.id,
            known,
            0,
            0,
            event.now_ns,
            event.now_ns,
            super::MESSAGE_WINDOW_NS,
        ) {
            return ffi::walden_InspectStep::default();
        }
        if event.kind == 1 {
            self.reviews.push(Default::default())
        }
        // SAFETY: original and current may alias each other read-only. All
        // writable slots are initialized, disjoint and owned by this model.
        let step = checked(unsafe {
            ffi::walden_inspect_v2(
                &mut self.session,
                self.tabs.as_ptr(),
                self.tabs.len(),
                self.players.as_ptr(),
                self.players.len(),
                self.reviews.as_mut_ptr(),
                self.reviews.len(),
                &mut self.batch,
                self.candidates.as_mut_ptr(),
                self.candidates.len(),
                &mut self.leaving,
                original.as_ptr(),
                original.len(),
                current.as_ptr(),
                current.len(),
                &event,
            )
        });
        self.reviews.retain(|row| row.id != 0);
        // Only a suspension request may insert. Retiring a review keeps order.
        if event.kind == 1 && step.probe != 0 {
            self.reviews.sort_unstable_by_key(|row| row.id);
        }
        if self.batch.phase == 0 {
            self.candidates.clear()
        }
        step
    }
}
