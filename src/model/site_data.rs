//! Origin and site matching stay in the host. Blood only sees numeric facts.
use super::{checked, ffi};
use url::Url;

pub const HOLD: u32 = 2;
pub const ARM: u32 = 3;
pub const APPLY: u32 = 4;
pub const DISARM: u32 = 5;

pub type Input = ffi::walden_SiteDataInput;
pub type Plan = ffi::walden_SiteDataPlan;
pub type Facts = ffi::walden_SiteDataFacts;
pub type View = ffi::walden_SiteDataView;

pub fn decide(input: Input) -> Plan {
    // SAFETY: the decision record is copied. No origin string crosses the ABI.
    checked(unsafe { ffi::walden_site_data_v1(&input) })
}

pub fn view(facts: Facts) -> View {
    // SAFETY: numeric engine facts only. No cookie value crosses the ABI.
    checked(unsafe { ffi::walden_site_view_v1(&facts) })
}

pub fn event(command: u32) -> u32 {
    // SAFETY: a command number in, a decision event out.
    checked(unsafe { ffi::walden_site_event_v1(command) })
}

pub fn armed(panel_open: bool, confirm: bool, origin_same: bool) -> bool {
    // SAFETY: three flags in, one flag out.
    checked(unsafe { ffi::walden_site_arm_v1(panel_open.into(), confirm.into(), origin_same.into()) }) != 0
}

pub fn origin_of(url: &Url) -> Option<String> {
    super::web_url(url).then(|| url.origin().ascii_serialization())
}

pub fn site_of(host: &str, listed: &[String]) -> Option<String> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() { return None; }
    listed.iter().map(|name| name.trim_end_matches('.').to_ascii_lowercase())
        .filter(|name| !name.is_empty() && (host == *name || host.ends_with(&format!(".{name}"))))
        .max_by_key(|name| name.len())
}

pub fn cookie_names(names: impl IntoIterator<Item = String>) -> (u32, String) {
    let mut shown = Vec::new();
    let mut total = 0u32;
    for name in names {
        let clean: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
        if clean.is_empty() { continue; }
        total = total.saturating_add(1);
        if shown.len() < 24 { shown.push(clean); }
    }
    let extra = total.saturating_sub(shown.len() as u32);
    let mut text = if shown.is_empty() { "Nenhum nome de cookie foi listado para esta origem.".into() } else { shown.join(", ") };
    if extra != 0 { text.push_str(&format!(" e mais {extra}")); }
    (total, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_keeps_scheme_host_and_port_without_the_path() {
        let url = Url::parse("https://www.example.com:8443/conta?x=1#topo").unwrap();
        assert_eq!(
            origin_of(&url).as_deref(),
            Some("https://www.example.com:8443")
        );
        assert!(origin_of(&Url::parse("about:blank").unwrap()).is_none());
        assert!(origin_of(&Url::parse("https://user:secret@example.com/").unwrap()).is_none());
    }

    #[test]
    fn site_prefers_the_longest_engine_name_for_the_host() {
        let listed = vec!["example.com".into(), "com".into(), "other.test".into()];
        assert_eq!(
            site_of("WWW.Example.COM", &listed).as_deref(),
            Some("example.com")
        );
        assert!(site_of("localhost", &[]).is_none());
        assert!(site_of("www.example.com", &["other.test".into()]).is_none());
        assert!(site_of("", &listed).is_none());
    }

    #[test]
    fn cookie_list_shows_names_and_hides_control_characters() {
        let (count, text) = cookie_names(["sid".into(), "a\nb".into(), "".into()]);
        assert_eq!(count, 2);
        assert_eq!(text, "sid, ab");
        let many: Vec<String> = (0..26).map(|i| format!("c{i}")).collect();
        let (count, text) = cookie_names(many);
        assert_eq!(count, 26);
        assert!(text.ends_with(" e mais 2"));
        assert!(!text.contains("c24"));
    }
}
