//! Offline only. This program is never shipped in the runtime archive.
#[path = "../../src/dpapi.rs"]
mod dpapi;

use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use walden_update::*;
use zeroize::Zeroizing;

fn public(key: &Ed25519KeyPair) -> String {
    hex::encode(key.public_key().as_ref())
}

fn init(secret: &Path, root: &Path) -> Result<()> {
    ensure(
        !root.try_exists()? && !secret.try_exists()?,
        "A chave já existe. Nenhuma alteração foi feita.",
    )?;
    let pk = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| invalid("Falha ao criar chave."))?;
    let key =
        Ed25519KeyPair::from_pkcs8(pk.as_ref()).map_err(|_| invalid("Falha ao validar chave."))?;
    let sealed = dpapi::protect(pk.as_ref(), true)?;
    let mut sk = File::create_new(secret)?;
    sk.write_all(&sealed)?;
    sk.sync_all()?;
    let mut out = File::create_new(root)?;
    writeln!(out, "{}", public(&key))?;
    out.sync_all()?;
    println!("Chave pública criada. O arquivo privado é protegido pelo Windows.");
    Ok(())
}

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [task, secret, root, params @ ..] = &args[..] else {
        return Err(invalid(
            "Esperados comando, chave protegida e chave pública.",
        ));
    };
    if task == "init" && params.is_empty() {
        return init(Path::new(secret), Path::new(root));
    }
    let private = Zeroizing::new(dpapi::protect(&read_small(Path::new(secret))?, false)?);
    let key =
        Ed25519KeyPair::from_pkcs8(&private).map_err(|_| invalid("Chave protegida inválida."))?;
    ensure(
        fs::read_to_string(root)?.trim() == public(&key),
        "A chave não corresponde à chave pública desta distribuição.",
    )?;
    match (task.as_str(), params) {
        ("pack", [v, source, output]) => pack(
            Path::new(source),
            Path::new(output),
            version(v)?,
            &key,
            now(),
        ),
        ("github", [repo, file]) => atomic(Path::new(file), &sign(&Repository::new(repo)?, &key)?),
        _ => Err(invalid(
            "Use init, pack ou github. Consulte ATUALIZACOES.md.",
        )),
    }
}
