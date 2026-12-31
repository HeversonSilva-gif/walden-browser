//! File grants stay numeric. The host never substitutes the tab URL for a
//! missing requester origin.
use super::{checked, ffi};

pub use ffi::{walden_FileAsk as Ask, walden_FileDecision as Decision};

pub const DENY: u32 = 0;
pub const ALLOW: u32 = 1;
pub const ASK: u32 = 2;
pub const PENDING: u32 = 0;
pub const ACCEPT: u32 = 1;
pub const REFUSE: u32 = 2;

pub fn decide(ask: Ask, origin: &str) -> Decision {
    // SAFETY: the ask record and origin bytes live for this call. The result
    // owns no pointers.
    checked(unsafe { ffi::walden_file_choice_v1(&ask, origin.as_ptr(), origin.len()) })
}

/// Servo 0.9.0 keeps `FilePickerRequest.origin` inside the crate. The public
/// picker does not name the requester, so the host reports that the origin
/// is unknown.
pub fn engine_origin(_picker: &servo::FilePicker) -> Option<String> {
    None
}
