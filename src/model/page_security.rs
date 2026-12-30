//! Host adapter for Blood permission and TLS decisions. The host parses the
//! URL, stores grants and applies the returned action. It never invents a
//! bypass for a failed certificate.
use super::{checked, ffi};

pub use ffi::{walden_PageDecision as Decision, walden_PageGrant as Grant};

pub const DENY: u32 = 0;
pub const ALLOW: u32 = 1;
pub const ASK: u32 = 2;

pub fn origin_of(url: &url::Url) -> Option<String> {
    super::web_url(url).then(|| url.origin().ascii_serialization())
}

fn pack(grants: &[(String, u32, bool)]) -> (Vec<Grant>, Vec<u8>) {
    let mut blob = Vec::new();
    let rows = grants
        .iter()
        .map(|(origin, feature, allowed)| {
            let start = blob.len() as u32;
            blob.extend_from_slice(origin.as_bytes());
            Grant {
                feature: *feature,
                allowed: u32::from(*allowed),
                start,
                len: origin.len() as u32,
            }
        })
        .collect();
    (rows, blob)
}

pub fn permission(origin: &str, feature: u32, grants: &[(String, u32, bool)]) -> Decision {
    let (rows, blob) = pack(grants);
    // SAFETY: origin, grants and blob stay live for this call. Blood keeps none.
    checked(unsafe {
        ffi::walden_permission_v1(
            origin.as_ptr(),
            origin.len(),
            feature,
            rows.as_ptr(),
            rows.len(),
            blob.as_ptr(),
            blob.len(),
        )
    })
}

pub fn answer(origin: &str, feature: u32, allow: bool) -> Decision {
    // SAFETY: the origin bytes are borrowed only for this call.
    checked(unsafe {
        ffi::walden_permission_answer_v1(origin.as_ptr(), origin.len(), feature, u32::from(allow))
    })
}

pub fn tls(https: bool, cert_ok: bool, ignore_errors: bool) -> Decision {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_tls_v1(https.into(), cert_ok.into(), ignore_errors.into()) })
}

pub fn cert_title(title: &str) -> bool {
    // SAFETY: the title bytes are borrowed only for this call.
    checked(unsafe { ffi::walden_cert_title_v1(title.as_ptr(), title.len()) }) != 0
}

pub fn cert_block(url: &str) -> bool {
    // SAFETY: the URL bytes are borrowed only for this call.
    checked(unsafe { ffi::walden_cert_block_v1(url.as_ptr(), url.len()) }) != 0
}

pub fn cover(failed: bool, asking: bool) -> bool {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_page_cover_v1(failed.into(), asking.into()) }) != 0
}

pub fn gate(same_view: bool, active_tab: bool, blocked: bool) -> bool {
    // SAFETY: flags only.
    checked(unsafe {
        ffi::walden_permission_gate_v1(same_view.into(), active_tab.into(), blocked.into())
    }) != 0
}

pub fn remember(action: u32) -> bool {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_permission_remember_v1(action) }) != 0
}

pub fn cert_latch(latched: bool, finished: bool) -> bool {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_cert_latch_v1(latched.into(), finished.into()) }) != 0
}

pub fn cert_wait(waiting: bool, cert: bool, left: bool, finished: bool) -> bool {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_cert_wait_v1(waiting.into(), cert.into(), left.into(), finished.into()) }) != 0
}

pub fn cert_finished(nav: u64, current: u64, complete: bool, loaded: bool, restored: bool) -> bool {
    // SAFETY: generation tokens and flags only.
    checked(unsafe { ffi::walden_cert_finished_v1(nav, current, complete.into(), loaded.into(), restored.into()) }) != 0
}

pub fn cert_loaded(complete: bool, load_gen: u64, current: u64, left: u64) -> bool {
    // SAFETY: generation tokens and flags only.
    checked(unsafe { ffi::walden_cert_loaded_v1(complete.into(), load_gen, current, left) }) != 0
}

pub fn cert_restored(loaded: bool, trip: bool, current: u64, left: u64) -> bool {
    // SAFETY: generation tokens and flags only.
    checked(unsafe { ffi::walden_cert_restored_v1(loaded.into(), trip.into(), current, left) }) != 0
}

pub fn cert_adopt(nav: u64, current: u64, take: bool) -> u64 {
    // SAFETY: generation tokens and flags only.
    checked(unsafe { ffi::walden_cert_adopt_v1(nav, current, take.into()) })
}

pub fn permission_requester(known: bool) -> Decision {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_permission_requester_v1(known.into()) })
}

pub fn cert_page_ready(ready: bool, interrupted: bool) -> bool {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_cert_page_ready_v1(ready.into(), interrupted.into()) }) != 0
}

pub fn cert_restore_ready(ready: bool, cleared: bool, complete: bool) -> bool {
    // SAFETY: flags only.
    checked(unsafe { ffi::walden_cert_restore_ready_v1(ready.into(), cleared.into(), complete.into()) }) != 0
}

pub fn cert_seen(title: &str, url: &str, latched: bool) -> bool {
    // SAFETY: title and URL bytes are borrowed only for this call.
    checked(unsafe {
        ffi::walden_cert_seen_v1(
            title.as_ptr(),
            title.len(),
            url.as_ptr(),
            url.len(),
            latched.into(),
        )
    }) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blood_asks_once_per_origin_and_keeps_grants_apart() {
        let origin = "https://camera.test";
        let first = permission(origin, 5, &[]);
        assert_eq!((first.action, first.keep_origin, first.hide_page), (ASK, 1, 1));
        let allowed = permission(origin, 5, &[(origin.into(), 5, true)]);
        assert_eq!(allowed.action, ALLOW);
        let other = permission("https://outro.test", 5, &[(origin.into(), 5, true)]);
        assert_eq!(other.action, ASK);
        assert_eq!(permission("http://exemplo.test", 5, &[]).action, DENY);
        assert_eq!(answer(origin, 5, true).action, ALLOW);
        assert_eq!(answer(origin, 5, false).action, DENY);
    }

    #[test]
    fn failed_certificates_interrupt_without_a_bypass() {
        let failed = tls(true, false, false);
        assert_eq!(
            (failed.action, failed.keep_origin, failed.hide_page, failed.bypass),
            (1, 1, 1, 0)
        );
        let ignored = tls(true, true, true);
        assert_eq!((ignored.action, ignored.bypass), (1, 0));
        assert_eq!(tls(true, true, false).action, 0);
        assert!(cert_title("Certificate error"));
        assert!(!cert_title("Example Domain"));
        assert!(!cert_title("How to fix a certificate error"));
        assert!(!cert_latch(true, true) && cert_latch(true, false));
        assert!(!cert_seen("", "https://exemplo.test/", false));
        assert!(cert_seen("", "https://exemplo.test/", true));
        assert!(cert_block("chrome:allowcert"));
        assert!(gate(false, true, false));
        assert!(!gate(true, true, false));
        assert!(cover(true, false) && !cover(false, false));
        assert!(cert_seen("Certificate error", "https://exemplo.test/", false));
        assert!(!cert_seen("Example Domain", "https://exemplo.test/", false));
        assert_eq!(
            origin_of(&url::Url::parse("https://exemplo.test:8443/pasta").unwrap()).as_deref(),
            Some("https://exemplo.test:8443")
        );
    }
}
