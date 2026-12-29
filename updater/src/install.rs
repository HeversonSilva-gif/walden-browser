use super::*;
use crate::source::{Http, Index, Source, Tls};
use std::path::PathBuf;

const STATE: &str = "instalacao.json";

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct State {
    active: Version,
    previous: Option<Version>,
    pending: Option<Version>,
    failed: Option<Version>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Status {
    pub kind: String,
    pub source: String,
    pub version: Option<Version>,
    pub detail: String,
}
impl Status {
    pub fn failure(error: &io::Error) -> Self {
        let detail = match error.kind() {
            io::ErrorKind::InvalidData => error.to_string(),
            io::ErrorKind::PermissionDenied => "Sem permissão para atualizar esta pasta.".into(),
            io::ErrorKind::WouldBlock => "Já existe uma atualização em andamento.".into(),
            io::ErrorKind::StorageFull => "Espaço insuficiente para preparar a atualização.".into(),
            _ => "Não foi possível verificar ou preparar a versão. Tente de novo.".into(),
        };
        Self {
            kind: "error".into(),
            source: String::new(),
            version: None,
            detail,
        }
    }
}

pub struct Install {
    root: PathBuf,
    key: [u8; 32],
    base: Version,
}

impl Install {
    pub fn open(root: PathBuf, key: [u8; 32]) -> Result<Self> {
        plain(&root, true)?;
        plain(&root.join("versoes"), true)?;
        let base: Manifest = verify(&read_small(&root.join("base.json"))?, &key)?;
        base.check()?;
        Ok(Self {
            root,
            key,
            base: base.version,
        })
    }
    fn lock(&self) -> Result<File> {
        let file = File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(self.root.join("instalacao.lock"))?;
        file.try_lock()
            .map_err(|_| io::Error::from(io::ErrorKind::WouldBlock))?;
        Ok(file)
    }
    fn state(&self) -> Result<State> {
        let path = self.root.join(STATE);
        if !path.try_exists()? {
            return Ok(State {
                active: self.base.clone(),
                previous: None,
                pending: None,
                failed: None,
            });
        }
        let state: State = serde_json::from_slice(&read_small(&path)?)?;
        for v in [
            Some(&state.active),
            state.pending.as_ref(),
            state.failed.as_ref(),
            state.previous.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            check_version(v)?;
            ensure(
                v >= &self.base,
                "Versão mais antiga que a instalação de origem.",
            )?;
        }
        ensure(
            state.pending.as_ref().is_none_or(|v| {
                v > &state.active && state.failed.as_ref().is_none_or(|bad| v > bad)
            }),
            "Sequência de atualização incorreta.",
        )?;
        Ok(state)
    }
    fn store(&self, state: &State) -> Result<()> {
        atomic(&self.root.join(STATE), &serde_json::to_vec(state)?)
    }
    fn dir(&self, v: &Version) -> PathBuf {
        self.root.join("versoes").join(v.to_string())
    }
    fn installed(&self, v: &Version, pending: bool) -> Result<PathBuf> {
        let dir = self.dir(v);
        plain(&dir, true)?;
        let manifest: Manifest = verify(&read_small(&dir.join(INDEX))?, &self.key)?;
        manifest.check()?;
        ensure(manifest.version == *v, "O inventário é de outra versão.")?;
        if pending {
            manifest.fresh(now())?;
        }
        archive::validate_install(&dir, &manifest)
    }

    pub fn check(&self) -> Result<Status> {
        self.check_with(&Tls, now())
    }
    pub(crate) fn check_with(&self, http: &impl Http, at: u64) -> Result<Status> {
        let source = Source::open(&self.root, &self.key)?;
        let status = |kind: &str, v: Option<Version>, message: &str| Status {
            kind: kind.into(),
            version: v,
            source: source.label(),
            detail: message.into(),
        };
        let mut state = self.state()?;
        if let Some(v) = state.pending {
            return Ok(status(
                "ready",
                Some(v),
                "A atualização será testada na próxima abertura.",
            ));
        }
        let Index::Published(data, tagged) = source.index(http)? else {
            return Ok(status(
                "empty",
                None,
                "Nenhuma versão disponível neste canal.",
            ));
        };
        let manifest: Manifest = verify(&data, &self.key)?;
        manifest.check()?;
        let candidate = &manifest.version;
        ensure(
            tagged.as_ref().is_none_or(|tag| tag == candidate),
            "A tag do GitHub difere da versão assinada.",
        )?;
        if state.failed.as_ref().is_some_and(|bad| candidate <= bad) {
            return Ok(status(
                "recovered",
                state.failed,
                "A última atualização falhou. A versão anterior está em uso.",
            ));
        }
        if candidate == &state.active {
            return Ok(status(
                "current",
                Some(candidate.clone()),
                "Você já usa a versão deste canal.",
            ));
        }
        ensure(
            candidate > &state.active,
            "Este canal ofereceu uma versão antiga. A instalação foi mantida.",
        )?;
        manifest.fresh(at)?;

        let _guard = self.lock()?;
        state = self.state()?;
        ensure(
            state.pending.is_none()
                && candidate > &state.active
                && state.failed.as_ref().is_none_or(|bad| candidate > bad),
            "A instalação mudou durante a consulta. Verifique novamente.",
        )?;
        let versions = self.root.join("versoes");
        let destination = self.dir(candidate);
        if !destination.try_exists()? {
            // Keep downloads on the installation volume. The program directory
            // is created only once both the archive and every file check out.
            let mut download = tempfile::tempfile_in(&versions)?;
            let input = source.package(http, candidate)?;
            ensure(
                transfer(input, &mut download, manifest.size)? == manifest.hash,
                "O download não corresponde à assinatura.",
            )?;
            let stage = tempfile::Builder::new()
                .prefix(".preparando-")
                .tempdir_in(&versions)?;
            archive::unpack(&mut download, stage.path(), &manifest)?;
            atomic(&stage.path().join(INDEX), &data)?;
            fs::rename(stage.path(), &destination)?;
        } else {
            // A previous shutdown may have interrupted the state commit.
            plain(&destination, true)?;
            ensure(
                read_small(&destination.join(INDEX))? == data,
                "Já existe outra pasta para esta versão.",
            )?;
            archive::validate_install(&destination, &manifest)?;
        }
        state.pending = Some(candidate.clone());
        self.store(&state)?;
        Ok(status(
            "ready",
            Some(candidate.clone()),
            "Atualização assinada pronta. A instalação ocorrerá ao reabrir.",
        ))
    }

    /// A probe runs without the real user profile. The old version remains
    /// active until the candidate passed validation *and* initialization.
    pub fn start(
        &self,
        probe: impl FnOnce(&Path, &Version) -> bool,
    ) -> Result<(PathBuf, Option<Version>)> {
        let mut state = self.state()?;
        let mut problem = None;
        if state.pending.is_some()
            && let Ok(_guard) = self.lock()
        {
            state = self.state()?;
            if let Some(v) = state.pending.take() {
                if self.installed(&v, true).is_ok_and(|exe| probe(&exe, &v)) {
                    state.previous = Some(std::mem::replace(&mut state.active, v));
                    state.failed = None;
                } else {
                    state.failed = Some(v.clone());
                    problem = Some(v);
                }
                self.store(&state)?;
            }
        }
        if let Ok(exe) = self.installed(&state.active, false) {
            return Ok((exe, problem));
        }
        let _guard = self.lock()?;
        let mut fresh = self.state()?;
        if fresh.active != state.active {
            return Ok((self.installed(&fresh.active, false)?, None));
        }
        let fallback = fresh.previous.take().unwrap_or_else(|| self.base.clone());
        ensure(
            fallback != fresh.active,
            "Instalação inválida e sem versão anterior.",
        )?;
        let previous = self.installed(&fallback, false)?;
        let bad = std::mem::replace(&mut fresh.active, fallback);
        fresh.failed = Some(fresh.failed.unwrap_or_else(|| bad.clone()).max(bad.clone()));
        self.store(&fresh)?;
        Ok((previous, Some(bad)))
    }
}
