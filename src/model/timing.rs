//! Opt-in monotonic observations. Only live attempts and their event batch
//! carry tokens. Blood owns pairing, cancellation and the sample window.
use super::{Id, PendingFrame, board::Document, checked, ffi};
use ffi::{
    walden_TimingSample as Sample, walden_TimingSignal as Signal, walden_TimingState as State,
};
use std::{rc::Rc, time::Instant};

pub const CANCEL: u32 = 0;
pub const OPEN: u32 = 1;
pub const SWITCH: u32 = 2;
pub const RESUME: u32 = 3;
pub const FRAME: u32 = 5;
pub const FAILED: u32 = 6;
const PIP: u32 = 7;

#[derive(Default)]
pub struct Timing {
    pub active: Option<Box<Recorder>>,
    cached: Option<Rc<Document>>,
}

pub struct Recorder {
    origin: Instant,
    state: State,
    samples: [Sample; 64],
    events: Vec<Signal>,
    hidden: u64,
    changed: bool,
}

impl Timing {
    pub fn configure(&mut self, code: u32) -> bool {
        self.active = match (code, self.active.is_some()) {
            (130, false) | (132, true) => Some(Box::new(Recorder {
                origin: Instant::now(),
                state: State::default(),
                samples: [Sample::default(); 64],
                events: Vec::with_capacity(64),
                hidden: 0,
                changed: false,
            })),
            (131, true) => None,
            _ => return false,
        };
        self.cached = None;
        true
    }

    pub fn report(&mut self) -> Option<Rc<Document>> {
        if let Some(rec) = self.active.as_mut() {
            rec.flush();
            if std::mem::take(&mut rec.changed) {
                self.cached = None;
            }
        }
        if let Some(doc) = &self.cached {
            return Some(doc.clone());
        }
        let empty = State::default();
        let (state, samples) = self.active.as_ref().map_or((&empty, &[][..]), |rec| {
            (&rec.state, rec.samples.as_slice())
        });
        let mut rows = vec![Default::default(); 12];
        let mut text = vec![0; 2048];
        if !super::gate(
            "timing_report",
            super::HOST_ORIGIN,
            true,
            text.len() as u64,
            text.len() as u64,
            0,
            0,
            0,
        ) {
            return None;
        }
        // SAFETY: read-only snapshot, two distinct bounded outputs, no retained pointers.
        let head = checked(unsafe {
            ffi::walden_timing_report_v3(
                state,
                samples.as_ptr(),
                samples.len(),
                rows.as_mut_ptr(),
                rows.len(),
                text.as_mut_ptr(),
                text.len(),
            )
        });
        self.cached = Document::unpack(head, rows, text);
        self.cached.clone()
    }
}

impl Recorder {
    fn push(&mut self, event: Signal) {
        if self.events.len() == 64 {
            self.flush();
        }
        self.events.push(event);
    }

    pub fn signal(&mut self, kind: u32, id: Id, generation: u64) {
        if kind == FRAME && self.state.pending.id != id && !self.events.iter().any(|e| e.id == id) {
            return;
        }
        self.push(Signal {
            kind,
            id,
            generation,
            ns: self.origin.elapsed().as_nanos() as u64,
            ..Default::default()
        });
    }

    pub fn document(&mut self, mut event: Signal) {
        if event.kind != 0 {
            event.ns = self.origin.elapsed().as_nanos() as u64;
            self.push(event);
        }
    }

    pub fn flush(&mut self) {
        if self.events.is_empty() && self.hidden == 0 {
            return;
        }
        if !super::gate(
            "timing_events",
            super::HOST_ORIGIN,
            true,
            self.events.len() as u64,
            self.events.len() as u64,
            0,
            0,
            0,
        ) {
            // The rejected batch is dropped, not retried.
            self.events.clear();
            self.hidden = 0;
            return;
        }
        // SAFETY: distinct state, ring and read-only events, all live for this batch.
        self.changed |= checked(unsafe {
            ffi::walden_timing_events_v2(
                &mut self.state,
                self.samples.as_mut_ptr(),
                self.samples.len(),
                self.events.as_ptr(),
                self.events.len(),
                self.hidden,
            )
        }) != 0;
        self.events.clear();
        self.hidden = 0;
    }
}

pub use ffi::walden_TimingProbe as Probe;

impl Probe {
    pub fn reset(&mut self, frames: u64) {
        *self = Self {
            seen: frames,
            ..Default::default()
        };
    }

    pub fn hidden(&mut self, frames: u64, rec: &mut Recorder) {
        rec.hidden = rec.hidden.saturating_add(frames.saturating_sub(self.seen));
        self.reset(frames);
    }

    pub fn submitted(
        &mut self,
        rec: &mut Recorder,
        frame: &PendingFrame,
        frames: u64,
        now: Instant,
    ) {
        // A layout change can reset this player between planning and submission.
        if self.seen == frame.probe.seen && frame.probe.deferred_ms != 0 {
            let spent = now.elapsed().as_nanos() as u64;
            rec.push(Signal {
                kind: PIP,
                period_ms: frame.probe.deferred_ms,
                ns: frame.elapsed_ns.saturating_add(spent),
                ..Default::default()
            });
        }
        self.reset(frames);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Panel, board};
    const DOCUMENT: u32 = 4;

    fn controls(doc: &Document) -> Vec<u32> {
        doc.rows
            .iter()
            .filter(|row| row.widget == 4)
            .map(|row| {
                board::route(
                    &crate::model::Session {
                        panel: Panel::Resources as u32,
                        space: 1,
                        ..Default::default()
                    },
                    row,
                    0,
                    &mut None,
                )
                .code
            })
            .collect()
    }

    #[test]
    fn opt_in_reset_and_stop_drop_pending_work_and_cached_readings() {
        let mut timing = Timing::default();
        assert!(timing.active.is_none());
        assert_eq!(controls(&timing.report().unwrap()), [130]);
        assert!(!timing.configure(132));
        assert!(timing.configure(130));
        assert!(!timing.configure(130));
        let rec = timing.active.as_mut().unwrap();
        rec.push(Signal {
            kind: OPEN,
            id: 7,
            ns: 1,
            ..Default::default()
        });
        rec.push(Signal {
            kind: FRAME,
            id: 7,
            generation: 3,
            ns: 12_000_001,
            ..Default::default()
        });
        rec.push(Signal {
            kind: DOCUMENT,
            id: 7,
            generation: 3,
            ns: 15_000_001,
            ready: 1,
            ..Default::default()
        });
        let doc = timing.report().unwrap();
        assert_eq!(controls(&doc), [132, 131]);
        assert!(doc.text(doc.rows[0].label).contains("última 15 ms"));
        assert!(Rc::ptr_eq(&doc, &timing.report().unwrap()));
        let rec = timing.active.as_mut().unwrap();
        rec.signal(RESUME, 9, 0);
        rec.hidden = 11;
        assert!(timing.configure(132));
        let rec = timing.active.as_mut().unwrap();
        rec.document(Signal {
            kind: DOCUMENT,
            id: 9,
            generation: 4,
            ready: 1,
            ..Default::default()
        });
        rec.signal(FRAME, 9, 4);
        rec.flush();
        assert_eq!(rec.state, State::default());
        let fresh = timing.report().unwrap();
        assert!(fresh.text(fresh.rows[0].label).contains("sem amostras"));
        assert!(timing.configure(131));
        assert!(timing.active.is_none());
        assert_eq!(controls(&timing.report().unwrap()), [130]);
    }

    #[test]
    fn deadline_reuses_the_probe_word_without_growing_the_frame_or_signal() {
        assert_eq!(std::mem::size_of::<Probe>(), 16);
        assert_eq!(std::mem::offset_of!(Probe, refresh), 12);
        assert_eq!(std::mem::size_of::<PendingFrame>(), 64);
        assert_eq!(std::mem::size_of::<Signal>(), 32);
    }

    #[test]
    fn hidden_deltas_and_deferred_pip_exclude_redraws_idle_time_and_cadence_changes() {
        let mut timing = Timing::default();
        timing.configure(130);
        let rec = timing.active.as_mut().unwrap();
        let mut probe = Probe::default();
        probe.reset(10);
        probe.hidden(12, rec);
        probe.hidden(12, rec);
        probe.hidden(15, rec);
        let mut model = super::super::Model::new(false);
        assert!(model.timing.configure(130));
        let mut frame = PendingFrame {
            id: 1,
            floating: 1,
            focused: 1,
            received: 15,
            submitted: 14,
            ..Default::default()
        };
        let mut plan = |frame: &mut PendingFrame, probe: Probe| {
            frame.probe = probe;
            model.deadline(
                Instant::now(),
                None,
                None,
                None,
                std::slice::from_mut(frame),
            );
            frame.probe
        };
        probe = plan(&mut frame, probe);
        assert_eq!((probe.deferred_ms, probe.refresh), (0, 0));
        frame.received = 16;
        probe = plan(&mut frame, probe);
        assert_eq!((probe.deferred_ms, probe.refresh), (33, 1));
        probe = plan(&mut frame, probe);
        assert_eq!((probe.deferred_ms, probe.refresh), (33, 0));
        frame.elapsed_ns = 66_000_000;
        frame.focused = 0;
        // Simulate a sample deferred under another group cadence.
        probe.deferred_ms = 42;
        plan(&mut frame, probe);
        assert_eq!(frame.paint, 1);
        probe.submitted(rec, &frame, 16, Instant::now());
        assert!(rec.events.is_empty());
        frame.received = 17;
        frame.submitted = 16;
        frame.elapsed_ns = 1;
        frame.focused = 1;
        probe = plan(&mut frame, probe);
        frame.elapsed_ns = 33_000_000;
        plan(&mut frame, probe);
        assert_eq!(frame.paint, 1);
        let mut reset = probe;
        reset.reset(17);
        reset.submitted(rec, &frame, 17, Instant::now());
        assert!(rec.events.is_empty());
        // The frame was due at the wake. Submission accounts for the rest of the delay.
        let wake = Instant::now() - std::time::Duration::from_millis(34);
        probe.submitted(rec, &frame, 17, wake);
        assert_eq!((probe.seen, probe.deferred_ms, probe.refresh), (17, 0, 0));
        assert!(rec.events[0].ns >= 66_000_000);
        rec.flush();
        assert_eq!(
            (rec.state.hidden, rec.state.scheduled, rec.state.late),
            (5, 1, 1)
        );
        assert!(rec.events.is_empty());
    }

    #[test]
    fn only_a_changed_measurement_replaces_the_cached_report() {
        let mut timing = Timing::default();
        assert!(timing.configure(130));
        let empty = timing.report().unwrap();
        let rec = timing.active.as_mut().unwrap();
        rec.signal(OPEN, 7, 0);
        rec.signal(FRAME, 9, 1);
        assert_eq!(rec.events.len(), 1);
        assert!(Rc::ptr_eq(&empty, &timing.report().unwrap()));
        let rec = timing.active.as_mut().unwrap();
        rec.signal(CANCEL, 7, 0);
        rec.flush();
        rec.flush();
        let changed = timing.report().unwrap();
        assert!(!Rc::ptr_eq(&empty, &changed));
        assert!(Rc::ptr_eq(&changed, &timing.report().unwrap()));
    }

    #[test]
    fn full_batches_preserve_order_without_retaining_unrelated_frames() {
        let mut timing = Timing::default();
        timing.configure(130);
        let rec = timing.active.as_mut().unwrap();
        rec.signal(FRAME, 1, 9);
        assert!(rec.events.is_empty());
        for _ in 0..63 {
            rec.signal(CANCEL, 0, 0);
        }
        rec.signal(OPEN, 2, 0);
        rec.document(Signal {
            kind: DOCUMENT,
            id: 2,
            generation: 3,
            failed: 1,
            ..Default::default()
        });
        assert_eq!(rec.events.len(), 1);
        assert_eq!(rec.state.pending.id, 2);
        rec.flush();
        assert_eq!((rec.state.pending.id, rec.state.failed), (0, 1));
    }
}
