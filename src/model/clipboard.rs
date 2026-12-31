//! Clipboard consent crosses the ABI as flags and an origin the engine named.
//! The host never fills that origin from the tab URL.
use super::{checked, ffi};

pub const ALLOW: u32 = 1;
pub const ASK: u32 = 2;
pub const READ: u32 = 1;
pub const WRITE: u32 = 2;
pub const CLEAR: u32 = 3;

pub type Ask = ffi::walden_ClipboardAsk;
pub type Decision = ffi::walden_ClipboardDecision;

/// Servo 0.9.0 delivers clipboard callbacks with only the WebView. That
/// handle's URL is the top-level tab, not the document that asked.
pub fn requester_origin() -> Option<String> {
    None
}

pub fn stored(grants: &[(String, u32, bool)], origin: Option<&str>, action: u32) -> u32 {
    let known = origin.is_some();
    let bytes = origin.unwrap_or("").as_bytes();
    for (saved, kind, allowed) in grants.iter().rev() {
        let saved = saved.as_bytes();
        // SAFETY: origin and saved bytes are borrowed for this call only.
        let found = checked(unsafe {
            ffi::walden_clipboard_match_v1(
                known.into(),
                bytes.as_ptr(),
                bytes.len(),
                action,
                saved.as_ptr(),
                saved.len(),
                *kind,
                u32::from(*allowed),
            )
        });
        if found != 0 {
            return found;
        }
    }
    0
}

pub fn decide(origin: Option<&str>, action: u32, stored: u32, answer: u32) -> Decision {
    let known = origin.is_some();
    let bytes = origin.unwrap_or("").as_bytes();
    let ask = Ask {
        action,
        origin_known: known.into(),
        stored,
        answer,
    };
    // SAFETY: the origin bytes are borrowed for this call only.
    checked(unsafe { ffi::walden_clipboard_v1(ask, bytes.as_ptr(), bytes.len()) })
}

pub fn remember(verdict: u32, origin_known: bool) -> bool {
    // SAFETY: no pointers cross this call.
    checked(unsafe { ffi::walden_clipboard_remember_v1(verdict, origin_known.into()) != 0 })
}

pub fn cover(asking: bool) -> bool {
    // SAFETY: no pointers cross this call.
    checked(unsafe { ffi::walden_clipboard_cover_v1(asking.into()) != 0 })
}
