//! A aba privada é um estado do host com política do núcleo. O modelo guarda
//! só os ids das abas privadas — nunca um endereço ou um título. Cada canal
//! que toca o disco ou expõe um privilégio pergunta à regra Blood
//! `walden_privado_v1` (core/privado.blood) antes de agir: a cópia de
//! recuperação, a recuperação em si, o histórico, a sessão salva, o vídeo
//! flutuante e o seletor de arquivos. A falha é fechada em todos os casos.
use super::{HOST_ORIGIN, Id, checked, ffi, gate};

// Comando do host, espelhado em core/privado.blood e core/domain_keys.blood:
// 200 abre uma aba privada; 201..209 reservados.
pub(crate) const PRV_OPEN: u32 = 200;

// Tipos de operação, na ordem do contrato do núcleo: 1 cópia de recuperação,
// 2 recuperação, 3 histórico, 4 sessão salva, 5 vídeo flutuante, 6 seletor de
// arquivos (downloads), 7 descarte ao fechar, 8 abrir.
pub(crate) const KIND_CHECKPOINT: u32 = 1;
pub(crate) const KIND_RESTORE: u32 = 2;
pub(crate) const KIND_HISTORY: u32 = 3;
pub(crate) const KIND_SESSION: u32 = 4;
pub(crate) const KIND_PIP: u32 = 5;
pub(crate) const KIND_DOWNLOAD: u32 = 6;
pub(crate) const KIND_DISCARD: u32 = 7;
pub(crate) const KIND_OPEN: u32 = 8;

#[derive(Default)]
pub(crate) struct Decision {
    pub allow: u32,
    pub reason: u32,
}

// Plain numbers in, a copy out: the gate declares no buffer because the
// call carries none, and no window because it carries no timestamp.
pub(crate) fn decide(kind: u32, private: bool) -> Decision {
    if !gate("privado", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return Decision::default();
    }
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let decision = checked(unsafe { ffi::walden_privado_v1(kind, u32::from(private)) });
    // A falha fechada por dados fora do contrato não pode ficar calada. A
    // recusa legítima (persistência em aba privada) é decisão da regra, não
    // anomalia: motivo 3 não é registrado.
    if decision.allow == 0 && decision.reason == 2 {
        eprintln!("walden: modo privado recebeu dados fora do contrato tipo={kind}");
    }
    Decision {
        allow: decision.allow,
        reason: decision.reason,
    }
}

// The private mark survives every document release that is not a tab close:
// navigation retires only the previous document (the core fills retired and
// drop_view), and suspension or a page fall fill only drop_view. The core
// fills drop_page only when the tab itself closes (core/domain.blood:72).
pub(crate) fn release_discard(effects: &ffi::walden_DomainEffects) -> Option<Id> {
    (effects.drop_page != 0).then_some(effects.drop_page)
}

// Os ids das abas privadas. Estado do host, como a sessão temporária de
// Storage::open(None): nenhum caminho, nenhum save — o conjunto vive só na
// memória do processo e a aba sai dele no fechamento.
#[derive(Default)]
pub(crate) struct Private {
    ids: Vec<Id>,
}

impl Private {
    pub(crate) fn mark(&mut self, id: Id) {
        if !self.ids.contains(&id) {
            self.ids.push(id);
        }
    }
    pub(crate) fn is(&self, id: Id) -> bool {
        self.ids.contains(&id)
    }
    pub(crate) fn discard(&mut self, id: Id) {
        self.ids.retain(|&known| known != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_tab_refuses_every_persistent_channel_and_fails_closed() {
        for kind in [
            KIND_CHECKPOINT,
            KIND_RESTORE,
            KIND_HISTORY,
            KIND_SESSION,
            KIND_PIP,
            KIND_DOWNLOAD,
        ] {
            assert_eq!(decide(kind, true).allow, 0, "{kind}");
            assert_eq!(decide(kind, true).reason, 3, "{kind}");
        }
        // Fora do contrato: tipo de operação desconhecido falha fechado.
        assert_eq!(decide(0, true).reason, 1);
        assert_eq!(decide(9, true).reason, 1);
        assert_eq!(decide(4294967295, true).reason, 1);
    }

    #[test]
    fn a_public_tab_keeps_every_behavior_and_closing_discards() {
        for kind in 1..=KIND_OPEN {
            assert_eq!(decide(kind, false).allow, 1, "{kind}");
            assert_eq!(decide(kind, false).reason, 0, "{kind}");
        }
        // Fechar e abrir são os únicos privilégios da aba privada.
        assert_eq!(decide(KIND_DISCARD, true).allow, 1);
        assert_eq!(decide(KIND_OPEN, true).allow, 1);
    }

    #[test]
    fn private_membership_is_memory_only_and_discards_on_close() {
        let mut private = Private::default();
        private.mark(1);
        private.mark(2);
        private.mark(1);
        assert_eq!(private.ids.len(), 2);
        assert!(private.is(1) && private.is(2) && !private.is(3));
        private.discard(1);
        assert!(!private.is(1) && private.is(2));
        private.discard(2);
        assert!(private.ids.is_empty());
    }
}
