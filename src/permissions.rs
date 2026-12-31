//! The in-memory mirror of the profile's permission decisions. The page
//! delegates read it where they run; the host replaces the whole list after
//! every committed edit, so a decision revoked in the panel applies at once.
use crate::{model::permissoes, store::PermissionRule};
use std::{cell::RefCell, rc::Rc};

pub struct Permissions {
    rules: RefCell<Vec<PermissionRule>>,
}

impl Permissions {
    pub fn new(rules: Vec<PermissionRule>) -> Rc<Self> {
        Rc::new(Self {
            rules: RefCell::new(rules),
        })
    }

    // 0 desconhecido, 1 permitido, 2 negado — the saved-state contract of
    // walden_permissao_v1. The newest decision wins.
    pub fn state(&self, origin: &str, feature: u32) -> u32 {
        self.rules
            .borrow()
            .iter()
            .rev()
            .find(|rule| rule.feature as u32 == feature && rule.origin == origin)
            .map_or(0, |rule| u32::from(rule.state))
    }

    pub fn replace(&self, rules: Vec<PermissionRule>) {
        *self.rules.borrow_mut() = rules;
    }
}

// O plano do delegate `request_permission` (src/page.rs), extraído como
// função pura para o teste allow/deny não depender de um WebView: a
// mesma decisão do delegate, sem motor e sem janela.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Plan {
    // Feature fora da lista exposta ao núcleo: negação incondicional.
    DenyUnexposed,
    Allow,
    Deny,
    // Primeira negação de uma origem conhecida: registrar no perfil
    // para o painel Permissões.
    DenyAndRecord { origin: String, feature: u32 },
}

pub(crate) fn plan(feature: Option<u32>, origin: Option<String>, saved: u32) -> Plan {
    let Some(feature) = feature else {
        return Plan::DenyUnexposed;
    };
    if permissoes::decide(permissoes::CLASS_PAGE, feature, saved).allow == 1 {
        return Plan::Allow;
    }
    match (origin, saved) {
        // Página sem origem web nunca é permitida nem registrada.
        (None, _) => Plan::Deny,
        (Some(origin), 0) => Plan::DenyAndRecord { origin, feature },
        (Some(_), _) => Plan::Deny,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(origin: &str, feature: u8, state: u8) -> PermissionRule {
        PermissionRule {
            origin: origin.into(),
            feature,
            state,
        }
    }

    #[test]
    fn the_newest_decision_for_the_exact_origin_wins() {
        let permissions = Permissions::new(vec![
            rule("https://exemplo.invalid", 1, 2),
            rule("https://exemplo.invalid", 1, 1),
            rule("https://exemplo.invalid", 2, 2),
            rule("http://localhost:8000", 1, 2),
        ]);
        assert_eq!(permissions.state("https://exemplo.invalid", 1), 1);
        assert_eq!(permissions.state("https://exemplo.invalid", 2), 2);
        // A different feature or a different port is a different decision.
        assert_eq!(permissions.state("https://exemplo.invalid", 3), 0);
        assert_eq!(permissions.state("https://exemplo.invalid:8443", 1), 0);
        assert_eq!(permissions.state("http://localhost:8000", 1), 2);
        assert_eq!(permissions.state("", 1), 0);
        permissions.replace(Vec::new());
        assert_eq!(permissions.state("https://exemplo.invalid", 1), 0);
    }

    // Achado da revisão Frente B: o corpo citava um teste de decisão
    // allow/deny do delegate que não existia. Este é o teste — a mesma
    // decisão do delegate `request_permission` (src/page.rs), via plano
    // puro: recusa sem decisão salva; allow só com decisão salva.
    #[test]
    fn the_delegate_denies_without_a_saved_decision_and_allows_only_a_saved_one() {
        // Feature fora da lista exposta: negação incondicional, sem registro.
        assert_eq!(
            plan(None, Some("https://exemplo.invalid".into()), 0),
            Plan::DenyUnexposed
        );
        // Sem decisão salva: nega e registra a primeira negação da origem.
        assert_eq!(
            plan(Some(2), Some("https://exemplo.invalid".into()), 0),
            Plan::DenyAndRecord {
                origin: "https://exemplo.invalid".into(),
                feature: 2
            }
        );
        // Página sem origem web: nega e nunca registra.
        assert_eq!(plan(Some(2), None, 0), Plan::Deny);
        // Só decisão salva permitida permite; o estado fora do contrato
        // do disco não chega aqui — o perfil descarta na leitura.
        assert_eq!(
            plan(Some(2), Some("https://exemplo.invalid".into()), 1),
            Plan::Allow
        );
        // Decisão salva negada: nega sem registrar de novo.
        assert_eq!(
            plan(Some(2), Some("https://exemplo.invalid".into()), 2),
            Plan::Deny
        );
    }
}
