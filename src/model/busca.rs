//! A escolha do mecanismo de busca é decisão da regra Blood `walden_busca_v1`
//! (core/busca.blood): a fronteira transporta só o id configurado e devolve
//! o mecanismo nomeado pela regra. Strings nunca cruzam o `gate()` — a tabela
//! id→modelo de URL vive aqui, no host.
use super::{HOST_ORIGIN, checked, ffi, gate};

#[derive(Default)]
pub(crate) struct Decision {
    pub accepted: u32,
    pub engine: u32,
}

// Id 0 é o padrão atual (DuckDuckGo HTML). A recusa da regra (id
// desconhecido) mantém o padrão no template abaixo e a omissão fica
// audível aqui — nunca uma troca silenciosa de mecanismo.
pub(crate) fn decide(id: u32) -> Decision {
    if !gate("busca", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return Decision::default();
    }
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let decision = checked(unsafe { ffi::walden_busca_v1(id) });
    if decision.accepted == 0 {
        eprintln!(
            "walden: mecanismo de busca {id} fora do contrato; mantendo o padrão DuckDuckGo"
        );
    }
    Decision {
        accepted: decision.accepted,
        engine: decision.engine,
    }
}

// Tabela id→modelo no host: 1 DuckDuckGo HTML, 2 DuckDuckGo Lite. O id 0
// (perfil antigo) e qualquer mecanismo não nomeado pela regra caem no
// padrão atual.
pub(crate) fn template(engine: u32) -> &'static str {
    match engine {
        2 => "https://lite.duckduckgo.com/lite/",
        _ => "https://html.duckduckgo.com/html/",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_configured_engine_is_decided_by_blood_and_fails_closed() {
        for (id, engine) in [(0, 1), (1, 1), (2, 2)] {
            let decision = decide(id);
            assert_eq!(
                (decision.accepted, decision.engine),
                (1, engine),
                "{id}"
            );
        }
        for id in [3, 99, 4294967295] {
            let decision = decide(id);
            assert_eq!((decision.accepted, decision.engine), (0, 0), "{id}");
            assert_eq!(template(decision.engine), "https://html.duckduckgo.com/html/", "{id}");
        }
    }
}
