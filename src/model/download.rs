//! O consentimento da navegação suspeita de download é decisão da regra
//! Blood `walden_download_v1` (core/download.blood): a fronteira
//! transporta só os fatos numéricos do pedido (é endereço web, é quadro
//! principal, sinal de extensão de download) e devolve a permissão com o
//! motivo nomeado. Nenhum byte passa por aqui — o motor 0.9.0 não expõe
//! callback de download e o Walden não reimplementa HTTP.
use super::{HOST_ORIGIN, checked, ffi, gate};
use url::Url;

// Motivo espelhado em core/download.blood: 1 provável download. A recusa
// legítima da regra não é anomalia; qualquer outro motivo de recusa é.
pub(crate) const MOTIVO_DOWNLOAD: u32 = 1;

// Constante do host: a lista de extensões que sinalizam provável
// download. Lista conservadora — só instaladores, pacotes e arquivos
// compactados; páginas comuns (html, png, pdf, mp4...) nunca recebem o
// sinal, para minimizar falsos positivos (risco R3 da spec).
const EXTENSOES: [&str; 17] = [
    "exe", "msi", "msix", "msp", "bat", "cmd", "zip", "rar", "7z", "gz", "tgz", "bz2", "xz", "tar",
    "iso", "dmg", "apk",
];

// O sinal é calculado no host a partir da extensão do caminho; a regra
// decide. A extensão sozinha não implica download — por isso a lista é
// mínima e documentada.
pub(crate) fn signal(url: &Url) -> bool {
    url.path()
        .rsplit('.')
        .next()
        .map(|ext| EXTENSOES.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

#[derive(Default)]
pub(crate) struct Decision {
    pub allow: u32,
    pub reason: u32,
}

// A dispensa da segunda tentativa: o primeiro encontro com um endereço
// que sinaliza download é recusado; abrir o MESMO endereço de novo é a
// saída — o deny é o padrão, mas não prende a pessoa num beco sem saída
// (um endereço de página pode carregar o sinal por acaso). A chave é o
// endereço, não a aba: a segunda tentativa pode vir de outra aba (a
// recusa de endereço digitado numa aba nova passa por uma aba que ainda
// não existia na primeira tentativa). Compartilhado entre o display (que
// decide antes de trocar a interface) e o delegate das páginas (que
// recusa no motor). A dispensa NÃO é consumida: uma vez registrada,
// vale até o Walden fechar — recarregar o endereço liberado volta a
// passar (uma consuma singular deixaria o recarregar recusar de novo).
#[derive(Default)]
pub(crate) struct Waivers(std::cell::RefCell<Vec<String>>);

impl Waivers {
    // Limite testado: endereços acima de 8192 bytes nem entram (um
    // endereço enorme não precisa de dispensa para caber na memória) e a
    // lista guarda no máximo 64 — uma página pode navegar sozinha para
    // milhares de endereços .zip diferentes, e a lista descarta o mais
    // antigo em vez de crescer até o Walden fechar.
    pub(crate) fn record(&self, url: &str) {
        if url.len() > 8192 {
            return;
        }
        let mut list = self.0.borrow_mut();
        if list.len() == 64 {
            list.remove(0);
        }
        list.push(url.to_owned());
    }
    // Consulta sem consumir: o display decide a segunda tentativa por ela,
    // e o delegate deixa o carregamento passar sem remover a dispensa.
    pub(crate) fn pending(&self, url: &str) -> bool {
        self.0.borrow().iter().any(|end| end == url)
    }
}

pub(crate) fn decide(web: u32, main: u32, signal: u32) -> Decision {
    if !gate("download", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return Decision::default();
    }
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let decision = checked(unsafe { ffi::walden_download_v1(web, main, signal) });
    // A falha fechada por estado fora do contrato não pode ficar calada.
    if decision.allow == 0 && decision.reason != MOTIVO_DOWNLOAD {
        eprintln!(
            "walden: pedido de navegação em estado fora do contrato web={web} quadro={main} sinal={signal}"
        );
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
    fn the_download_navigation_is_refused_with_the_named_reason() {
        let decision = decide(1, 1, 1);
        assert_eq!((decision.allow, decision.reason), (0, MOTIVO_DOWNLOAD));
    }

    #[test]
    fn ordinary_navigation_is_unchanged() {
        // Quadro principal sem sinal navega como antes.
        let decision = decide(1, 1, 0);
        assert_eq!((decision.allow, decision.reason), (1, 0));
        // Sub-quadro com sinal passa intacto: só o quadro principal é
        // avaliado.
        let decision = decide(1, 0, 1);
        assert_eq!((decision.allow, decision.reason), (1, 0));
        // Esquema não web segue o comportamento existente do host.
        let decision = decide(0, 1, 1);
        assert_eq!((decision.allow, decision.reason), (1, 0));
    }

    #[test]
    fn the_host_extension_list_is_covered_by_the_rule_cases() {
        // Extensão presente: a regra nega no quadro principal.
        for ext in EXTENSOES {
            let url = Url::parse(&format!("https://exemplo.teste/arquivo.{ext}")).unwrap();
            assert!(signal(&url), "{ext}");
            let decision = decide(1, 1, u32::from(signal(&url)));
            assert_eq!(
                (decision.allow, decision.reason),
                (0, MOTIVO_DOWNLOAD),
                "{ext}"
            );
        }
        // Extensão ausente (ou página comum): a regra permite.
        for path in [
            "pagina.html",
            "imagem.png",
            "documento.pdf",
            "video.mp4",
            "pasta/",
        ] {
            let url = Url::parse(&format!("https://exemplo.teste/{path}")).unwrap();
            assert!(!signal(&url), "{path}");
            let decision = decide(1, 1, u32::from(signal(&url)));
            assert_eq!((decision.allow, decision.reason), (1, 0), "{path}");
        }
    }

    #[test]
    fn an_unknown_state_fails_closed() {
        for (web, main, sinal) in [(2, 1, 1), (1, 2, 1), (1, 1, 2), (3, 3, 3)] {
            let decision = decide(web, main, sinal);
            assert_eq!(decision.allow, 0, "{web}/{main}/{sinal}");
            // A recusa de estado desconhecido é falha fechada, não a
            // recusa legítima de provável download.
            assert_ne!(decision.reason, MOTIVO_DOWNLOAD, "{web}/{main}/{sinal}");
        }
    }

    #[test]
    fn the_waiver_list_stays_bounded() {
        let waivers = Waivers::default();
        // Endereços acima de 8192 bytes nem entram na lista.
        let longo = format!("https://exemplo.teste/{}", "a".repeat(8192));
        waivers.record(&longo);
        assert!(!waivers.pending(&longo));
        // A lista guarda no máximo 64: a 65ª entrada descarta a mais
        // antiga, e a memória não cresce com uma página que navega
        // sozinha para milhares de endereços .zip.
        for i in 0..70 {
            waivers.record(&format!("https://exemplo.teste/{i}.zip"));
        }
        let list = waivers.0.borrow();
        assert_eq!(list.len(), 64);
        // O mais antigo saiu; o mais novo está.
        assert!(!waivers.pending("https://exemplo.teste/0.zip"));
        assert!(waivers.pending("https://exemplo.teste/69.zip"));
        // Ainda cabe: quem já estava na lista continua consultável até
        // sair pelo limite.
        assert!(waivers.pending("https://exemplo.teste/6.zip"));
    }
}
