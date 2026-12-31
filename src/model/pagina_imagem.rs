//! A exportação da página como imagem é decisão da regra Blood
//! `walden_pagina_imagem_v1` (core/pagina_imagem.blood): a fronteira
//! transporta só os fatos numéricos (aba privada? aba viva?) e devolve a
//! permissão com o motivo nomeado. O destino do arquivo nunca vem do núcleo:
//! é a pasta que o usuário escolhe no diálogo, fora do perfil
//! (`%LOCALAPPDATA%\Walden`).
use super::{HOST_ORIGIN, checked, ffi, gate};

// Motivo espelhado em core/pagina_imagem.blood: 1 aba privada. A recusa
// legítima da regra não é anomalia; qualquer outro motivo de recusa é.
pub(crate) const MOTIVO_PRIVADA: u32 = 1;

#[derive(Default)]
pub(crate) struct Decision {
    pub allow: u32,
    pub reason: u32,
}

pub(crate) fn decide(private: bool, live: bool) -> Decision {
    if !gate("pagina_imagem", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return Decision::default();
    }
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let decision = checked(unsafe {
        ffi::walden_pagina_imagem_v1(u32::from(private), u32::from(live))
    });
    // A falha fechada por estado fora do contrato não pode ficar calada.
    if decision.allow == 0 && decision.reason != MOTIVO_PRIVADA {
        eprintln!(
            "walden: pedido de captura em estado fora do contrato privada={} viva={}",
            u32::from(private),
            u32::from(live)
        );
    }
    Decision {
        allow: decision.allow,
        reason: decision.reason,
    }
}

// Nome sugerido no diálogo: o título da página sem os caracteres que o
// Windows recusa em nome de arquivo, ou "pagina" quando não há título.
pub(crate) fn file_name(title: Option<&str>) -> String {
    let cleaned: String = title
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            other => other,
        })
        .collect();
    let name: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut name: String = name.chars().take(60).collect();
    if name.is_empty() {
        name = "pagina".to_string();
    }
    name.push_str(".png");
    name
}

// O coletor da captura assíncrona: o PNG vai exatamente para o caminho
// escolhido no diálogo — nunca para o perfil. Teste do caminho, não da
// captura: o comportamento real do `take_screenshot` só se observa em
// Windows (fonte: docs.rs/crate/servo/0.9.0/source/webview.rs — sem rect,
// a captura é do viewport).
pub(crate) struct Export(pub(crate) std::path::PathBuf);

impl Export {
    pub(crate) fn save(&self, result: Result<servo::RgbaImage, servo::ScreenshotCaptureError>) {
        match result {
            Ok(image) => {
                if let Err(e) = image.save(&self.0) {
                    eprintln!(
                        "walden: falha ao gravar a captura em {}: {e}",
                        self.0.display()
                    );
                }
            }
            Err(e) => eprintln!("walden: a captura da página falhou: {e:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_in_a_private_tab_is_refused_by_the_rule() {
        let decision = decide(true, true);
        assert_eq!((decision.allow, decision.reason), (0, MOTIVO_PRIVADA));
        // Uma aba comum e viva é a única situação que permite.
        let decision = decide(false, true);
        assert_eq!((decision.allow, decision.reason), (1, 0));
    }

    #[test]
    fn an_unknown_state_fails_closed() {
        for (private, live) in [(false, false), (true, false)] {
            let decision = decide(private, live);
            assert_eq!(decision.allow, 0, "{private}/{live}");
            // A recusa de estado desconhecido é falha fechada, não a
            // recusa legítima de aba privada.
            assert_ne!(decision.reason, MOTIVO_PRIVADA, "{private}/{live}");
        }
    }

    #[test]
    fn the_export_lands_on_the_chosen_path_and_never_in_the_profile() {
        let base = std::env::temp_dir().join(format!("walden-teste-{}", std::process::id()));
        let chosen = base.join("escolhida");
        // Emula a pasta do perfil (%LOCALAPPDATA%\Walden): ninguém escreve aqui.
        let profile = base.join("perfil");
        std::fs::create_dir_all(&chosen).unwrap();
        std::fs::create_dir_all(&profile).unwrap();

        let path = chosen.join("pagina.png");
        Export(path.clone()).save(Ok(servo::RgbaImage::new(2, 2)));

        // O PNG escolhido existe e começa com a assinatura do formato.
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // O perfil não recebeu arquivo nenhum.
        assert!(std::fs::read_dir(&profile).unwrap().next().is_none());

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn the_suggested_name_stays_a_valid_windows_file_name() {
        assert_eq!(file_name(Some("Documentação: Walden")), "Documentação Walden.png");
        assert_eq!(file_name(Some("a/b\\c*d?e\"f<g>h|i")), "a b c d e f g h i.png");
        assert_eq!(file_name(None), "pagina.png");
        assert_eq!(file_name(Some("\\/:*?\"<>|")), "pagina.png");
    }
}
