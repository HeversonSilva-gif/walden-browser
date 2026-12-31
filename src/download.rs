//! Fetch a consented download and write it into the folder the person chose.
//! The file is never opened, started or handed to another program.
use crate::{model::download, network::EXAMPLE};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;

pub const LIMIT: u64 = 64 * 1024 * 1024;
const NOTICE: &[u8] =
    "<!doctype html><meta charset=\"utf-8\"><title>Download</title><p>O Walden pediu confirmação para baixar este arquivo.</p>"
        .as_bytes();

pub fn notice() -> &'static [u8] {
    NOTICE
}

/// Hold a main-frame GET whose path looks like a file. Unknown origin still
/// holds the bytes so Servo does not render them. Nested frames keep loading.
pub fn hold(url: &Url, main_frame: bool, method: &str) -> bool {
    main_frame
        && method.eq_ignore_ascii_case("GET")
        && url.host_str() != Some(EXAMPLE)
        && download::candidate(true, url.path())
}

pub fn offer(url: &Url, main_frame: bool) -> Option<(String, String)> {
    if !hold(url, main_frame, "GET") {
        return None;
    }
    let origin = download::request_origin(url)?;
    let name = download::file_name(url.path())?;
    let decision = download::decide(Some(&origin), None, download::PENDING, true);
    (decision.show != 0).then_some((origin, name))
}

pub fn save(url: &Url, folder: &Path, name: &str) -> Result<PathBuf, String> {
    let origin = download::request_origin(url).ok_or("Origem do download desconhecida.")?;
    let folder_text = folder.to_str().ok_or("Pasta de destino desconhecida.")?;
    if !download::folder_ok(folder_text) {
        return Err("Pasta de destino desconhecida.".into());
    }
    let decision = download::decide(Some(&origin), Some(folder_text), download::ACCEPT, true);
    if decision.save == 0 || decision.execute != 0 {
        return Err("O download foi recusado.".into());
    }
    if name.is_empty() || name.contains(['/', '\\', ':']) {
        return Err("Nome de arquivo recusado.".into());
    }
    let dest = folder.join(name);
    if dest.exists() {
        return Err("Já existe um arquivo com esse nome na pasta escolhida.".into());
    }
    let part = folder.join(format!("{name}.walden-part"));
    let _ = fs::remove_file(&part);
    match fetch(url, &part) {
        Ok(()) => {
            fs::rename(&part, &dest).map_err(|e| {
                let _ = fs::remove_file(&part);
                format!("Não foi possível gravar o arquivo. {e}")
            })?;
            Ok(dest)
        }
        Err(error) => {
            let _ = fs::remove_file(&part);
            Err(error)
        }
    }
}

fn fetch(url: &Url, part: &Path) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent("Walden")
        .build()
        .into();
    let origin = download::request_origin(url).ok_or("Origem do download desconhecida.")?;
    let mut current = url.clone();
    for _ in 0..=5 {
        match download::request_origin(&current) {
            Some(now) if now == origin => {}
            _ => return Err("Origem do download desconhecida.".into()),
        }
        let response = agent
            .get(current.as_str())
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|_| "Não foi possível baixar o arquivo.".to_string())?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .ok_or("Redirecionamento sem destino.")?;
            current = current
                .join(location)
                .map_err(|_| "Redirecionamento inválido.".to_string())?;
            continue;
        }
        if status != 200 {
            return Err("O servidor recusou o download.".into());
        }
        if let Some(length) = response
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            && length > LIMIT
        {
            return Err("O arquivo passa do limite de 64 MiB.".into());
        }
        let mut reader = response.into_body().into_reader();
        let mut file =
            File::create(part).map_err(|e| format!("Não foi possível criar o arquivo. {e}"))?;
        let mut buf = [0u8; 65536];
        let mut written = 0u64;
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|_| "A leitura do download falhou.".to_string())?;
            if n == 0 {
                break;
            }
            written = written.saturating_add(n as u64);
            if written > LIMIT {
                return Err("O arquivo passa do limite de 64 MiB.".into());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Não foi possível gravar o arquivo. {e}"))?;
        }
        file.flush()
            .map_err(|e| format!("Não foi possível gravar o arquivo. {e}"))?;
        return Ok(());
    }
    Err("Redirecionamentos demais no download.".into())
}
