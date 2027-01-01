//! A troca de espaço PODE descartar os jars de cookie em memória — só se a
//! pessoa ligar a opção no painel Espaços (Session.cookie_discard, nascida
//! desligada), com confirmação antes de cada troca. A decisão é da regra
//! Blood `walden_cookies_v1` (core/cookies.blood); o host aplica com a
//! API pública do motor (`Servo::site_data_manager().clear_cookies()`), que
//! limpa os jars público e privado. Nada de cookie persiste em disco
//! (`temporary_storage`). Os cookies são um conjunto só: os três espaços
//! compartilham os mesmos cookies, antes e depois de qualquer troca — a
//! troca não separa nada, e as abas do outro espaço seguem vivas. O host
//! não conta cookies — a regra não recebe contagens e o registro auditável
//! é o evento, não um total.
use super::{HOST_ORIGIN, checked, ffi, gate};

// Evento do host, espelhado em core/cookies.blood: 1 troca de espaço.
pub(crate) const EVENT_SWITCH: u32 = 1;

#[derive(Default)]
pub(crate) struct Decision {
    pub allow: u32,
    pub reason: u32,
    pub jars: u32,
}

// Plain numbers in, a copy out: the gate declares no buffer because the
// call carries none, and no window because it carries no timestamp.
pub(crate) fn decide(event: u32, from_space: u32, to_space: u32) -> Decision {
    if !gate("cookies", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return Decision::default();
    }
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let decision = checked(unsafe { ffi::walden_cookies_v1(event, from_space, to_space) });
    // A falha fechada por dados fora do contrato não pode ficar calada. A
    // troca para o mesmo espaço (motivo 3) é decisão legítima da regra:
    // nenhuma anomalia a registrar.
    if decision.allow == 0 && decision.reason <= 2 {
        eprintln!(
            "walden: descarte de cookies recebeu dados fora do contrato evento={event} de={from_space} para={to_space} motivo={}",
            decision.reason
        );
    }
    Decision {
        allow: decision.allow,
        reason: decision.reason,
        jars: decision.jars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_switch_discards_both_jars_in_memory() {
        for (from, to) in [(1, 2), (1, 3), (3, 2), (3, 1)] {
            let decision = decide(EVENT_SWITCH, from, to);
            assert_eq!(decision.allow, 1, "{from}->{to}");
            assert_eq!(decision.jars, 3, "{from}->{to}");
            assert_eq!(decision.reason, 0, "{from}->{to}");
        }
    }

    #[test]
    fn an_unknown_event_or_space_fails_closed() {
        for event in [0, 2, 4294967295] {
            let decision = decide(event, 1, 2);
            assert_eq!(decision.allow, 0, "{event}");
            assert_eq!(decision.reason, 1, "{event}");
            assert_eq!(decision.jars, 0, "{event}");
        }
        for (from, to) in [
            (0, 2),
            (1, 0),
            (4, 2),
            (1, 4),
            (4294967295, 1),
            (1, 4294967295),
        ] {
            let decision = decide(EVENT_SWITCH, from, to);
            assert_eq!(decision.allow, 0, "{from}->{to}");
            assert_eq!(decision.reason, 2, "{from}->{to}");
            assert_eq!(decision.jars, 0, "{from}->{to}");
        }
    }

    #[test]
    fn switching_to_the_same_workspace_discards_nothing() {
        for space in 1..=3 {
            let decision = decide(EVENT_SWITCH, space, space);
            assert_eq!(decision.allow, 0, "{space}");
            assert_eq!(decision.reason, 3, "{space}");
            assert_eq!(decision.jars, 0, "{space}");
        }
    }
}
