use super::*;
use std::{path::PathBuf, time::Duration};
use url::Url;

/// A signed sidecar can bind an already installed portable copy to a public
/// GitHub repository. Web content never supplies an update URL or a token.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    github: String,
    channel: String,
    app: String,
}

impl Repository {
    pub fn new(repo: &str) -> Result<Self> {
        let r = Self {
            github: repo.to_owned(),
            channel: CHANNEL.into(),
            app: APP.into(),
        };
        r.validate()?;
        Ok(r)
    }
    pub fn validate(&self) -> Result<()> {
        let (owner, name) = self
            .github
            .split_once('/')
            .ok_or_else(|| invalid("Informe proprietário/repositório."))?;
        let part = |s: &str| {
            !s.is_empty()
                && !s.starts_with(['-', '.'])
                && !s.ends_with(['-', '.'])
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        };
        ensure(
            self.channel == CHANNEL
                && self.app == APP
                && part(owner)
                && !owner.contains(['.', '_'])
                && owner.len() <= 39
                && part(name)
                && name.len() <= 100,
            "Repositório do canal inválido.",
        )
    }
    fn list(&self) -> String {
        format!(
            "https://api.github.com/repos/{}/releases?per_page=30",
            self.github
        )
    }
    fn asset(&self, v: &Version, name: &str) -> String {
        format!(
            "https://github.com/{}/releases/download/{}/{name}",
            self.github,
            tag(v)
        )
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
}

fn latest(data: &[u8]) -> Result<Option<Version>> {
    let releases: Vec<Release> =
        serde_json::from_slice(data).map_err(|_| invalid("Lista de versões inválida."))?;
    Ok(releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let raw = r.tag_name.strip_prefix('v')?.strip_suffix("-alpha")?;
            let v = version(raw).ok()?;
            let uploaded = |name: &str| {
                r.assets
                    .iter()
                    .any(|a| a.name == name && a.state == "uploaded")
            };
            (tag(&v) == r.tag_name && uploaded(INDEX) && uploaded(&bundle(&v))).then_some(v)
        })
        .max())
}

pub(crate) enum Source {
    Directory(PathBuf),
    Github(Repository),
}

pub(crate) trait Http {
    fn get(&self, url: &str) -> Result<Box<dyn Read>>;
}

pub(crate) struct Tls;
fn allowed_redirect(value: &str) -> bool {
    Url::parse(value).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && matches!(
                u.host_str(),
                Some(
                    "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                        | "github-releases.githubusercontent.com"
                )
            )
            && u.fragment().is_none()
    })
}

impl Http for Tls {
    fn get(&self, url: &str) -> Result<Box<dyn Read>> {
        let mut current = url.to_string();
        let api = url.starts_with("https://api.github.com/");
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .https_only(true)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent("Walden-Nevoa-Updater/1")
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_global(Some(Duration::from_secs(if api { 25 } else { 180 })))
            .build()
            .into();
        for _ in 0..=2 {
            let mut get = agent
                .get(current.as_str())
                .header("Accept-Encoding", "identity");
            if api {
                get = get
                    .header("Accept", "application/vnd.github+json")
                    .header("X-GitHub-Api-Version", "2026-03-10");
            }
            let res = get.call().map_err(|_| {
                io::Error::other(
                    "Não consegui acessar os arquivos do GitHub. Verifique a conexão e o canal.",
                )
            })?;
            if res.status().as_u16() == 200 {
                return Ok(Box::new(res.into_body().into_reader()));
            }
            if res.status().is_redirection()
                && !api
                && let Some(location) = res
                    .headers()
                    .get("Location")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| allowed_redirect(s))
            {
                current = location.to_owned();
                continue;
            }
            return Err(invalid("Resposta inesperada do GitHub."));
        }
        Err(invalid("Redirecionamentos demais no download."))
    }
}

fn limited(reader: impl Read, n: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.take(n + 1).read_to_end(&mut data)?;
    ensure(data.len() as u64 <= n, "Resposta maior que o permitido.")?;
    Ok(data)
}

pub(crate) enum Index {
    Missing,
    Published(Vec<u8>, Option<Version>),
}

impl Source {
    pub(crate) fn open(root: &Path, key: &[u8; 32]) -> Result<Self> {
        let config = root.join("canal.json");
        if config.try_exists()? {
            let r: Repository = verify(&read_small(&config)?, key)?;
            r.validate()?;
            Ok(Self::Github(r))
        } else {
            Ok(Self::Directory(root.join("atualizacoes")))
        }
    }
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Directory(_) => "Pasta local".into(),
            Self::Github(repo) => format!("GitHub · {}", repo.github),
        }
    }
    pub(crate) fn index(&self, http: &impl Http) -> Result<Index> {
        match self {
            Self::Directory(dir) => {
                if !dir.try_exists()? {
                    return Ok(Index::Missing);
                }
                plain(dir, true)?;
                let path = dir.join(INDEX);
                if !path.try_exists()? {
                    return Ok(Index::Missing);
                }
                Ok(Index::Published(read_small(&path)?, None))
            }
            Self::Github(repo) => {
                let list = limited(http.get(&repo.list())?, 4 * 1024 * 1024)?;
                let Some(v) = latest(&list)? else {
                    return Ok(Index::Missing);
                };
                let meta = limited(http.get(&repo.asset(&v, INDEX))?, MAX_METADATA)?;
                Ok(Index::Published(meta, Some(v)))
            }
        }
    }
    pub(crate) fn package(&self, http: &impl Http, v: &Version) -> Result<Box<dyn Read>> {
        let name = bundle(v);
        match self {
            Self::Directory(dir) => {
                let path = dir.join(name);
                plain(&path, false)?;
                Ok(Box::new(File::open(path)?))
            }
            Self::Github(repo) => http.get(&repo.asset(v, &name)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_https_release_asset_redirects() {
        assert!(allowed_redirect(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=x"
        ));
        for u in [
            "http://release-assets.githubusercontent.com/",
            "https://release-assets.githubusercontent.com.example.com/",
            "https://github.com/",
            "https://objects.githubusercontent.com:9000/",
            "https://user@objects.githubusercontent.com/",
            "file:///rev",
        ] {
            assert!(!allowed_redirect(u), "{u}");
        }
    }
    #[test]
    fn restrict_the_repository_boundary() {
        assert!(Repository::new("empresa/Walden-Browser").is_ok());
        for r in [
            "owner/../pkg",
            "foo",
            "f/o?q=true",
            "user/",
            "/walden",
            "x/y#fragment",
            "a/b/c",
            "https://host/repo",
        ] {
            assert!(Repository::new(r).is_err());
        }
    }
}
