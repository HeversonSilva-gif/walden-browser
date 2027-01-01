//! The rule sees counts and flags only. The address, its title and the
//! timestamps stay native — the journal frontier, applied to the history.
use super::{checked, ffi};

// Reason codes mirrored from core/historico.blood (the test file header
// names them): 1 desativado, 2 consulta, 3 fragmento, 4 credenciais,
// 5 política inválida. Effects: 0 nothing, 184 record, 185 purge.
pub(crate) const HIST_RECORD: u32 = 184;
pub(crate) const HIST_PURGE: u32 = 185;

// Panel commands the host applies, mirrored from core/historico.blood:
// opcodes 180..189 belong to the history; 180 clear, 181 toggle, 182 window.
pub(crate) const HIST_CLEAR: u32 = 180;
pub(crate) const HIST_TOGGLE: u32 = 181;
pub(crate) const HIST_WINDOW: u32 = 182;

pub(crate) struct Visit {
    pub query: bool,
    pub fragment: bool,
    pub credentials: bool,
}

#[derive(Default)]
pub(crate) struct Step {
    pub effect: u32,
    pub reason: u32,
    pub dropped: u32,
    pub kept: u32,
}

// Plain numbers in, a copy out: no buffer crosses the call and the result
// carries the counts the host applies.
pub(crate) fn visit(
    kept: u32,
    days: u32,
    cap: u32,
    flags: Visit,
    stale: u32,
    unit_bytes: u32,
) -> Step {
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let step = checked(unsafe {
        ffi::walden_historico_v1(
            kept,
            days,
            cap,
            u32::from(flags.query),
            u32::from(flags.fragment),
            u32::from(flags.credentials),
            stale,
            unit_bytes,
        )
    });
    Step {
        effect: step.effect,
        reason: step.reason,
        dropped: step.dropped,
        kept: step.next.kept,
    }
}
