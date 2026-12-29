use super::*;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    collections::HashSet,
    io::{Seek, SeekFrom},
    path::PathBuf,
};
use tar::{Archive, Builder, Header};

fn safe_name(name: &str) -> bool {
    let mut parts = name.split('/');
    let root = parts.next().unwrap_or_default();
    if name.len() > 175
        || name.split('/').count() > 6
        || name.split('/').any(|part| {
            let basename = part
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            part.is_empty()
                || part.starts_with(['.', ' '])
                || part.ends_with(['.', ' '])
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@._-+() ".contains(&b))
                || matches!(basename.as_str(), "CON" | "AUX" | "NUL" | "PRN")
                || (basename.len() == 4
                    && (basename.starts_with("COM") || basename.starts_with("LPT"))
                    && basename.as_bytes()[3].is_ascii_digit())
        })
    {
        return false;
    }
    if parts.next().is_some() {
        let ext = name
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        return root == "licencas"
            && !matches!(
                ext.as_str(),
                "dll"
                    | "exe"
                    | "com"
                    | "scr"
                    | "bat"
                    | "cmd"
                    | "ps1"
                    | "vbs"
                    | "js"
                    | "lnk"
                    | "key"
                    | "pem"
                    | "pfx"
                    | "p12"
                    | "p8"
                    | "dpapi"
                    | "der"
                    | "dat"
                    | "token"
                    | "log"
            );
    }
    matches!(root, MAIN | "LICENSE" | "TERCEIROS.md" | "LEIA-ME.txt")
        || root.to_ascii_lowercase().ends_with(".dll")
}

pub(super) fn inventory(files: &[Entry]) -> Result<()> {
    ensure(
        (2..=MAX_FILES).contains(&files.len()),
        "Quantidade de arquivos inválida.",
    )?;
    let mut names = HashSet::new();
    let mut total = 0u64;
    for entry in files {
        ensure(
            safe_name(&entry.name)
                && names.insert(entry.name.to_ascii_lowercase())
                && valid_hash(&entry.hash),
            "Arquivo não permitido ou repetido no pacote.",
        )?;
        total = total.saturating_add(entry.size);
        ensure(total <= MAX_EXPANDED, "Pacote expandido grande demais.")?;
    }
    for required in [MAIN, LIB] {
        ensure(
            files.iter().any(|f| f.name == required && f.size > 0),
            "Componente obrigatório ausente.",
        )?;
    }
    Ok(())
}

fn collect(
    root: &Path,
    dir: &Path,
    files: &mut Vec<Entry>,
    expected: Option<&[Entry]>,
) -> Result<()> {
    plain(dir, true)?;
    for item in fs::read_dir(dir)? {
        let item = item?;
        if expected.is_some() && root == dir && item.file_name() == INDEX {
            // The installer verified this signed inventory before this pass.
            continue;
        }
        let path = item.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| invalid("Caminho fora do pacote."))?;
        let name = relative
            .to_str()
            .ok_or_else(|| invalid("Nome inválido."))?
            .replace('\\', "/");
        if item.file_type()?.is_dir() {
            ensure(
                (name == "licencas" || name.starts_with("licencas/")) && name.len() < 175,
                "Pasta não permitida no pacote.",
            )?;
            collect(root, &path, files, expected)?;
            continue;
        }
        plain(&path, false)?;
        let size = fs::metadata(&path)?.len();
        ensure(
            files.len() < MAX_FILES && size <= MAX_EXPANDED && safe_name(&name),
            "Arquivo não permitido no pacote.",
        )?;
        if let Some(entries) = expected {
            // Reject unlisted or resized files before reading them. The signed
            // inventory is sorted by path at packaging time.
            ensure(
                entries
                    .binary_search_by(|e| e.name.cmp(&name))
                    .is_ok_and(|i| entries[i].size == size),
                "Arquivo fora do inventário assinado.",
            )?;
        }
        files.push(Entry {
            name,
            size,
            hash: transfer(File::open(&path)?, io::sink(), size)?,
        });
    }
    Ok(())
}

/// Produce a standard tar.gz and an independent signed inventory. Never include
/// the launcher, signing material, a user profile or any developer directory.
pub fn pack(
    source: &Path,
    output: &Path,
    v: Version,
    key: &signature::Ed25519KeyPair,
    at: u64,
) -> Result<()> {
    check_version(&v)?;
    let mut files = Vec::new();
    collect(source, source, &mut files, None)?;
    files.sort_by(|a, b| a.name.cmp(&b.name));
    inventory(&files)?;
    fs::create_dir_all(output)?;
    let mut temp = tempfile::NamedTempFile::new_in(output)?;
    {
        let mut archive = Builder::new(GzEncoder::new(temp.as_file_mut(), Compression::new(5)));
        for entry in &files {
            let mut header = Header::new_gnu();
            header.set_size(entry.size);
            header.set_mode(0o644);
            header.set_mtime(0);
            header.set_cksum();
            archive.append_data(
                &mut header,
                &entry.name,
                File::open(source.join(&entry.name))?,
            )?;
        }
        archive.into_inner()?.finish()?.sync_all()?;
    }
    let size = temp.as_file().metadata()?.len();
    temp.seek(SeekFrom::Start(0))?;
    let hash = transfer(&mut temp, io::sink(), size)?;
    let manifest = Manifest {
        schema: 1,
        app: APP.into(),
        channel: CHANNEL.into(),
        target: TARGET.into(),
        version: v,
        published: at,
        expires: at + LIFETIME,
        size,
        hash,
        files,
    };
    manifest.check()?;
    // Catch a changed build directory before signing the release.
    let proof = tempfile::tempdir_in(output)?;
    unpack(temp.as_file_mut(), proof.path(), &manifest)?;
    let signed = sign(&manifest, key)?;
    temp.persist(output.join(bundle(&manifest.version)))
        .map_err(|e| e.error)?;
    atomic(&output.join(INDEX), &signed)
}

pub(super) fn unpack(input: &mut File, dir: &Path, manifest: &Manifest) -> Result<()> {
    input.rewind()?;
    let gz = GzDecoder::new(input).take(MAX_EXPANDED + 8 * 1024 * 1024);
    let mut archive = Archive::new(gz);
    let mut expected = manifest.files.iter();
    for entry in archive.entries()? {
        let mut item = entry?;
        let signed = expected
            .next()
            .ok_or_else(|| invalid("Arquivo extra no pacote."))?;
        ensure(
            item.header().entry_type().is_file()
                && item.size() == signed.size
                && item.path_bytes().as_ref() == signed.name.as_bytes(),
            "O conteúdo difere do inventário assinado.",
        )?;
        // Use only the signed, validated relative name in a fresh private staging directory.
        let dest = dir.join(&signed.name);
        fs::create_dir_all(dest.parent().unwrap())?;
        let mut file = File::create_new(dest)?;
        ensure(
            transfer(&mut item, &mut file, signed.size)? == signed.hash,
            "Integridade de arquivo inválida.",
        )?;
        file.sync_all()?;
    }
    ensure(
        expected.next().is_none(),
        "Arquivos ausentes na atualização.",
    )
}

pub(super) fn validate_install(dir: &Path, manifest: &Manifest) -> Result<PathBuf> {
    // Normal launches, candidate probes and recovery share one integrity check.
    // Hash in bounded chunks. The entire application never needs to be in RAM.
    let mut actual = Vec::with_capacity(manifest.files.len());
    collect(dir, dir, &mut actual, Some(&manifest.files))?;
    actual.sort_by(|a, b| a.name.cmp(&b.name));
    ensure(
        actual == manifest.files,
        "A pasta difere do inventário assinado.",
    )?;
    Ok(dir.join(MAIN))
}
