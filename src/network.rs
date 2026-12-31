use adblock::{Engine, request::Request};
use http::{StatusCode, header};
use ring::signature::{ED25519, UnparsedPublicKey};
use servo::{WebResourceLoad, WebResourceResponse};
use std::{
    cell::{Cell, RefCell},
    env, fs,
    path::{Path, PathBuf},
    rc::Rc,
};
use url::Url;

pub const EXAMPLE: &str = "midia.walden.invalid";
pub const ORBIT: &str = "https://midia.walden.invalid/orbita";
pub const SATURN: &str = "https://midia.walden.invalid/saturno";
pub const PROBE: &str = "https://midia.walden.invalid/teste-de-rede";
const AD: &str = "ads.walden.invalid";
pub const FILTERS: &str = include_str!("../assets/filtros.txt");
const MAX_LIST: u64 = 512 * 1024;
const PUBLIC_KEY_HEX: &str = include_str!("../updater/chave-publica.hex");

// Defense in depth for local services, especially the optional model server.
// Check literal destinations before consulting site exceptions. This does
// not resolve DNS and is not a substitute for network isolation in the engine.
fn local_service(url: &Url) -> bool {
    use url::Host;
    let local_v4 = |ip: std::net::Ipv4Addr| {
        ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
    };
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local")
        }
        Some(Host::Ipv4(ip)) => local_v4(ip),
        Some(Host::Ipv6(ip)) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some_and(local_v4)
        }
        None => false,
    }
}

struct ActiveList {
    text: String,
    generation: u32,
    signature: Option<Vec<u8>>,
    selectors: Vec<String>,
}

pub struct Shield {
    engine: RefCell<Engine>,
    list: RefCell<ActiveList>,
    folder: Option<PathBuf>,
    pub exceptions: RefCell<Vec<String>>,
}

impl Shield {
    pub fn new(exceptions: Vec<String>) -> Rc<Self> {
        Self::open(exceptions, None)
    }

    pub fn open(exceptions: Vec<String>, folder: Option<PathBuf>) -> Rc<Self> {
        let bundled = parse_list(FILTERS.as_bytes()).unwrap_or(ActiveList {
            text: FILTERS.to_owned(),
            generation: 2,
            signature: None,
            selectors: Vec::new(),
        });
        let shield = Rc::new(Self {
            engine: RefCell::new(Engine::new_with_list_text(&bundled.text)),
            list: RefCell::new(bundled),
            folder: folder.clone(),
            exceptions: RefCell::new(exceptions),
        });
        if let Some(dir) = folder.as_ref() {
            shield.consider_path(
                &dir.join("filtros-ativos.txt"),
                &dir.join("filtros-ativos.sig"),
            );
        }
        for dir in sidecar_dirs() {
            shield.consider_path(&dir.join("filtros.txt"), &dir.join("filtros.sig"));
        }
        shield
    }

    pub fn enabled(&self, host: &str) -> bool {
        !self.exceptions.borrow().iter().any(|s| s == host)
    }

    fn consider_path(&self, list: &Path, signature: &Path) {
        let Ok(bytes) = read_limited(list) else {
            return;
        };
        let Ok(sig) = read_signature(signature) else {
            return;
        };
        self.consider_bytes(&bytes, &sig);
    }

    fn consider_bytes(&self, bytes: &[u8], signature: &[u8]) -> bool {
        let current = self.list.borrow().generation;
        let parsed = parse_list(bytes);
        let (scan, _) = crate::model::filter_list::scan(bytes);
        let signature_ok = verify_list(bytes, signature);
        let decision = crate::model::filter_list::offer(current, scan, true, signature_ok);
        let same = crate::model::filter_list::decide(crate::model::filter_list::Input {
            current_generation: current,
            candidate_generation: scan.generation,
            present: 1,
            signature_ok: u32::from(signature_ok),
            parse_ok: scan.parse_ok,
            size_ok: scan.size_ok,
        });
        if !crate::model::filter_list::swap(decision, same) {
            return false;
        }
        let Some(mut next) = parsed else {
            return false;
        };
        next.signature = Some(signature.to_vec());
        *self.engine.borrow_mut() = Engine::new_with_list_text(&next.text);
        if crate::model::filter_list::persist(decision) {
            if let (Some(dir), Some(sig)) = (self.folder.as_ref(), next.signature.as_ref()) {
                let _ = persist_list(dir, &next.text, sig);
            }
        }
        *self.list.borrow_mut() = next;
        true
    }

    pub fn cosmetic_script(&self, url: &Url) -> Option<String> {
        let host = url.host_str().unwrap_or_default();
        if !crate::model::filter_list::cosmetic(self.enabled(host), true) {
            return None;
        }
        let resources = self.engine.borrow().url_cosmetic_resources(url.as_str());
        let mut selectors: Vec<String> = resources.hide_selectors.into_iter().collect();
        let (scan, listed) = crate::model::filter_list::scan(self.list.borrow().text.as_bytes());
        if !resources.generichide && crate::model::filter_list::cosmetic_ready(scan) {
            selectors.extend(listed);
        }
        selectors.retain(|selector| {
            usable_selector(selector) && !resources.exceptions.contains(selector)
        });
        selectors.sort();
        selectors.dedup();
        if selectors.is_empty() {
            return None;
        }
        let css = format!("{}{{display:none!important}}", selectors.join(","));
        let encoded = serde_json::to_string(&css).ok()?;
        Some(format!(
            "(()=>{{const c={encoded};let s=document.getElementById('walden-cosmetic');if(!s){{s=document.createElement('style');s.id='walden-cosmetic';(document.documentElement||document.head).appendChild(s);}}s.textContent=c;}})()"
        ))
    }

    fn blocked(&self, url: &Url, origin: &Url, kind: &str, method: &str) -> bool {
        if local_service(url)
            && (!local_service(origin)
                || (url.port_or_known_default() == Some(11434) && url.origin() != origin.origin()))
        {
            return true;
        }
        if !self.enabled(origin.host_str().unwrap_or_default()) {
            return false;
        }
        let Ok(request) = Request::new(url.as_str(), origin.as_str(), kind, method) else {
            return false;
        };
        self.engine
            .borrow()
            .check_network_request(&request)
            .should_block()
    }

    pub fn respond(&self, top: Option<Url>, load: WebResourceLoad, count: &Cell<u32>) {
        let req = load.request();
        let url = req.url.as_url();
        let denied = !req.is_for_main_frame
            && top.as_ref().is_some_and(|origin| {
                if url.host_str() == Some(EXAMPLE) {
                    return false;
                }
                let ty = format!("{:?}", req.destination).to_ascii_lowercase();
                self.blocked(url, origin, &ty, req.method.as_str())
            });
        if denied {
            let response = WebResourceResponse::new(url.clone());
            count.set(count.get().saturating_add(1));
            load.intercept(response).cancel();
            return;
        }
        // A synthetic ad tests Servo's real subresource path. Even with the
        // shield disabled neither reserved origin ever goes to the network.
        if url.host_str() == Some(AD) {
            let mut response = WebResourceResponse::new(url.clone());
            response.headers.insert(
                header::CONTENT_TYPE,
                "application/javascript".parse().unwrap(),
            );
            response
                .headers
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            let mut stream = load.intercept(response);
            stream.send_body_data(b"document.title='carregado'".to_vec());
            stream.finish();
            return;
        }
        if url.host_str() == Some(EXAMPLE) {
            let mut response = WebResourceResponse::new(url.clone());
            let range = req.headers.get(header::RANGE).and_then(|r| r.to_str().ok());
            let (ty, body) = example(url.path());
            response
                .headers
                .insert(header::CONTENT_TYPE, ty.parse().unwrap());
            response
                .headers
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            let policy = if url.path() == "/teste-de-rede" {
                "default-src 'none'; script-src https://ads.walden.invalid"
            } else {
                "default-src 'none'; style-src 'unsafe-inline'; media-src 'self'"
            };
            response
                .headers
                .insert(header::CONTENT_SECURITY_POLICY, policy.parse().unwrap());
            let mut bytes = body;
            if ty.starts_with("video/") {
                response
                    .headers
                    .insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
                if let Some((start, end)) = range.and_then(|r| byte_range(r, body.len())) {
                    response.status_code = StatusCode::PARTIAL_CONTENT;
                    response.status_message = b"Partial Content".to_vec();
                    response.headers.insert(
                        header::CONTENT_RANGE,
                        format!("bytes {start}-{end}/{}", body.len())
                            .parse()
                            .unwrap(),
                    );
                    bytes = &body[start..=end];
                }
            }
            response.headers.insert(
                header::CONTENT_LENGTH,
                bytes.len().to_string().parse().unwrap(),
            );
            let mut stream = load.intercept(response);
            for block in bytes.chunks(65536) {
                stream.send_body_data(block.to_vec());
            }
            stream.finish();
        }
    }
}

fn sidecar_dirs() -> Vec<PathBuf> {
    let Ok(exe) = env::current_exe() else {
        return Vec::new();
    };
    let Some(dir) = exe.parent() else {
        return Vec::new();
    };
    let mut dirs = vec![dir.join("listas")];
    if dir
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name == "versoes")
    {
        if let Some(root) = dir.parent().and_then(Path::parent) {
            dirs.push(root.join("listas"));
        }
    }
    dirs
}

fn read_limited(path: &Path) -> std::io::Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_LIST {
        return Err(std::io::Error::other("lista grande demais"));
    }
    fs::read(path)
}

fn read_signature(path: &Path) -> std::io::Result<Vec<u8>> {
    let raw = fs::read(path)?;
    if raw.len() == 64 {
        return Ok(raw);
    }
    let text = std::str::from_utf8(&raw).unwrap_or("").trim();
    decode_hex(text).ok_or_else(|| std::io::Error::other("assinatura inválida"))
}

fn persist_list(dir: &Path, text: &str, signature: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    write_replace(&dir.join("filtros-ativos.txt"), text.as_bytes())?;
    write_replace(&dir.join("filtros-ativos.sig"), signature)
}

fn write_replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn parse_list(bytes: &[u8]) -> Option<ActiveList> {
    let (scan, selectors) = crate::model::filter_list::scan(bytes);
    if scan.parse_ok == 0 {
        return None;
    }
    Some(ActiveList {
        text: std::str::from_utf8(bytes).ok()?.to_owned(),
        generation: scan.generation,
        signature: None,
        selectors,
    })
}

fn usable_selector(selector: &str) -> bool {
    let selector = selector.trim();
    !selector.is_empty()
        && !selector.starts_with("+js")
        && !selector.contains(['{', '}', '<', '\n', '\r'])
}

fn public_key() -> Option<[u8; 32]> {
    let bytes = decode_hex(PUBLIC_KEY_HEX.trim())?;
    bytes.try_into().ok()
}

fn verify_list(bytes: &[u8], signature: &[u8]) -> bool {
    let Some(key) = public_key() else {
        return false;
    };
    signature.len() == 64
        && UnparsedPublicKey::new(&ED25519, key)
            .verify(bytes, signature)
            .is_ok()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

fn byte_range(s: &str, len: usize) -> Option<(usize, usize)> {
    let range = crate::model::clip_range(s, len);
    let first = usize::try_from(range.first).ok()?;
    let count = usize::try_from(range.length).ok()?;
    let end = first.checked_add(count.checked_sub(1)?)?;
    (end < len).then_some((first, end))
}

// Reserved, offline host. No server or filesystem access is exposed to content.
fn example(path: &str) -> (&'static str, &'static [u8]) {
    macro_rules! movie {
        ($title:literal, $file:literal) => { concat!(
            r#"<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>"#,$title,
            r#"</title><style>*{box-sizing:border-box}body{margin:0;background:#0b151e;color:#f2f7fa;font:15px 'Segoe UI',sans-serif}main{max-width:1130px;width:89%;margin:4vh auto}video{display:block;width:100%;max-height:69vh;background:#020406;border-radius:14px}h1{font:normal 32px Georgia;margin:24px 0 8px}p{margin:0;color:#b6cbd7;line-height:1.6}</style><main><video controls autoplay muted loop playsinline src="/v/"#,$file,
            r#".webm"></video><h1>"#,$title,
            r#"</h1><p>Clique com o botão direito no vídeo para abrir em Picture-in-Picture.</p></main></html>"#
        ).as_bytes() };
    }
    match path {
        "/teste-de-rede" => ("text/html; charset=utf-8",br#"<!doctype html><meta charset="utf-8"><title>protegido</title><script src="https://ads.walden.invalid/prova.js"></script>"#),
        "/teste-cosmetico" => ("text/html; charset=utf-8",br#"<!doctype html><meta charset="utf-8"><title>cosmetico</title><div class="walden-ad-fixture">anuncio</div><p id="conteudo">texto visivel</p>"#),
        "/v/orbita.webm" => ("video/webm",include_bytes!("../assets/orbita.webm")),
        "/v/saturno.webm" => ("video/webm",include_bytes!("../assets/saturno.webm")),
        "/orbita" => ("text/html; charset=utf-8",movie!("Órbita baixa","orbita")),
        "/saturno" => ("text/html; charset=utf-8",movie!("Os anéis de Saturno","saturno")),
        _ => ("text/plain",b""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ad_exception_does_not_grant_access_to_local_services() {
        let shield = Shield::new(vec!["site.example".into()]);
        let site = Url::parse("https://site.example/").unwrap();
        let dev = Url::parse("http://127.0.0.1:9133/").unwrap();
        for here in [
            "http://localhost.:11434",
            "http://127.0.0.1:11434/",
            "http://[::1]:11434",
            "http://[::ffff:127.0.0.1]:11434",
            "http://192.168.0.1/",
            "http://[fe80::1]/",
        ] {
            let url = Url::parse(here).unwrap();
            assert!(shield.blocked(&url, &site, "fetch", "POST"));
            if url.port() == Some(11434) {
                assert!(shield.blocked(&url, &dev, "fetch", "POST"));
            }
        }
        assert!(!shield.blocked(&dev.join("/video.webm").unwrap(), &dev, "media", "GET"));
        assert!(!shield.blocked(&site, &site, "image", "GET"));
    }
    #[test]
    fn block_and_make_exception_only_for_this_site() {
        let s = Shield::new(vec!["permissao.example".into()]);
        let tracker = Url::parse("https://a.doubleclick.net/banner.js").unwrap();
        let page = Url::parse("https://noticias.example/artigo").unwrap();
        assert!(s.blocked(&tracker, &page, "script", "GET"));
        assert!(!s.blocked(
            &tracker,
            &Url::parse("https://permissao.example").unwrap(),
            "script",
            "GET"
        ));
        assert!(!s.blocked(
            &Url::parse("https://doubleclick.net.example").unwrap(),
            &page,
            "image",
            "GET"
        ));
    }
    #[test]
    fn clips_can_be_sought_without_invalid_slices() {
        assert_eq!(byte_range("bytes=3-", 7), Some((3, 6)));
        assert_eq!(byte_range("bytes=1-400", 7), Some((1, 6)));
        assert_eq!(byte_range("bytes=11-12", 7), None);
        assert_eq!(byte_range("bytes=5-1", 7), None);
    }
    #[test]
    fn known_cosmetic_rule_hides_the_fixture_selector() {
        let shield = Shield::new(Vec::new());
        let page = Url::parse("https://midia.walden.invalid/teste-cosmetico").unwrap();
        let script = shield.cosmetic_script(&page).expect("regra cosmética");
        assert!(script.contains(".walden-ad-fixture"));
        assert!(script.contains("display:none!important"));
    }
    #[test]
    fn broken_update_keeps_the_previous_list() {
        let shield = Shield::new(Vec::new());
        let before = shield.list.borrow().text.clone();
        let generation = shield.list.borrow().generation;
        assert!(!shield.consider_bytes(b"! walden-generation: 9\n||ads.example^\n", &[0; 64]));
        assert!(!shield.consider_bytes(b"", &[0; 64]));
        assert!(!shield.consider_bytes(&[0xff, 0xfe], &[0; 64]));
        assert_eq!(shield.list.borrow().text, before);
        assert_eq!(shield.list.borrow().generation, generation);
        let page = Url::parse("https://noticias.example/").unwrap();
        assert!(
            shield
                .cosmetic_script(&page)
                .unwrap()
                .contains(".walden-ad-fixture")
        );
    }
}
