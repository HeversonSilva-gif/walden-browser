//! A permissão de página é decidida pela regra Blood `walden_permissao_v1`
//! (core/permissoes.blood): o host mapeia o recurso do motor para um número,
//! resolve o estado salvo da origem exata e só o veredito volta — nunca a
//! origem, nunca uma string.
use super::{HOST_ORIGIN, checked, ffi, gate};

// Comandos do painel Permissões, espelhados em core/permissoes.blood:
// 190 alterna a decisão salva, 191 revoga; 192..199 reservados.
pub(crate) const PERM_TOGGLE: u32 = 190;
pub(crate) const PERM_REVOKE: u32 = 191;

// Classe do pedido: 1 é um pedido de permissão de página.
pub(crate) const CLASS_PAGE: u32 = 1;

// Motivos de anomalia da regra — dados do host fora do contrato. Negações
// legítimas (decisão salva, negação padrão) não são anomalias.
const REASON_STATE: u32 = 3;

#[derive(Default)]
pub(crate) struct Decision {
    pub allow: u32,
    pub reason: u32,
}

// Plain numbers in, a copy out: the gate declares no buffer because the
// call carries none, and no window because it carries no timestamp.
pub(crate) fn decide(class: u32, feature: u32, saved: u32) -> Decision {
    if !gate("permissoes", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return Decision::default();
    }
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let decision = checked(unsafe { ffi::walden_permissao_v1(class, feature, saved) });
    // A falha fechada por dados fora do contrato não pode ficar calada —
    // os demais motivos são decisões legítimas da regra, não rejeições.
    if decision.allow == 0 && decision.reason >= 1 && decision.reason <= REASON_STATE {
        let motive = match decision.reason {
            1 => "classe do pedido desconhecida",
            2 => "recurso fora da lista exposta",
            _ => "estado salvo fora do contrato",
        };
        eprintln!("walden: pedido de permissão negado motivo={motive}");
    }
    Decision {
        allow: decision.allow,
        reason: decision.reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_saved_allow_grants_and_unknowns_fail_closed() {
        assert_eq!(decide(CLASS_PAGE, 1, 1).allow, 1);
        assert_eq!(decide(CLASS_PAGE, 4, 1).allow, 1);
        for feature in 1..=4 {
            assert_eq!(decide(CLASS_PAGE, feature, 0).allow, 0);
            assert_eq!(decide(CLASS_PAGE, feature, 2).allow, 0);
        }
        assert_eq!(decide(2, 1, 1).reason, 1);
        assert_eq!(decide(CLASS_PAGE, 0, 1).reason, 2);
        assert_eq!(decide(CLASS_PAGE, 5, 1).reason, 2);
        assert_eq!(decide(CLASS_PAGE, 1, 7).reason, 3);
        // A denial (saved or default) is a decision, not an anomaly.
        assert_eq!(decide(CLASS_PAGE, 1, 2).reason, 4);
        assert_eq!(decide(CLASS_PAGE, 1, 0).reason, 5);
    }
}
