use adblock::{Engine, request::Request};
use http::{StatusCode, header};
use servo::{WebResourceLoad, WebResourceResponse};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use url::Url;

pub const EXAMPLE: &str = "midia.walden.invalid";
pub const ORBIT: &str = "https://midia.walden.invalid/orbita";
pub const SATURN: &str = "https://midia.walden.invalid/saturno";
pub const PROBE: &str = "https://midia.walden.invalid/teste-de-rede";
const AD: &str = "ads.walden.invalid";
pub const FILTERS: &str = include_str!("../assets/filtros.txt");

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

pub struct Shield {
    engine: Engine,
    pub exceptions: RefCell<Vec<String>>,
}

impl Shield {
    pub fn new(exceptions: Vec<String>) -> Rc<Self> {
        Rc::new(Self {
            engine: Engine::new_with_list_text(FILTERS),
            exceptions: RefCell::new(exceptions),
        })
    }

    pub fn enabled(&self, host: &str) -> bool {
        !self.exceptions.borrow().iter().any(|s| s == host)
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
        self.engine.check_network_request(&request).should_block()
    }

    pub fn respond(&self, top: Option<Url>, load: WebResourceLoad, count: &Cell<u32>) {
        let req = load.request();
        let url = req.url.as_url();
        let denied = !req.is_for_main_frame
            && top.as_ref().is_some_and(|origin| {
                // O quadro principal tem decisão própria: a regra Blood
                // (walden_destino_local_v1) via request_navigation. Aqui
                // o escudo segue dono só do caminho de sub-quadro.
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
            // Entrega 2: este é o canal de E/S em nome do conteúdo. O que
            // pode ser servido, e em qual faixa, é decisão da regra Blood
            // (walden_clip_range_v2); um recurso fora da regra é cancelado,
            // nunca respondido com um corpo vazio ou com acesso a arquivos.
            let range = req.headers.get(header::RANGE).and_then(|r| r.to_str().ok());
            let (kind, ty, body) = example(url.path());
            let decision = crate::model::clip_decision(kind, range.unwrap_or(""), body.len());
            let mut response = WebResourceResponse::new(url.clone());
            if decision.serve != 1 {
                load.intercept(response).cancel();
                return;
            }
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
                if range.is_some() {
                    if let Some((start, end)) = slice(body.len(), decision.first, decision.length) {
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

// A regra Blood (walden_clip_range_v2) limita a decisão; esta conversão só
// traduz a decisão em índices do corpo embutido.
fn slice(body_len: usize, first: u64, length: u64) -> Option<(usize, usize)> {
    let start = usize::try_from(first).ok()?;
    let count = usize::try_from(length).ok()?;
    let end = start.checked_add(count.checked_sub(1)?)?;
    (end < body_len).then_some((start, end))
}

// Reserved, offline host. No server or filesystem access is exposed to
// content. The kinds feed the Blood decision (walden_clip_range_v2):
// RECURSO_MIDIA serves with ranges, RECURSO_PAGINA whole, unknown is denied.
fn example(path: &str) -> (u32, &'static str, &'static [u8]) {
    use crate::model::{RECURSO_MIDIA, RECURSO_PAGINA};
    macro_rules! movie {
        ($title:literal, $file:literal) => { concat!(
            r#"<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>"#,$title,
            r#"</title><style>*{box-sizing:border-box}body{margin:0;background:#0b151e;color:#f2f7fa;font:15px 'Segoe UI',sans-serif}main{max-width:1130px;width:89%;margin:4vh auto}video{display:block;width:100%;max-height:69vh;background:#020406;border-radius:14px}h1{font:normal 32px Georgia;margin:24px 0 8px}p{margin:0;color:#b6cbd7;line-height:1.6}</style><main><video controls autoplay muted loop playsinline src="/v/"#,$file,
            r#".webm"></video><h1>"#,$title,
            r#"</h1><p>Clique com o botão direito no vídeo para abrir em Picture-in-Picture.</p></main></html>"#
        ).as_bytes() };
    }
    match path {
        "/teste-de-rede" => (
            RECURSO_PAGINA,
            "text/html; charset=utf-8",
            br#"<!doctype html><meta charset="utf-8"><title>protegido</title><script src="https://ads.walden.invalid/prova.js"></script>"#,
        ),
        "/v/orbita.webm" => (
            RECURSO_MIDIA,
            "video/webm",
            include_bytes!("../assets/orbita.webm"),
        ),
        "/v/saturno.webm" => (
            RECURSO_MIDIA,
            "video/webm",
            include_bytes!("../assets/saturno.webm"),
        ),
        "/orbita" => (
            RECURSO_PAGINA,
            "text/html; charset=utf-8",
            movie!("Órbita baixa", "orbita"),
        ),
        "/saturno" => (
            RECURSO_PAGINA,
            "text/html; charset=utf-8",
            movie!("Os anéis de Saturno", "saturno"),
        ),
        _ => (0, "text/plain", b""),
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
        use crate::model::{clip_decision, RECURSO_MIDIA};
        let sought = clip_decision(RECURSO_MIDIA, "bytes=3-", 7);
        assert_eq!(slice(7, sought.first, sought.length), Some((3, 6)));
        let clamped = clip_decision(RECURSO_MIDIA, "bytes=1-400", 7);
        assert_eq!(slice(7, clamped.first, clamped.length), Some((1, 6)));
        for invalid in ["bytes=11-12", "bytes=5-1"] {
            let denied = clip_decision(RECURSO_MIDIA, invalid, 7);
            assert_eq!(slice(7, denied.first, denied.length), None, "{invalid}");
        }
    }
}
