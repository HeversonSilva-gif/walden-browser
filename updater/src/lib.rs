//! The portable launcher and the offline publisher share only the package format.
//! Neither links Servo, opens the browser profile or accepts a URL from a page.
mod archive;
mod install;
mod source;
pub use archive::pack;
pub use install::{Install, Status};
pub use source::Repository;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::{digest, signature};
use semver::Version;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::MetadataExt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub type Result<T> = io::Result<T>;
pub const APP: &str = "walden-nevoa";
pub const CHANNEL: &str = "alpha";
pub const TARGET: &str = "windows-x64";
pub const INDEX: &str = "walden-windows-x64.json";
pub const MAIN: &str = "WaldenApp.exe";
pub const LIB: &str = "walden_core.dll";
pub const MAX_METADATA: u64 = 512 * 1024;
const MAX_PACKAGE: u64 = 320 * 1024 * 1024;
const MAX_EXPANDED: u64 = 768 * 1024 * 1024;
const MAX_FILES: usize = 1500;
const CLOCK_SKEW: u64 = 60 * 60;
const LIFETIME: u64 = 90 * 86400;

pub fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

pub fn ensure(ok: bool, msg: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid(msg)) }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn version(value: &str) -> Result<Version> {
    let v = Version::parse(value).map_err(|_| invalid("Versão inválida."))?;
    check_version(&v)?;
    Ok(v)
}

pub fn check_version(v: &Version) -> Result<()> {
    ensure(
        v.pre.is_empty() && v.build.is_empty() && v.to_string().len() <= 48,
        "Versão fora do padrão do canal.",
    )
}

pub fn tag(v: &Version) -> String {
    format!("v{v}-{CHANNEL}")
}

pub fn bundle(v: &Version) -> String {
    format!("Walden-{v}-{TARGET}.tar.gz")
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    payload: String,
    signature: String,
}

pub fn sign<T: Serialize>(value: &T, key: &signature::Ed25519KeyPair) -> Result<Vec<u8>> {
    let data = serde_json::to_string(value)?;
    let signature = STANDARD.encode(key.sign(data.as_bytes()).as_ref());
    let bytes = serde_json::to_vec(&Signed {
        payload: data,
        signature,
    })?;
    ensure(
        bytes.len() as u64 <= MAX_METADATA,
        "Metadados grandes demais.",
    )?;
    Ok(bytes)
}

pub fn verify<T: DeserializeOwned>(data: &[u8], key: &[u8; 32]) -> Result<T> {
    ensure(
        data.len() as u64 <= MAX_METADATA,
        "Metadados grandes demais.",
    )?;
    let signed: Signed =
        serde_json::from_slice(data).map_err(|_| invalid("Documento de atualização inválido."))?;
    let signature = STANDARD
        .decode(signed.signature)
        .map_err(|_| invalid("Assinatura inválida."))?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(signed.payload.as_bytes(), &signature)
        .map_err(|_| invalid("O pacote não foi assinado por este canal."))?;
    serde_json::from_str(&signed.payload)
        .map_err(|_| invalid("Metadados de atualização inválidos."))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    name: String,
    size: u64,
    hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    schema: u32,
    app: String,
    channel: String,
    target: String,
    pub version: Version,
    published: u64,
    expires: u64,
    size: u64,
    hash: String,
    files: Vec<Entry>,
}

fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

impl Manifest {
    pub fn check(&self) -> Result<()> {
        ensure(
            self.schema == 1 && self.app == APP && self.channel == CHANNEL && self.target == TARGET,
            "Pacote incompatível com este Walden.",
        )?;
        check_version(&self.version)?;
        ensure(
            self.expires > self.published && self.expires - self.published <= LIFETIME,
            "Período da versão inválido.",
        )?;
        ensure(
            self.size > 0 && self.size <= MAX_PACKAGE && valid_hash(&self.hash),
            "Identificação do pacote inválida.",
        )?;
        archive::inventory(&self.files)
    }
    pub fn fresh(&self, at: u64) -> Result<()> {
        ensure(
            self.published <= at.saturating_add(CLOCK_SKEW) && at < self.expires,
            "Atualização expirada ou data do computador incorreta.",
        )
    }
}

pub fn plain(path: &Path, dir: bool) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    // Also reject junctions and other reparse points on Windows.
    ensure(
        m.file_attributes() & 0x400 == 0 && if dir { m.is_dir() } else { m.is_file() },
        "Caminho de atualização inválido.",
    )
}

pub fn read_small(path: &Path) -> Result<Vec<u8>> {
    plain(path, false)?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_METADATA + 1)
        .read_to_end(&mut bytes)?;
    ensure(
        bytes.len() as u64 <= MAX_METADATA,
        "Arquivo de controle grande demais.",
    )?;
    Ok(bytes)
}

pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| invalid("Pasta indisponível."))?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// A fixed-size buffer bounds memory regardless of the download size.
fn transfer(mut input: impl Read, mut output: impl Write, expected: u64) -> Result<String> {
    let mut ctx = digest::Context::new(&digest::SHA256);
    let mut buf = [0u8; 65536];
    let mut left = expected;
    while left > 0 {
        let n = buf.len().min(left as usize);
        let n = input.read(&mut buf[..n])?;
        ensure(n != 0, "Download incompleto.")?;
        ctx.update(&buf[..n]);
        output.write_all(&buf[..n])?;
        left -= n as u64;
    }
    ensure(
        input.read(&mut buf[..1])? == 0,
        "Tamanho diferente da versão assinada.",
    )?;
    Ok(hex::encode(ctx.finish().as_ref()))
}

#[cfg(test)]
mod tests;
