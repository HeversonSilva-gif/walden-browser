#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::{
    ffi::OsStr,
    io::{Read, Seek},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use walden_update::*;
use windows_sys::Win32::{
    System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories},
    UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
};

fn install() -> Result<Install> {
    // SAFETY: this small launcher has no dynamically loaded third-party dependencies.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
    let root = std::env::current_exe()?.parent().unwrap().to_path_buf();
    let key = hex::decode(include_str!("../chave-publica.hex").trim())
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| invalid("Chave pública inválida."))?;
    Install::open(root, key)
}

fn probe(path: &Path, v: &semver::Version) -> bool {
    // A pipe could stay open in a renderer after the candidate exits. Read
    // the bounded marker from an anonymous file instead of waiting for EOF.
    let Ok(mut marker) = tempfile::tempfile() else {
        return false;
    };
    let Ok(output) = marker.try_clone() else {
        return false;
    };
    let Ok(mut child) = Command::new(path)
        .current_dir(path.parent().unwrap())
        .arg("--check-install")
        .stdout(output)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let end = Instant::now() + Duration::from_secs(50);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return false;
                }
                let mut out = String::new();
                if marker.rewind().is_err() || marker.take(16384).read_to_string(&mut out).is_err()
                {
                    return false;
                }
                return out
                    .lines()
                    .any(|line| line == format!("WALDEN_READY/1 {v}"));
            }
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(60)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn launch() -> Result<i32> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--walden-update" {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let status = install()
            .and_then(|i| i.check())
            .unwrap_or_else(|e| Status::failure(&e));
        println!("{}", serde_json::to_string(&status)?);
        return Ok(0);
    }
    ensure(
        !args.iter().any(|a| a == "--content-process"),
        "Processo de conteúdo inválido.",
    )?;
    let (exe, recovered) = install()?.start(probe)?;
    let mut cmd = Command::new(&exe);
    cmd.current_dir(exe.parent().unwrap())
        .args(&args)
        .env_remove("WALDEN_RECOVERED_VERSION");
    if let Some(v) = recovered {
        cmd.env("WALDEN_RECOVERED_VERSION", v.to_string());
    }
    let mut child = cmd.spawn()?;
    if args
        .first()
        .is_some_and(|a| a == OsStr::new("--check") || a == OsStr::new("--check-install"))
    {
        return Ok(child.wait()?.code().unwrap_or(1));
    }
    Ok(0)
}

fn main() {
    let code=launch().unwrap_or_else(|error|{
        eprintln!("{error}");
        if std::env::args_os().nth(1).is_none(){
            let msg="Não foi possível abrir uma versão válida do Walden. Extraia o pacote completo em uma nova pasta. Seu perfil foi preservado.\0".encode_utf16().collect::<Vec<_>>();
            let title="Walden · Névoa\0".encode_utf16().collect::<Vec<_>>();
            // SAFETY: both strings are NUL-terminated and live until the dialog returns.
            unsafe {MessageBoxW(std::ptr::null_mut(),msg.as_ptr(),title.as_ptr(),MB_ICONERROR|MB_OK);}
        }
        1
    });
    std::process::exit(code)
}

#[cfg(test)]
#[test]
#[ignore = "requires a signed native Walden build in WALDEN_RELEASE_DIR"]
fn native_upgrade_and_real_rollback() {
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use std::{fs, path::PathBuf};
    let release = PathBuf::from(std::env::var_os("WALDEN_RELEASE_DIR").unwrap());
    let public = hex::decode(include_str!("../chave-publica.hex").trim()).unwrap();
    let mut candidate: Manifest = verify(
        &read_small(&release.join(INDEX)).unwrap(),
        &public.try_into().unwrap(),
    )
    .unwrap();
    candidate.check().unwrap();
    let version = candidate.version.clone();
    let artifact = release.join(bundle(&version));
    // Sign the test states with a disposable key, never the distribution key.
    let pk = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(pk.as_ref()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let feed = root.join("atualizacoes");
    fs::create_dir(&feed).unwrap();
    let base = root.join("versoes/0.0.0");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join(MAIN), b"old").unwrap();
    fs::write(base.join(LIB), b"core").unwrap();
    pack(&base, &feed, semver::Version::new(0, 0, 0), &key, now()).unwrap();
    fs::copy(feed.join(INDEX), base.join(INDEX)).unwrap();
    fs::copy(feed.join(INDEX), root.join("base.json")).unwrap();
    let instance =
        Install::open(root.into(), key.public_key().as_ref().try_into().unwrap()).unwrap();
    let stage = |m: &Manifest| {
        fs::copy(&artifact, feed.join(bundle(&m.version))).unwrap();
        fs::write(feed.join(INDEX), sign(m, &key).unwrap()).unwrap();
        assert_eq!(instance.check().unwrap().kind, "ready");
    };
    stage(&candidate);
    let (working, failed) = instance.start(probe).unwrap();
    assert!(failed.is_none(), "Falha ao testar o motor da nova versão");
    assert_eq!(
        working,
        root.join("versoes").join(version.to_string()).join(MAIN)
    );
    assert_eq!(instance.check().unwrap().kind, "current");
    // A valid archive with a newer signed version but an older binary
    // must fail the real health marker and retain the working version.
    candidate.version.patch += 1;
    stage(&candidate);
    let (kept, failed) = instance.start(probe).unwrap();
    assert_eq!(kept, working);
    assert_eq!(failed, Some(candidate.version));
    assert_eq!(instance.check().unwrap().kind, "recovered");
    assert_eq!(instance.start(probe).unwrap().0, working);
}
