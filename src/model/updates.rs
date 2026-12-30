//! One synchronous decision per update event. No path, report detail or
//! launcher handle crosses the DLL boundary.
use super::{Session, checked, ffi};
pub(crate) use ffi::{walden_UpdateDecision as Decision, walden_UpdateInput as Input};

#[repr(u32)]
pub(crate) enum Event {
    Open = 1,
    Preference = 2,
    Check = 3,
    Finish = 4,
    Restart = 5,
}

pub(crate) fn plan(state: &Session, event: Event, mut input: Input, status: &str) -> Decision {
    input.event = event as u32;
    if !super::gate(
        "update",
        super::HOST_ORIGIN,
        true,
        status.len() as u64,
        status.len() as u64,
        0,
        0,
        0,
    ) {
        return Decision::default();
    }
    // SAFETY: both records and the status bytes are immutable and live for
    // the complete call. The result is returned by value.
    checked(unsafe { ffi::walden_update_v2(state, &input, status.as_ptr(), status.len()) })
}
