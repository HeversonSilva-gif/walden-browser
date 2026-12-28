use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../assets/walden.rc");
    println!("cargo:rerun-if-changed=../assets/walden.ico");
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10")
        });
    let rc = fs::read_dir(sdk.join("bin"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("launcher.res");
    let exit = Command::new(rc)
        .current_dir("../assets")
        .args(["/nologo", "/fo"])
        .arg(&dest)
        .arg("walden.rc")
        .status()
        .unwrap();
    assert!(
        exit.success(),
        "Falha ao compilar os recursos do iniciador."
    );
    println!(
        "cargo:rustc-link-arg-bin=walden-launcher={}",
        dest.display()
    );
}
