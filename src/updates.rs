//! The desktop never receives signing material. Its only updater IPC is one
//! fixed command to the portable launcher, with a bounded JSON status reply.
use crate::{Wake, model};
use serde::Deserialize;
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use winit::event_loop::EventLoopProxy;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Deserialize)]
pub struct Report {
    pub kind: String,
    pub source: String,
    pub version: Option<String>,
    pub detail: String,
}
impl Report {
    fn error() -> Self {
        Self {
            kind: "error".into(),
            source: String::new(),
            version: None,
            detail: "O atualizador não respondeu. A versão atual foi mantida.".into(),
        }
    }
}

#[derive(Default)]
pub struct Updates {
    pub launcher: Option<PathBuf>,
    pub report: Option<Report>,
    pub github: bool,
    pub busy: bool,
    pub confirm: bool,
    pub next: Option<Instant>,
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
        if let Ok(v) = std::env::var("WALDEN_RECOVERED_VERSION")
            && v.len() <= 48
            && v.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        {
            updates.report = Some(Report {
                kind: "recovered".into(),
                source: String::new(),
                version: Some(v),
                detail: "A atualização não iniciou. Sua versão anterior foi mantida.".into(),
            });
        }
        updates.schedule(automatic, last);
        updates
    }
    pub fn schedule(&mut self, automatic: bool, last: u64) {
        self.next = if automatic && self.launcher.is_some() && !self.busy && !self.ready() {
            Some(Instant::now() + Duration::from_secs(model::update_delay(now(), last)))
        } else {
            None
        };
    }
    pub fn ready(&self) -> bool {
        self.report.as_ref().is_some_and(|s| s.kind == "ready")
    }
    pub fn check(&mut self, proxy: &EventLoopProxy<Wake>, manual: bool) {
        self.next = None;
        if self.busy || self.ready() {
            return;
        }
        let Some(path) = self.launcher.clone() else {
            return;
        };
        self.busy = true;
        self.confirm = false;
        let sender = proxy.clone();
        std::thread::spawn(move || {
            let res = Command::new(&path)
                .current_dir(path.parent().unwrap())
                .arg("--walden-update")
                .creation_flags(0x08000000)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::piped())
                .spawn();
            let report = res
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
                    serde_json::from_slice::<Report>(&bytes).ok()
                })
                .unwrap_or_else(Report::error);
            let _ = sender.send_event(Wake::Updated(report, manual));
        });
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
        u.schedule(false, 0);
        assert!(u.next.is_none());
        u.schedule(true, now());
        assert!(u.next.unwrap() > Instant::now() + Duration::from_secs(43000));
        u.busy = true;
        u.schedule(true, 0);
        assert!(u.next.is_none());
        u.busy = false;
        u.report = Some(Report {
            kind: "ready".into(),
            ..Report::error()
        });
        u.schedule(true, 0);
        assert!(u.next.is_none());
    }
}
