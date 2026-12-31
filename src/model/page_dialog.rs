//! Page dialogs stay numeric. The host never substitutes the tab URL for a
//! missing requester origin.
use super::{checked, ffi};

pub use ffi::{walden_DialogAsk as Ask, walden_DialogDecision as Decision};

pub const DENY: u32 = 0;
pub const SHOW: u32 = 1;
pub const ACCEPT: u32 = 2;
pub const DISMISS: u32 = 3;
pub const ALERT: u32 = 1;
pub const CONFIRM: u32 = 2;
pub const PROMPT: u32 = 3;
pub const PENDING: u32 = 0;
pub const OK: u32 = 1;
pub const CANCEL: u32 = 2;

pub fn decide(ask: Ask, origin: &str) -> Decision {
    // SAFETY: the ask record and origin bytes live for this call. The result
    // owns no pointers.
    checked(unsafe { ffi::walden_page_dialog_v1(&ask, origin.as_ptr(), origin.len()) })
}

/// Servo 0.9.0 `SimpleDialog` carries the page message and no origin.
pub fn engine_origin(_dialog: &servo::SimpleDialog) -> Option<String> {
    None
}

pub fn kind(dialog: &servo::SimpleDialog) -> u32 {
    match dialog {
        servo::SimpleDialog::Alert(_) => ALERT,
        servo::SimpleDialog::Confirm(_) => CONFIRM,
        servo::SimpleDialog::Prompt(_) => PROMPT,
    }
}
