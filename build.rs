use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let profile = out.ancestors().nth(3).unwrap();
    for item in fs::read_dir(root.join("core")).unwrap() {
        let path = item.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "blood") {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    for asset in ["walden", "icons"] {
        println!("cargo:rerun-if-changed=assets/{asset}.svg");
        rasterize(asset, &out);
    }
    application_icon(&root, &out);
    println!("cargo:rerun-if-env-changed=BLOOD");
    println!("cargo:rerun-if-env-changed=BLOOD_CC");
    let local = root.join(".tools/bin/blood.exe");
    let compiler = env::var_os("BLOOD").map(PathBuf::from).unwrap_or_else(|| {
        if local.is_file() {
            local
        } else {
            "blood".into()
        }
    });
    let header = out.join("walden.h");
    let dll = out.join("walden_core.dll");
    let result = Command::new(compiler)
        .current_dir(root.join("core"))
        .args(["build", "walden", "--emit", "cdylib", "--emit-header"])
        .arg(&header)
        .arg("-o")
        .arg(&dll)
        .output()
        .expect("Instale o Blood ou execute scripts/preparar.ps1");
    assert!(
        result.status.success(),
        "Blood falhou.\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    bindgen::Builder::default()
        .header(header.to_string_lossy())
        .allowlist_function("walden_.*|blood_last_trap_code")
        .allowlist_type("walden_.*")
        .derive_default(true)
        .generate()
        .expect("libclang necessário para a ABI do Blood")
        .write_to_file(out.join("blood.rs"))
        .unwrap();

    // Windows resolves imports relative to each executable, including test binaries.
    for dir in [profile.to_path_buf(), profile.join("deps")] {
        fs::create_dir_all(&dir).unwrap();
        fs::copy(&dll, dir.join("walden_core.dll")).expect("Feche o Walden para atualizar a DLL");
    }
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=dylib=walden_core");
}

fn rasterize(asset: &str, out: &Path) {
    let svg = fs::read_to_string(format!("assets/{asset}.svg")).unwrap();
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
    let size = tree.size().to_int_size();
    let mut pixels = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
    resvg::render(&tree, Default::default(), &mut pixels.as_mut());
    fs::write(out.join(format!("{asset}.rgba")), pixels.data()).unwrap();
    if asset == "icons" {
        let ids = svg
            .lines()
            .filter_map(|l| l.split_once(" id=\""))
            .map(|(_, rest)| rest.split('"').next().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids.len() as u32 * size.height(), size.width());
        fs::write(
            out.join("icons.rs"),
            format!("const GLYPHS: &[&str] = &{ids:?};"),
        )
        .unwrap();
    }
}

fn application_icon(root: &Path, out: &Path) {
    println!("cargo:rerun-if-changed=assets/walden.rc");
    let logo = fs::read_to_string(root.join("assets/walden.svg")).unwrap();
    let paths = logo
        .split_once('>')
        .unwrap()
        .1
        .trim_end()
        .strip_suffix("</svg>")
        .unwrap();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">
      <rect width="48" height="48" rx="11" fill="#1d3849"/>
      <g transform="translate(4.32 5.14) scale(.82)">{paths}</g></svg>"##
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = Vec::new();
    for side in sizes {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side).unwrap();
        let scale = side as f32 / 48.;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        if side == 64 {
            let rgba = pixmap
                .pixels()
                .iter()
                .flat_map(|p| {
                    let c = p.demultiply();
                    [c.red(), c.green(), c.blue(), c.alpha()]
                })
                .collect::<Vec<_>>();
            fs::write(out.join("icon.rgba"), rgba).unwrap();
        }
        let png = pixmap.encode_png().unwrap();
        let offset = 6 + sizes.len() * 16 + data.len();
        ico.extend_from_slice(&[side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        data.extend_from_slice(&png);
    }
    ico.extend_from_slice(&data);
    fs::write(out.join("walden.ico"), ico).unwrap();
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10")
        });
    let rc = fs::read_dir(sdk.join("bin"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let status = Command::new(rc)
        .current_dir(out)
        .args(["/nologo", "/fo", "walden.res"])
        .arg(root.join("assets/walden.rc"))
        .status()
        .expect("Instale o Windows SDK x64");
    assert!(status.success(), "Falha ao gerar o ícone do Walden");
    println!(
        "cargo:rustc-link-arg-bin=walden={}",
        out.join("walden.res").display()
    );
}
