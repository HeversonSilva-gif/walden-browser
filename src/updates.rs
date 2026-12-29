//! The desktop never receives signing material. Its only updater IPC is one
//! fixed command to the portable launcher, with a bounded JSON status reply.
use crate::{
    Wake,
    model::{Session, updates as policy},
};
use policy::{Event, Input};
use serde::Deserialize;
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use winit::event_loop::EventLoopProxy;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// A local request is shared only with its worker. It never enters the JSON.
// The event keeps its existing (Report, manual) shape and the panel still
// reads the exact kind, source, version and detail returned by the launcher.
#[derive(Debug)]
pub(crate) struct Request {
    launcher: PathBuf,
    github: bool,
    manual: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub kind: String,
    #[serde(skip)]
    pub(crate) receipt: Option<Arc<Request>>,
    pub source: String,
    // The launcher always includes this key, even for a null version.
    #[serde(deserialize_with = "Option::deserialize")]
    pub version: Option<String>,
    pub detail: String,
}

impl Report {
    fn error() -> Self {
        Self {
            kind: "error".into(),
            receipt: None,
            source: String::new(),
            version: None,
            detail: "O atualizador não respondeu. A versão atual foi mantida.".into(),
        }
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 4096 {
            return None;
        }
        serde_json::from_slice(bytes).ok()
    }

    fn status(&self, github: bool) -> &str {
        let name = self.kind.as_str();
        let source_ok = if name == "error" {
            self.source.is_empty()
        } else if github {
            github_source(&self.source)
        } else {
            self.source == "Pasta local"
        };
        if source_ok
            && name.len() <= 9
            && !self.detail.trim().is_empty()
            && !self.detail.chars().any(char::is_control)
        {
            name
        } else {
            ""
        }
    }
}

// Match the launcher's stable semver grammar without accepting a prefix,
// a prerelease, a build identifier, leading zeroes or integer overflow.
fn release(value: &str) -> Option<[u64; 3]> {
    if value.len() > 48 {
        return None;
    }
    let mut parts = value.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let word = parts.next()?;
        if (word.len() > 1 && word.starts_with('0')) || !word.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = word.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Version {
    Absent = 0,
    Running = 1,
    Newer = 2,
    Invalid = 3,
}

fn compare(version: Option<&str>) -> Version {
    let Some(candidate) = version else {
        return Version::Absent;
    };
    match (release(candidate), release(VERSION)) {
        (Some(a), Some(b)) if a == b => Version::Running,
        (Some(a), Some(b)) if a > b => Version::Newer,
        _ => Version::Invalid,
    }
}

fn github_source(source: &str) -> bool {
    let Some((owner, repo)) = source
        .strip_prefix("GitHub · ")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    let part = |s: &str| {
        !s.is_empty()
            && !s.starts_with(['-', '.'])
            && !s.ends_with(['-', '.'])
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    owner.len() <= 39
        && !owner.contains(['.', '_'])
        && part(owner)
        && repo.len() <= 100
        && part(repo)
}

pub(crate) struct Completion {
    pub checked: Option<u64>,
    pub notice: Option<String>,
}

#[derive(Default)]
pub struct Updates {
    pub launcher: Option<PathBuf>,
    pub report: Option<Report>,
    pub github: bool,
    pub busy: bool,
    pub confirm: bool,
    pub next: Option<Instant>,
    automatic: bool,
    last_attempt: u64,
    request: Option<Arc<Request>>,
    prepared: Option<String>,
}

fn launcher_for(path: &Path) -> Option<PathBuf> {
    let folder = path.parent()?;
    let versions = folder.parent()?;
    if path.file_name()? != "WaldenApp.exe"
        || folder.file_name()? != VERSION
        || versions.file_name()? != "versoes"
    {
        return None;
    }
    Some(versions.parent()?.join("Walden.exe"))
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Updates {
    pub fn detect(automatic: bool, last: u64) -> Self {
        let launcher = std::env::current_exe()
            .ok()
            .and_then(|path| launcher_for(&path))
            .filter(|path| path.is_file());
        let github = launcher
            .as_ref()
            .is_some_and(|p| p.with_file_name("canal.json").is_file());
        let mut updates = Self {
            launcher,
            github,
            ..Default::default()
        };
        let recovered = std::env::var("WALDEN_RECOVERED_VERSION").ok();
        updates.open(automatic, last, recovered, now());
        updates
    }

    pub(crate) fn input(&self) -> Input {
        Input {
            installed: self.launcher.is_some().into(),
            automatic: self.automatic.into(),
            busy: self.busy.into(),
            ready: self.ready().into(),
            confirmed: self.confirm.into(),
            last: self.last_attempt,
            ..Default::default()
        }
    }

    fn arm(&mut self, seconds: u64) {
        self.next = (seconds != 0).then(|| Instant::now() + Duration::from_secs(seconds));
    }

    fn open(&mut self, automatic: bool, last: u64, recovered: Option<String>, time: u64) {
        self.automatic = automatic;
        self.last_attempt = last;
        let input = Input {
            now: time,
            version: compare(recovered.as_deref()) as u32,
            ..self.input()
        };
        let plan = policy::plan(&Session::default(), Event::Open, input, "");
        if plan.recovered != 0 {
            self.report = Some(Report {
                kind: "recovered".into(),
                receipt: None,
                source: String::new(),
                version: recovered,
                detail: "A atualização não iniciou. Sua versão anterior foi mantida.".into(),
            });
        }
        self.arm(plan.delay_seconds);
    }

    pub fn set_automatic(&mut self, state: &Session, enabled: bool) -> bool {
        let input = Input {
            automatic: enabled.into(),
            now: now(),
            ..self.input()
        };
        let plan = policy::plan(state, Event::Preference, input, "");
        if plan.accepted == 0 {
            return false;
        }
        self.automatic = enabled;
        self.arm(plan.delay_seconds);
        true
    }

    // This is a display flag. Restart also requires a validated receipt.
    pub fn ready(&self) -> bool {
        self.report
            .as_ref()
            .is_some_and(|s| s.kind.as_str() == "ready")
    }

    fn begin(&mut self, state: &Session, manual: bool, due: bool) -> Option<Arc<Request>> {
        let input = Input {
            manual: manual.into(),
            due: due.into(),
            ..self.input()
        };
        if policy::plan(state, Event::Check, input, "").accepted == 0 {
            return None;
        }
        let request = Arc::new(Request {
            launcher: self.launcher.clone()?,
            github: self.github,
            manual,
        });
        self.next = None;
        self.busy = true;
        self.confirm = false;
        self.prepared = None;
        self.request = Some(request.clone());
        Some(request)
    }

    pub fn check(&mut self, state: &Session, proxy: &EventLoopProxy<Wake>, manual: bool) {
        let due = self.next.is_some_and(|at| at <= Instant::now());
        let Some(request) = self.begin(state, manual, due) else {
            return;
        };
        let sender = proxy.clone();
        std::thread::spawn(move || {
            let path = &request.launcher;
            let res = Command::new(path)
                .current_dir(path.parent().unwrap())
                .arg("--walden-update")
                .creation_flags(0x08000000)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::piped())
                .spawn();
            let mut report = res
                .ok()
                .and_then(|mut worker| {
                    let mut bytes = Vec::new();
                    let result = worker.stdout.take()?.take(4097).read_to_end(&mut bytes);
                    if result.is_err() || bytes.len() > 4096 {
                        let _ = worker.kill();
                        let _ = worker.wait();
                        return None;
                    }
                    if !worker.wait().ok()?.success() {
                        return None;
                    }
                    Report::decode(&bytes)
                })
                .unwrap_or_else(Report::error);
            report.receipt = Some(request);
            let _ = sender.send_event(Wake::Updated(report, manual));
        });
    }

    fn owns(&self, report: &Report) -> bool {
        self.request
            .as_ref()
            .zip(report.receipt.as_ref())
            .is_some_and(|(current, reply)| {
                Arc::ptr_eq(current, reply)
                    && self.launcher.as_ref() == Some(&current.launcher)
                    && self.github == current.github
            })
    }

    pub(crate) fn finish(
        &mut self,
        state: &Session,
        mut report: Report,
        manual: bool,
        time: u64,
    ) -> Option<Completion> {
        let current =
            self.owns(&report) && self.request.as_ref().is_some_and(|r| r.manual == manual);
        let version = compare(report.version.as_deref());
        let status = report.status(self.github);
        let input = Input {
            manual: manual.into(),
            current: current.into(),
            version: version as u32,
            ..self.input()
        };
        let plan = policy::plan(state, Event::Finish, input, status);
        if plan.accepted == 0 {
            return None;
        }
        // Keep the native receipt only for this exact, newer release.
        if plan.prepared == 1 && current && version == Version::Newer && status == "ready" {
            self.prepared = report.version.clone();
        } else {
            self.request = None;
            self.prepared = None;
            report.receipt = None;
            if plan.invalid != 0 {
                report = Report::error();
            }
        }
        self.busy = false;
        self.confirm = false;
        self.last_attempt = time;
        self.arm(plan.delay_seconds);
        let completion = Completion {
            checked: (plan.record_check != 0).then_some(time),
            notice: (plan.notify != 0).then(|| report.detail.clone()),
        };
        self.report = Some(report);
        Some(completion)
    }

    fn restart_path(&self, state: &Session) -> Option<&Path> {
        if policy::plan(state, Event::Restart, self.input(), "").accepted == 0 {
            return None;
        }
        let report = self.report.as_ref()?;
        let prepared = self.prepared.as_deref()?;
        // The native side independently requires explicit confirmation and
        // the original receipt before handing a path to the restart code.
        if !self.confirm
            || self.busy
            || !self.owns(report)
            || report.status(self.github) != "ready"
            || report.version.as_deref() != Some(prepared)
            || compare(Some(prepared)) != Version::Newer
        {
            return None;
        }
        self.launcher.as_deref()
    }

    pub fn restart(&mut self, state: &Session) -> Option<PathBuf> {
        let expected = self.restart_path(state)?;
        let exe = launcher_for(&std::env::current_exe().ok()?)?;
        if exe != expected || !exe.is_file() {
            return None;
        }
        self.confirm = false;
        Some(exe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updater_is_only_a_sibling_of_an_installed_runtime() {
        let root = Path::new("C:/Apps/Walden");
        assert_eq!(
            launcher_for(&root.join("versoes").join(VERSION).join("WaldenApp.exe")),
            Some(root.join("Walden.exe"))
        );
        for name in [
            "target/release/walden.exe",
            "versoes/0.0.0/WaldenApp.exe",
            "Downloads/WaldenApp.exe",
        ] {
            assert_eq!(launcher_for(&root.join(name)), None)
        }
    }
    #[test]
    fn no_automatic_requests_when_disabled_checking_or_prepared() {
        let mut u = Updates {
            launcher: Some(PathBuf::from("Walden.exe")),
            ..Default::default()
        };
        u.open(false, 0, None, 50_000);
        assert!(u.next.is_none());
        u.open(true, 50_000, None, 50_000);
        assert!(u.next.unwrap() > Instant::now() + Duration::from_secs(43000));
        u.busy = true;
        u.open(true, 0, None, 50_000);
        assert!(u.next.is_none());
        u.busy = false;
        u.report = Some(Report {
            kind: "ready".into(),
            ..Report::error()
        });
        u.open(true, 0, None, 50_000);
        assert!(u.next.is_none());
    }

    fn panel() -> Session {
        Session {
            panel: 10,
            ..Default::default()
        }
    }

    fn installed() -> Updates {
        Updates {
            launcher: Some("C:/synthetic/Walden.exe".into()),
            ..Default::default()
        }
    }

    fn ready(request: &Arc<Request>) -> Report {
        let mut report = Report::decode(
            br#"{"kind":"ready","source":"Pasta local","version":"9.10.0","detail":"Pacote preparado."}"#,
        ).unwrap();
        report.receipt = Some(request.clone());
        report
    }

    #[test]
    fn launcher_reports_are_bounded_and_cannot_supply_a_request_identity() {
        let bytes =
            br#"{"kind":"empty","source":"Pasta local","version":null,"detail":"Canal vazio."}"#;
        let empty = Report::decode(bytes).unwrap();
        assert!(empty.receipt.is_none());
        assert_eq!(empty.status(false), "empty");
        assert_eq!(empty.status(true), "");
        let mut padded = bytes.to_vec();
        padded.resize(4096, b' ');
        assert!(Report::decode(&padded).is_some());
        padded.push(b' ');
        assert!(Report::decode(&padded).is_none());
        for bad in [
            r#"{"kind":"ready","source":"Pasta local","detail":"x"}"#,
            r#"{"kind":"empty","source":"Pasta local","version":null,"detail":"x","request":1}"#,
            r#"{"kind":"empty","source":"Pasta local","version":null,"detail":"x","receipt":1}"#,
            r#"{"kind":"ready","kind":"error","source":"","version":null,"detail":"x"}"#,
            r#"{"kind":{"name":"ready"},"source":"","version":"9.0.0","detail":"x"}"#,
        ] {
            assert!(Report::decode(bad.as_bytes()).is_none());
        }
        assert!(github_source("GitHub · equipe-1/projeto_2.x"));
        assert!(!github_source("GitHub · ../nome"));
        assert!(!github_source("GitHub · dono/nome/extra"));
    }

    #[test]
    fn only_a_newer_stable_version_can_be_recovered_at_login() {
        assert_eq!(release("1.10.0"), Some([1, 10, 0]));
        assert_eq!(compare(Some(VERSION)), Version::Running);
        for bad in [
            "",
            ".",
            "01.2.3",
            "1.2",
            "0.0.0",
            "2.3.4.5",
            "3.2.1-rc.1",
            "2.1.0+1",
            "1.+2.0",
            "18446744073709551616.1.0",
            "1.2.3\n",
        ] {
            assert_eq!(compare(Some(bad)), Version::Invalid);
        }
        let mut u = installed();
        u.open(true, 20, Some(VERSION.into()), 50_000);
        assert!(u.report.is_none());
        u.open(false, 20, Some("9.10.0".into()), 50_000);
        assert_eq!(u.report.as_ref().unwrap().kind.as_str(), "recovered");
        assert!(!u.ready() && u.next.is_none() && u.prepared.is_none());
    }

    #[test]
    fn a_late_event_cannot_finish_a_new_check_or_replace_the_prepared_release() {
        let mut u = installed();
        let first = u.begin(&panel(), true, false).unwrap();
        let old = ready(&first);
        let mut failure = Report::error();
        failure.receipt = Some(first);
        assert!(
            u.finish(&panel(), failure, true, 50_000)
                .unwrap()
                .checked
                .is_none()
        );
        let second = u.begin(&panel(), true, false).unwrap();
        let reply = ready(&second);
        assert!(u.finish(&panel(), old, true, 50_001).is_none());
        assert!(u.finish(&panel(), reply.clone(), false, 50_002).is_none());
        assert!(u.busy && !u.ready());
        let done = u.finish(&panel(), reply.clone(), true, 50_003).unwrap();
        assert_eq!(done.checked, Some(50_003));
        assert_eq!(done.notice.as_deref(), Some("Pacote preparado."));
        assert!(!u.busy && !u.confirm && u.next.is_none());
        assert!(u.finish(&panel(), reply, true, 50_004).is_none());
        assert!(u.restart_path(&panel()).is_none());
        u.confirm = true;
        assert_eq!(u.restart_path(&panel()), u.launcher.as_deref());
        u.report.as_mut().unwrap().version = Some("9.11.0".into());
        assert!(u.restart_path(&panel()).is_none());
        u.report.as_mut().unwrap().version = Some("9.10.0".into());
        u.launcher = Some("C:/other/Walden.exe".into());
        assert!(u.restart_path(&panel()).is_none());
    }

    #[test]
    fn rejected_reports_are_local_errors_and_do_not_poison_the_next_login() {
        for (kind, version, source) in [
            ("ready", None, "Pasta local"),
            ("ready", Some(VERSION), "Pasta local"),
            ("ready", Some("0.0.1"), "Pasta local"),
            ("ready", Some("9.10.0"), "GitHub · outra/origem"),
            ("current", Some("9.10.0"), "Pasta local"),
            ("unknown", None, "Pasta local"),
        ] {
            let mut u = installed();
            u.open(true, 10, None, 50_000);
            let request = u.begin(&panel(), true, false).unwrap();
            let mut reply = ready(&request);
            reply.kind = kind.into();
            reply.version = version.map(String::from);
            reply.source = source.into();
            let done = u.finish(&Session::default(), reply, true, 50_001).unwrap();
            assert!(done.checked.is_none() && !u.ready() && !u.busy);
            assert_eq!(done.notice, Some(Report::error().detail));
            assert!(u.next.unwrap() > Instant::now() + Duration::from_secs(43000));
            u.confirm = true;
            assert!(u.restart_path(&panel()).is_none());
        }
    }

    #[test]
    fn preference_changes_during_a_check_apply_to_the_result_and_keep_real_errors() {
        let mut u = installed();
        u.open(true, 0, None, 50_000);
        let request = u.begin(&Session::default(), false, true).unwrap();
        assert!(u.set_automatic(&panel(), false));
        let mut failure = Report::error();
        failure.receipt = Some(request);
        failure.detail = "Sem permissão para atualizar esta pasta.".into();
        let done = u.finish(&panel(), failure, false, 50_010).unwrap();
        assert!(done.notice.is_none() && done.checked.is_none() && u.next.is_none());
        assert_eq!(
            u.report.as_ref().unwrap().detail,
            "Sem permissão para atualizar esta pasta."
        );
        assert!(u.begin(&Session::default(), false, true).is_none());
        assert!(u.begin(&panel(), true, false).is_some());
    }
}
