//! Numeric facts only. Paths, list bytes and signatures stay in the host.
use super::{checked, ffi};

pub(crate) use ffi::{
    walden_FilterListDecision as Decision, walden_FilterListInput as Input,
    walden_FilterScan as Scan,
};

pub(crate) fn decide(input: Input) -> Decision {
    // SAFETY: the input record is a value snapshot with no pointers.
    checked(unsafe { ffi::walden_filter_list_v1(&input) })
}

pub(crate) fn offer(current: u32, scan: Scan, present: bool, signature_ok: bool) -> Decision {
    // SAFETY: the scan record is a value snapshot with no pointers.
    checked(unsafe {
        ffi::walden_filter_offer_v1(current, &scan, present.into(), signature_ok.into())
    })
}

pub(crate) fn swap(decision: Decision, same: Decision) -> bool {
    // SAFETY: both decisions are value snapshots with no pointers.
    checked(unsafe { ffi::walden_filter_swap_v1(&decision, &same) }) != 0
}

pub(crate) fn persist(decision: Decision) -> bool {
    // SAFETY: the decision is a value snapshot with no pointers.
    checked(unsafe { ffi::walden_filter_persist_v1(&decision) }) != 0
}

pub(crate) fn cosmetic(shield_on: bool, list_ready: bool) -> bool {
    // SAFETY: both flags are plain integers.
    checked(unsafe { ffi::walden_cosmetic_v1(shield_on.into(), list_ready.into()) }) != 0
}

pub(crate) fn cosmetic_ready(scan: Scan) -> bool {
    // SAFETY: the scan record is a value snapshot with no pointers.
    checked(unsafe { ffi::walden_filter_cosmetic_ready_v1(&scan) }) != 0
}

pub(crate) fn scan(bytes: &[u8]) -> (Scan, Vec<String>) {
    let mut out = vec![0; 64 * 1024];
    // SAFETY: the candidate bytes and the disjoint output buffer live for the call.
    let scan = checked(unsafe {
        ffi::walden_filter_scan_v1(bytes.as_ptr(), bytes.len(), out.as_mut_ptr(), out.len())
    });
    let selectors = out
        .get(..scan.bytes as usize)
        .and_then(|slice| std::str::from_utf8(slice).ok())
        .map(|text| {
            text.lines()
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    (scan, selectors)
}
