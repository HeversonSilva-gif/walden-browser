use adblock::{Engine, request::Request};
use http::{StatusCode, header};
use servo::{WebResourceLoad, WebResourceResponse};
use std::{
    cell::{Cell, RefCell},
    net::ToSocketAddrs,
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
// Check literal destinations before consulting site exceptions. Names that
// are not already local literals are resolved here; Blood decides the block.
// The engine still performs its own lookup. This is not network isolation.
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

    fn resolved_denied(&self, url: &Url, origin: Option<&Url>, main_frame: bool) -> bool {
        // Literal local hosts stay with local_service. This path only
        // asks DNS about a name the URL did not already mark local.
        if local_service(url) || matches!(url.host(), Some(url::Host::Ipv4(_) | url::Host::Ipv6(_)))
        {
            return false;
        }
        if url.host_str() == Some(EXAMPLE) || url.host_str() == Some(AD) {
            return false;
        }
        let Some(url::Host::Domain(name)) = url.host() else {
            return true;
        };
        if !main_frame && origin.is_none() {
            return false;
        }
        let port = url.port_or_known_default().unwrap_or(0);
        let packed = match (name, port).to_socket_addrs() {
            Ok(found) => found
                .map(|addr| crate::model::resolved_local::address(addr.ip()))
                .collect::<Vec<_>>(),
            Err(_) => Vec::new(),
        };
        let origin = origin.cloned().unwrap_or_else(|| url.clone());
        let facts = crate::model::resolved_local::Facts {
            resolved: u32::from(!packed.is_empty() && port != 0),
            origin_local: u32::from(local_service(&origin)),
            same_origin: u32::from(url.origin() == origin.origin()),
            port: u32::from(port),
            main_frame: u32::from(main_frame),
        };
        crate::model::resolved_local::decide(facts, &packed).allow == 0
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
        if denied || self.resolved_denied(url, top.as_ref(), req.is_for_main_frame) {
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
}
