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

    // A exigência do review: a cadeia inteira do host contra a marca. Navegar,
    // suspender e a queda da página devolvem o documento sem tocar na marca —
    // o núcleo só preenche drop_page no fechamento da aba (core/domain.blood:72),
    // e só esse campo aciona privado::release_discard no release_document.
    #[test]
    fn navigation_and_suspension_keep_the_mark_and_close_removes_it() {
        use crate::model::{Action, Model, domain, op};

        let mut model = Model::new(false);
        assert!(model.apply(Action(op::NEW, 0)));
        assert!(model.apply(Action(op::NEW, 0)));
        model.privado.mark(1);
        model.privado.mark(2);

        // Navegar é revoke da página anterior (app.rs revoke(id, false));
        // a queda da página é o mesmo comando com crash. O núcleo aposenta
        // o documento, não a aba.
        let travel = model.dispatch(
            Action(op::REVOKE, 2),
            domain::ActionFacts {
                model_only: 1,
                ..Default::default()
            },
        );
        assert_eq!(
            (travel.retired, travel.drop_view, travel.drop_page),
            (2, 0, 0)
        );
        assert_eq!(release_discard(&travel), None);
        let fall = model.dispatch(
            Action(op::REVOKE, 2),
            domain::ActionFacts {
                model_only: 1,
                crash: 1,
                ..Default::default()
            },
        );
        assert_eq!((fall.retired, fall.drop_view, fall.drop_page), (2, 2, 0));
        assert_eq!(release_discard(&fall), None);
        assert!(model.privado.is(1) && model.privado.is(2));

        // Suspender pelo gesto real (ui.rs act) enche só drop_view.
        assert!(model.apply(Action(op::SELECT, 1)));
        let sleep = model.dispatch(Action(op::SLEEP, 2), domain::ActionFacts::default());
        assert_eq!((sleep.retired, sleep.drop_view, sleep.drop_page), (2, 2, 0));
        assert_eq!(release_discard(&sleep), None);
        assert!(model.privado.is(2));

        // Fechar é o único caminho com drop_page: é aí que a marca sai,
        // e só a da aba fechada.
        let close = model.dispatch(Action(op::CLOSE, 2), domain::ActionFacts::default());
        assert_eq!((close.retired, close.drop_page), (2, 2));
        if let Some(id) = release_discard(&close) {
            model.privado.discard(id);
        }
        assert!(!model.privado.is(2) && model.privado.is(1));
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
