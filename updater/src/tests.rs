use super::*;
use crate::source::Http;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{cell::RefCell, io::Cursor, path::PathBuf};

fn secret() -> Ed25519KeyPair {
    let pk = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(pk.as_ref()).unwrap()
}

struct TestInstall {
    tmp: tempfile::TempDir,
    root: PathBuf,
    secret: Ed25519KeyPair,
    key: [u8; 32],
    instance: Install,
}

impl TestInstall {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Walden");
        let base = root.join("versoes/0.2.0");
        let source = root.join("atualizacoes");
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join(MAIN), b"v2").unwrap();
        fs::write(base.join(LIB), b"blood").unwrap();
        let secret = secret();
        let key = secret.public_key().as_ref().try_into().unwrap();
        pack(&base, &source, version("0.2.0").unwrap(), &secret, now()).unwrap();
        fs::copy(source.join(INDEX), root.join("base.json")).unwrap();
        fs::copy(source.join(INDEX), base.join(INDEX)).unwrap();
        let instance = Install::open(root.clone(), key).unwrap();
        Self {
            tmp,
            root,
            secret,
            key,
            instance,
        }
    }
    fn publish(&self, v: &str) {
        let dir = self.tmp.path().join("build");
        fs::create_dir_all(dir.join("licencas/prova")).unwrap();
        fs::write(dir.join(MAIN), v).unwrap();
        fs::write(dir.join(LIB), b"shared").unwrap();
        fs::write(dir.join("media.dll"), b"media").unwrap();
        fs::write(dir.join("licencas/prova/teste.txt"), "aviso").unwrap();
        pack(&dir, &self.feed(), version(v).unwrap(), &self.secret, now()).unwrap();
    }
    fn feed(&self) -> PathBuf {
        self.root.join("atualizacoes")
    }
    fn index(&self) -> PathBuf {
        self.feed().join(INDEX)
    }
    fn update_manifest(&self, alter: impl FnOnce(&mut Manifest)) {
        let mut m = verify(&fs::read(self.index()).unwrap(), &self.key).unwrap();
        alter(&mut m);
        fs::write(self.index(), sign(&m, &self.secret).unwrap()).unwrap();
    }
    fn current(&self) -> PathBuf {
        self.root.join("versoes/0.2.0").join(MAIN)
    }
}

#[test]
fn normal_launch_rechecks_the_base_even_when_file_sizes_match() {
    for (name, bytes) in [(MAIN, "v3"), (LIB, "other"), ("extra.dll", "unknown")] {
        let t = TestInstall::new();
        assert!(t.instance.start(|_, _| panic!()).is_ok());
        fs::write(t.current().with_file_name(name), bytes).unwrap();
        assert!(t.instance.start(|_, _| panic!()).is_err());
        assert!(!t.root.join("instalacao.json").exists());
    }
}

#[test]
fn a_changed_dependency_after_activation_restores_only_an_intact_base() {
    for intact in [true, false] {
        let t = TestInstall::new();
        t.publish("0.3.0");
        t.instance.check().unwrap();
        let (exe, _) = t.instance.start(|_, _| true).unwrap();
        fs::write(exe.with_file_name("media.dll"), b"audio").unwrap();
        if !intact {
            fs::write(t.current(), b"v9").unwrap();
        }
        let result = t.instance.start(|_, _| panic!());
        if intact {
            assert_eq!(
                result.unwrap(),
                (t.current(), Some(version("0.3.0").unwrap()))
            );
            assert_eq!(t.instance.check().unwrap().kind, "recovered");
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn prepare_check_activate_and_restore_if_current_is_missing() {
    let t = TestInstall::new();
    assert_eq!(t.instance.check().unwrap().kind, "current");
    t.publish("0.3.0");
    assert_eq!(t.instance.check().unwrap().kind, "ready");
    assert_eq!(fs::read(t.current()).unwrap(), b"v2");
    assert_eq!(t.instance.check().unwrap().kind, "ready");
    let (exe, bad) = t
        .instance
        .start(|path, v| {
            assert_eq!(v.to_string(), "0.3.0");
            assert_eq!(fs::read(path).unwrap(), b"0.3.0");
            true
        })
        .unwrap();
    assert_eq!(bad, None);
    assert_eq!(t.instance.start(|_, _| panic!()).unwrap().0, exe);
    fs::remove_file(&exe).unwrap();
    let (fallback, bad) = t.instance.start(|_, _| panic!()).unwrap();
    assert_eq!(fallback, t.current());
    assert_eq!(bad.unwrap().to_string(), "0.3.0");
    assert_eq!(t.instance.check().unwrap().kind, "recovered");
    t.publish("0.3.1");
    assert_eq!(t.instance.check().unwrap().kind, "ready");
}

#[test]
fn failed_health_check_and_staged_tampering_never_replace_the_old_version() {
    for tamper in 0..4 {
        let t = TestInstall::new();
        t.publish("0.3.0");
        t.instance.check().unwrap();
        match tamper {
            1 => fs::write(t.root.join("versoes/0.3.0").join(MAIN), b"0.9.9").unwrap(),
            2 => fs::write(t.root.join("versoes/0.3.0/extra.dll"), b"extra").unwrap(),
            3 => fs::write(
                t.root.join("versoes/0.3.0/licencas/prova/extra.txt"),
                b"extra",
            )
            .unwrap(),
            _ => (),
        }
        let (path, failed) = t
            .instance
            .start(|_, _| {
                assert_eq!(tamper, 0);
                false
            })
            .unwrap();
        assert_eq!(path, t.current());
        assert!(failed.is_some());
        assert_eq!(t.instance.check().unwrap().kind, "recovered");
    }
}

#[test]
fn reject_expired_future_downgraded_and_wrong_platform() {
    let t = TestInstall::new();
    t.publish("0.1.9");
    assert!(t.instance.check().is_err());
    t.publish("0.2.1");
    assert!(
        t.instance
            .check_with(&source::Tls, now() + LIFETIME)
            .is_err()
    );
    assert!(t.instance.check_with(&source::Tls, now() - 7200).is_err());
    t.update_manifest(|m| m.target = "wrong".into());
    assert!(t.instance.check().is_err());
    assert!(!t.root.join("instalacao.json").exists());
}

#[test]
fn wrong_key_invalid_signature_short_download_and_wrong_digest_fail_closed() {
    let t = TestInstall::new();
    t.publish("0.3.0");
    let original = fs::read(t.index()).unwrap();
    let m: Manifest = verify(&original, &t.key).unwrap();
    fs::write(t.index(), sign(&m, &secret()).unwrap()).unwrap();
    assert!(t.instance.check().is_err());
    let mut signed: Signed = serde_json::from_slice(&original).unwrap();
    signed.payload = signed.payload.replace("0.3.0", "0.4.0");
    fs::write(t.index(), serde_json::to_vec(&signed).unwrap()).unwrap();
    assert!(t.instance.check().is_err());
    fs::write(t.index(), original).unwrap();
    let bundle = t.feed().join(bundle(&m.version));
    for size in [3, m.size, m.size + 1] {
        fs::write(&bundle, vec![17; size as usize]).unwrap();
        assert!(t.instance.check().is_err());
        assert!(!t.root.join("versoes/0.3.0").exists());
    }
    assert_eq!(t.instance.start(|_, _| panic!()).unwrap().0, t.current());
}

#[test]
fn signed_inventory_disallows_ambiguous_windows_paths_and_resource_exhaustion() {
    let t = TestInstall::new();
    let original: Manifest = verify(&fs::read(t.index()).unwrap(), &t.key).unwrap();
    for invalid in [
        "../fora.dll",
        "C:/fora.dll",
        "a\\b.dll",
        "x.dll:metadata",
        "NUL.dll",
        "duplicado.dll.",
        "WALDEN_CORE.dll",
        "licencas/COM1.txt",
        "licencas/teste/../c",
        "licencas/mal.exe",
        "licencas/editor/assinatura.dpapi",
        "licencas/chave.PEM",
        "licencas/teste/arquivo.LnK",
        "arquivo.exe",
        "licencas//arquivo",
    ] {
        let mut m = original.clone();
        let mut entry = m.files[0].clone();
        entry.name = invalid.into();
        m.files.push(entry);
        assert!(m.check().is_err(), "{invalid}");
    }
    let mut oversized = original.clone();
    oversized.files[0].size = MAX_EXPANDED;
    assert!(oversized.check().is_err());
    let mut huge = original;
    huge.size = MAX_PACKAGE + 1;
    assert!(huge.check().is_err());
}

struct GithubFixture {
    requests: RefCell<Vec<String>>,
    files: std::collections::HashMap<String, Vec<u8>>,
}

#[test]
fn an_untrusted_binding_cannot_request_even_the_release_list() {
    let t = TestInstall::new();
    let repo = Repository::new("outro/canal").unwrap();
    fs::write(t.root.join("canal.json"), sign(&repo, &secret()).unwrap()).unwrap();
    let fixture = GithubFixture {
        requests: Default::default(),
        files: Default::default(),
    };
    assert!(t.instance.check_with(&fixture, now()).is_err());
    assert!(fixture.requests.borrow().is_empty());
}

#[test]
fn interrupted_commit_reuses_only_an_intact_prepared_tree() {
    let t = TestInstall::new();
    t.publish("0.4.0");
    assert_eq!(t.instance.check().unwrap().kind, "ready");
    fs::remove_file(t.root.join("instalacao.json")).unwrap();
    assert_eq!(t.instance.check().unwrap().kind, "ready");
    fs::remove_file(t.root.join("instalacao.json")).unwrap();
    fs::write(t.root.join("versoes/0.4.0").join(LIB), b"broken").unwrap();
    assert!(t.instance.check().is_err());
    assert_eq!(t.instance.start(|_, _| panic!()).unwrap().0, t.current());
}
impl Http for GithubFixture {
    fn get(&self, url: &str) -> Result<Box<dyn Read>> {
        self.requests.borrow_mut().push(url.to_string());
        Ok(Box::new(Cursor::new(
            self.files.get(url).expect("URL não prevista").clone(),
        )))
    }
}

#[test]
fn github_ignores_drafts_missing_assets_and_untrusted_download_links() {
    let t = TestInstall::new();
    t.publish("0.3.0");
    let repo = Repository::new("example/walden").unwrap();
    fs::write(t.root.join("canal.json"), sign(&repo, &t.secret).unwrap()).unwrap();
    let item = |v: &str, draft: bool| {
        serde_json::json!({"tag_name":format!("v{v}-alpha"),"draft":draft,"prerelease":true,
            "assets":[{"name":INDEX,"state":"uploaded","browser_download_url":"https://untrusted.invalid/"},
                      {"name":format!("Walden-{v}-windows-x64.tar.gz"),"state":"uploaded"}]})
    };
    let list = serde_json::json!([item("0.4.0",true), {"tag_name":"v0.5.0-alpha","assets":[],"draft":false},
                                item("0.2.5",false),item("0.3.0",false)]);
    let tar = bundle(&version("0.3.0").unwrap());
    let fixture = GithubFixture {
        requests: RefCell::new(Vec::new()),
        files: [
            (
                "https://api.github.com/repos/example/walden/releases?per_page=30".into(),
                serde_json::to_vec(&list).unwrap(),
            ),
            (
                format!("https://github.com/example/walden/releases/download/v0.3.0-alpha/{INDEX}"),
                fs::read(t.index()).unwrap(),
            ),
            (
                format!("https://github.com/example/walden/releases/download/v0.3.0-alpha/{tar}"),
                fs::read(t.feed().join(&tar)).unwrap(),
            ),
        ]
        .into(),
    };
    assert_eq!(
        t.instance.check_with(&fixture, now()).unwrap().kind,
        "ready"
    );
    assert_eq!(fixture.requests.borrow().len(), 3);
    assert!(
        t.instance
            .start(|_, _| true)
            .unwrap()
            .0
            .ends_with("0.3.0/WaldenApp.exe")
    );
}

#[test]
fn lock_prevents_two_writers_without_stopping_a_normal_launch() {
    let t = TestInstall::new();
    t.publish("0.3.0");
    let lock = File::create(t.root.join("instalacao.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(t.instance.check().is_err());
    assert_eq!(t.instance.start(|_, _| panic!()).unwrap().0, t.current());
    drop(lock);
    assert_eq!(t.instance.check().unwrap().kind, "ready");
}
