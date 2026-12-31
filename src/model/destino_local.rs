//! A recusa de navegação de topo (quadro principal) a destinos locais é
//! decisão da regra Blood `walden_destino_local_v1`
//! (core/destino_local.blood): a fronteira transporta só os fatos
//! numéricos do pedido (classe do host de destino, porta, origem da
//! página é local?) e devolve o veredito com o motivo nomeado. Nenhuma
//! string cruza a FFI. O escudo de sub-recursos (src/network.rs) segue
//! dono do caminho de sub-quadro; esta regra é dona do quadro principal,
//! que o escudo não avaliava (risco A2 da Fase E).
use super::{HOST_ORIGIN, checked, ffi, gate};
use url::Url;

// Motivo espelhado em core/destino_local.blood: 1 destino local. A
// recusa legítima da regra não é anomalia; qualquer outro motivo de
// recusa é.
pub(crate) const MOTIVO_DESTINO_LOCAL: u32 = 1;

// Classes do host de destino, na ordem do contrato do núcleo: 0 público,
// 1 loopback, 2 privada RFC1918, 3 link-local, 4 nome .localhost/.local,
// 5 não especificado (0.0.0.0/::), 6 única local IPv6 (fc00::/7). A
// medida espelha os destinos locais literais do escudo (src/network.rs);
// a decisão é da regra.
pub(crate) fn classe(url: &Url) -> u32 {
    use url::Host;
    let v4 = |ip: std::net::Ipv4Addr| {
        if ip.is_loopback() {
            1
        } else if ip.is_private() {
            2
        } else if ip.is_link_local() {
            3
        } else if ip.is_unspecified() {
            5
        } else {
            0
        }
    };
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            if name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local") {
                4
            } else {
                0
            }
        }
        Some(Host::Ipv4(ip)) => v4(ip),
        Some(Host::Ipv6(ip)) => {
            if ip.is_loopback() {
                1
            } else if ip.is_unspecified() {
                5
            } else if ip.is_unique_local() {
                6
            } else if ip.is_unicast_link_local() {
                3
            } else if let Some(mapped) = ip.to_ipv4_mapped() {
                v4(mapped)
            } else {
                0
            }
        }
        None => 0,
    }
}

#[derive(Default)]
pub(crate) struct Decision {
    pub allow: u32,
    pub reason: u32,
}

pub(crate) fn decide(classe: u32, porta: u32, origem: u32) -> Decision {
    if !gate("destino_local", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return Decision::default();
    }
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let decision = checked(unsafe { ffi::walden_destino_local_v1(classe, porta, origem) });
    // A falha fechada por estado fora do contrato não pode ficar calada.
    if decision.allow == 0 && decision.reason != MOTIVO_DESTINO_LOCAL {
        eprintln!(
            "walden: navegação de topo em estado fora do contrato classe={classe} porta={porta} origem={origem}"
        );
    }
    Decision {
        allow: decision.allow,
        reason: decision.reason,
    }
}

// Mede os fatos do pedido e consulta a regra. A origem ausente (página
// sem endereço) conta como não local; a classe 0 cobre o destino sem
// host conhecido — que a regra trata como público apenas quando o
// próprio host já o deixou chegar aqui.
pub(crate) fn plan(url: &Url, origin: Option<&Url>) -> Decision {
    let porta = url.port_or_known_default().map(u32::from).unwrap_or(0);
    let origem = u32::from(origin.is_some_and(|o| classe(o) != 0));
    decide(classe(url), porta, origem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_local_classes_are_refused_on_any_port() {
        for (address, expected) in [
            ("http://127.0.0.1:11434/", 1),
            ("http://127.0.0.1:9133/", 1),
            ("http://localhost:11434/", 4),
            ("http://localhost.:11434/", 4),
            ("http://[::1]:8080/", 1),
            ("http://[::ffff:127.0.0.1]:80/", 1),
            ("http://192.168.0.1/", 2),
            ("http://10.0.0.5:3000/", 2),
            ("http://[fe80::1]:8080/", 3),
            ("http://169.254.1.1/", 3),
            ("http://servidor.local/", 4),
            ("http://0.0.0.0/", 5),
            ("http://[fc00::1]/", 6),
        ] {
            let url = Url::parse(address).unwrap();
            assert_eq!(classe(&url), expected, "{address}");
            let decision = plan(&url, Some(&Url::parse("https://exemplo.teste/").unwrap()));
            assert_eq!(
                (decision.allow, decision.reason),
                (0, MOTIVO_DESTINO_LOCAL),
                "{address}"
            );
        }
    }

    #[test]
    fn destination_local_public_destinations_are_allowed() {
        let public = Url::parse("https://exemplo.teste/artigo").unwrap();
        for origin in [
            None,
            Some("http://127.0.0.1:11434/"),
            Some("https://outro.teste/"),
        ] {
            let origin = origin.map(|o| Url::parse(o).unwrap());
            let decision = plan(&public, origin.as_ref());
            assert_eq!((decision.allow, decision.reason), (1, 0));
        }
    }

    #[test]
    fn destination_local_refusal_ignores_the_top_origin() {
        // Origem local não autoriza destino local: nenhuma exceção (D2).
        let dev = Url::parse("http://127.0.0.1:11434/").unwrap();
        let decision = plan(&dev, Some(&dev));
        assert_eq!((decision.allow, decision.reason), (0, MOTIVO_DESTINO_LOCAL));
    }

    #[test]
    fn destination_local_unknown_states_fail_closed() {
        for (c, porta, origem) in [(7, 80, 0), (0, 65536, 0), (0, 80, 2), (9, 9, 9)] {
            let decision = decide(c, porta, origem);
            assert_eq!(decision.allow, 0, "{c}/{porta}/{origem}");
            // A recusa de estado desconhecido é falha fechada, não a
            // recusa legítima de destino local.
            assert_ne!(decision.reason, MOTIVO_DESTINO_LOCAL, "{c}/{porta}/{origem}");
        }
    }
}
