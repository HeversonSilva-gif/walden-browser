//! Each native view and document gets a distinct token even when the tab
//! itself survives. Queries copy this number, never a pointer to the page.
use super::{checked, ffi};
use std::sync::atomic::{AtomicU64, Ordering};

pub use ffi::{walden_WebNews as News, walden_WebSnapshot as Snapshot, walden_WebUpdate as Update};

pub fn token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    assert_ne!(id, 0);
    id
}

pub fn update(view: Snapshot, news: News, known: bool) -> Update {
    // The snapshot reports from the page's own tab context.
    if !super::gate("web_update", view.tab, known, 0, 0, 0, 0, 0) {
        return Update::default();
    }
    // SAFETY: plain snapshots, live for this call. The result owns no pointers.
    checked(unsafe { ffi::walden_web_update_v5(&view, &news) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Model, domain};

    #[test]
    fn document_events_match_the_compact_batch_abi() {
        assert_eq!(std::mem::size_of::<ffi::walden_TimingSignal>(), 32);
        assert_eq!(std::mem::size_of::<Snapshot>(), 64);
        assert_eq!(std::mem::size_of::<Update>(), 56);
        let view = Snapshot {
            posted: 3,
            current: 3,
            generation: 99,
            tab: 4,
            complete: 1,
            changed: 1,
            ..Default::default()
        };
        let plan = update(
            view,
            News {
                history: 1,
                ..Default::default()
            },
            true,
        );
        assert_eq!(
            (plan.signal.id, plan.signal.generation, plan.signal.kind),
            (4, 99, 4)
        );
        assert_eq!(
            (
                plan.ready_generation,
                plan.signal.revoke,
                plan.reset_position
            ),
            (99, 1, 1)
        );
    }

    #[test]
    fn old_replies_and_notifications_do_not_match_a_reopened_tab() {
        let instance = token();
        let generation = token();
        let next = token();
        let opened = token();
        let news = News {
            crashed: 1,
            ..Default::default()
        };
        let mut view = Snapshot {
            posted: instance,
            current: next,
            tab: 1,
            ..Default::default()
        };
        assert_eq!(update(view, news, true).consume, 0);
        view.posted = next;
        assert_eq!(update(view, news, true).signal.failed, 1);
        let reply = domain::Reply {
            id: 9,
            generation,
            current_generation: opened,
            live: 1,
            ..Default::default()
        };
        let mut model = Model::new(false);
        let mut event = domain::PlayerEvent {
            kind: 1,
            reply,
            now_ns: model.clock(),
            ..Default::default()
        };
        event.reply.id = model.active();
        event.reply.visible = 1;
        assert_eq!(model.player_event(event).menu, 0);
        event.reply.generation = opened;
        assert_eq!(model.player_event(event).menu, 1);
    }
}
