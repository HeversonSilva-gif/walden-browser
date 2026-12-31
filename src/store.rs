//! Local profile, encrypted for the current Windows user. There is no credentials schema.
use crate::dpapi::protect;
pub(crate) mod checkpoint;
pub(crate) mod historico;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Link {
    pub title: String,
    pub url: String,
    pub space: u32,
    #[serde(default)]
    pub scroll: u32,
    #[serde(default)]
    pub seconds: Option<f64>,
    // DOM ordinal only. A media URL may contain temporary signed parameters.
    #[serde(default)]
    pub video: Option<u32>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    pub page: Option<Link>,
    pub space: u32,
}

// Uma decisão persistida por origem (esquema://host:porta), para uma das
// features expostas pelo núcleo (1 câmera, 2 microfone, 3 notificações,
// 4 geolocalização). O estado segue o contrato de walden_permissao_v1:
// 1 permitido, 2 negado — a ausência do registro é a negação padrão.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct PermissionRule {
    pub origin: String,
    pub feature: u8,
    pub state: u8,
}

// Teto de decisões registradas: pedidos negados de origens desconhecidas
// criam registros sozinhos, e o perfil tem teto próprio de 16 MiB.
pub(crate) const MAX_PERMISSIONS: usize = 500;

// Como o host trata uma negação nova diante do teto: registra (painel com
// espaço), descarta calado (o aviso já saiu neste episódio) ou descarta
// com o aviso único. O aviso não se repete a cada descarte; um registro
// novo rearma o aviso para o episódio seguinte.
#[derive(Debug, PartialEq)]
pub(crate) enum CapDecision {
    Record,
    Discard,
    Warn,
}

pub(crate) fn cap_decision(len: usize, warned: bool) -> CapDecision {
    if len < MAX_PERMISSIONS {
        return CapDecision::Record;
    }
    if warned {
        return CapDecision::Discard;
    }
    CapDecision::Warn
}

// O contrato de walden_permissao_v1 vale também no disco: feature 1..=4,
// state 1..=2 (1 permitido, 2 negado) e origem não vazia. Registro fora
// do contrato é descartado na leitura do perfil — o painel nunca pode
// transformar um registro corrompido em permissão com um toque.
pub(crate) fn valid_permission_rule(rule: &PermissionRule) -> bool {
    (1..=4).contains(&rule.feature) && (1..=2).contains(&rule.state) && !rule.origin.is_empty()
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Research {
    pub label: String,
    pub space: u32,
    #[serde(default)]
    pub selected: usize,
    #[serde(default)]
    pub pinned: usize,
    pub pages: Vec<Link>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub expanded: bool,
    pub favorites: Vec<Link>,
    pub notes: Vec<Note>,
    pub sessions: Vec<Research>,
    pub exceptions: Vec<String>,
    pub permissions: Vec<PermissionRule>,
    pub agent_model: String,
    pub manual_updates: bool,
    pub last_update_check: u64,
    // Id do mecanismo de busca decidido por walden_busca_v1: 0 é o padrão
    // atual (DuckDuckGo HTML), 1 mantém o HTML e 2 escolhe o Lite. O
    // #[serde(default)] do contêiner cobre perfis escritos antes do campo.
    #[serde(default)]
    pub search_engine: u32,
}

pub struct Storage {
    path: Option<PathBuf>,
    // Keep the OS lock until the instance closes, including on a crash.
    _exclusive: Option<fs::File>,
    pub profile: Profile,
    pub error: Option<String>,
}

pub(crate) const MAX_FILE: u64 = 16 * 1024 * 1024;

pub(crate) enum Edit<T> {
    Append { record: T },
    Replace { index: usize, record: T },
    Remove { indices: Vec<usize> },
}

impl Storage {
    pub fn open(folder: Option<PathBuf>) -> Self {
        let temporary = |message| Self {
            path: None,
            _exclusive: None,
            profile: Profile::default(),
            error: message,
        };
        let Some(dir) = folder else {
            return temporary(None);
        };
        let path = dir.join("perfil-v1.dat");
        // Lock a separate file. The data file is replaced atomically on every save.
        let lock = fs::create_dir_all(&dir).and_then(|()| {
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join("perfil-v1.lock"))
        });
        let Ok(lock) = lock else {
            return temporary(Some(
                "Pasta de dados indisponível. Esta sessão é temporária.".into(),
            ));
        };
        if lock.try_lock().is_err() {
            return temporary(Some(
                "Perfil em uso. Esta janela é temporária e não grava alterações.".into(),
            ));
        }
        match read_profile(&path) {
            Ok(profile) => Self {path:Some(path), _exclusive:Some(lock), profile, error:None},
            Err(_) => temporary(Some("Não consegui abrir o perfil. Os dados originais foram preservados. Esta sessão é temporária.".into()))
        }
    }

    // Apply just one collection edit. Keep the removed values until the
    // encrypted replacement succeeds, without cloning the rest of the profile.
    pub(crate) fn commit<T>(
        &mut self,
        collection: fn(&mut Profile) -> &mut Vec<T>,
        edit: Edit<T>,
    ) -> io::Result<()> {
        let items = collection(&mut self.profile);
        match edit {
            Edit::Append { record } => {
                items.push(record);
                self.save().inspect_err(|_| {
                    collection(&mut self.profile).pop();
                })
            }
            Edit::Replace { index, record } => {
                let Some(item) = items.get_mut(index) else {
                    return Err(io::Error::other("índice inválido"));
                };
                let previous = std::mem::replace(item, record);
                self.save()
                    .inspect_err(|_| collection(&mut self.profile)[index] = previous)
            }
            Edit::Remove { indices } => {
                if indices.last().is_none_or(|&i| i >= items.len())
                    || indices.windows(2).any(|pair| pair[0] >= pair[1])
                {
                    return Err(io::Error::other("índices inválidos"));
                }
                let mut next = indices.iter().copied().peekable();
                let mut index = indices[0];
                let removed: Vec<_> = items
                    .extract_if(index.., |_| {
                        let remove = next.next_if_eq(&index).is_some();
                        index += 1;
                        remove
                    })
                    .collect();
                self.save().inspect_err(|_| {
                    let items = collection(&mut self.profile);
                    for (i, record) in indices.into_iter().zip(removed) {
                        items.insert(i, record);
                    }
                })
            }
        }
    }

    pub fn save(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            if self.error.is_some() {
                return Err(io::Error::other("perfil indisponível"));
            }
            return Ok(());
        };
        write_protected(path, &self.profile)
    }
}

fn write_protected(path: &std::path::Path, value: &impl Serialize) -> io::Result<()> {
    let bytes = protect(&serde_json::to_vec(value)?, true)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(io::Error::other("perfil cheio"));
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)
}

fn read_profile(path: &std::path::Path) -> io::Result<Profile> {
    let mut profile: Profile = read_protected(path)?.unwrap_or_default();
    // Descarte audível dos registros fora do contrato — a leitura continua
    // válida; só a decisão inválida some, como nos demais arquivos.
    let before = profile.permissions.len();
    profile
        .permissions
        .retain(|rule| valid_permission_rule(rule));
    if profile.permissions.len() != before {
        eprintln!(
            "walden: {} decisão(ões) de permissão fora do contrato descartada(s) do perfil",
            before - profile.permissions.len()
        );
    }
    Ok(profile)
}

fn read_protected<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> io::Result<Option<T>> {
    match fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.len() <= MAX_FILE => (),
        _ => return Err(io::Error::other("arquivo inválido")),
    }
    let clear = protect(&fs::read(path)?, false)?;
    Ok(Some(serde_json::from_slice(&clear)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_permission_cap_warns_once_per_episode() {
        use CapDecision::*;
        // Painel cheio: só a primeira negação descartada emite o aviso; as
        // seguintes descartam caladas — um toast por descarte não é único.
        assert_eq!(cap_decision(MAX_PERMISSIONS, false), Warn);
        assert_eq!(cap_decision(MAX_PERMISSIONS, true), Discard);
        assert_eq!(cap_decision(MAX_PERMISSIONS, true), Discard);
        // Painel com espaço registra de novo — e o host rearma o aviso do
        // episódio seguinte no registro.
        assert_eq!(cap_decision(MAX_PERMISSIONS - 1, true), Record);
        assert_eq!(cap_decision(MAX_PERMISSIONS - 1, false), Record);
    }

    #[test]
    fn legacy_profiles_default_to_the_first_check_and_keep_existing_preferences() {
        let old: Profile =
            serde_json::from_str(r#"{"expanded":true,"agent_model":"local"}"#).unwrap();
        assert!(old.expanded && old.agent_model == "local");
        assert!(!old.manual_updates && old.last_update_check == 0);
    }

    #[test]
    fn profiles_without_permissions_default_to_no_saved_decisions() {
        // A profile written before the field migrates to the default: no
        // saved decisions, which keeps the default denial everywhere.
        let old: Profile =
            serde_json::from_str(r#"{"expanded":true,"exceptions":["local.invalid"]}"#).unwrap();
        assert!(old.permissions.is_empty());
        let with: Profile = serde_json::from_str(
            r#"{"permissions":[
                {"origin":"https://exemplo.invalid","feature":1,"state":2},
                {"origin":"http://localhost:8000","feature":4,"state":1}
            ]}"#,
        )
        .unwrap();
        assert_eq!(with.permissions.len(), 2);
        assert_eq!((with.permissions[0].origin.as_str(), with.permissions[0].feature, with.permissions[0].state),
            ("https://exemplo.invalid", 1, 2));
        assert_eq!((with.permissions[1].origin.as_str(), with.permissions[1].feature, with.permissions[1].state),
            ("http://localhost:8000", 4, 1));
    }

    #[test]
    fn old_library_records_keep_their_wire_defaults() {
        let profile: Profile = serde_json::from_str(r#"{
            "sessions":[{"label":"Ação","space":2,"pages":[{"title":"🦉","url":"https://local.invalid/","space":2}]}],
            "notes":[{"text":"日本語","space":1}],"exceptions":["local.invalid"]
        }"#).unwrap();
        let saved = &profile.sessions[0];
        let page = &saved.pages[0];
        assert_eq!(
            (saved.selected, page.scroll, page.seconds, page.video),
            (0, 0, None, None)
        );
        assert_eq!(page.title, "🦉");
        assert!(profile.notes[0].page.is_none());
        assert_eq!(profile.exceptions, ["local.invalid"]);
    }

    #[test]
    fn out_of_contract_permission_rules_are_dropped_from_the_profile() {
        let origin = "https://exemplo.invalid";
        assert!(valid_permission_rule(&PermissionRule {
            origin: origin.into(),
            feature: 1,
            state: 2
        }));
        assert!(valid_permission_rule(&PermissionRule {
            origin: origin.into(),
            feature: 4,
            state: 1
        }));
        // Feature fora de 1..=4, state fora de 1..=2 e origem vazia: fora
        // do contrato, descartados na leitura do perfil.
        for (feature, state) in [(0, 1), (5, 1), (255, 1), (1, 0), (1, 3), (2, 7)] {
            assert!(!valid_permission_rule(&PermissionRule {
                origin: origin.into(),
                feature,
                state
            }));
        }
        assert!(!valid_permission_rule(&PermissionRule {
            origin: String::new(),
            feature: 1,
            state: 1
        }));
    }

    #[test]
    fn profiles_without_a_search_engine_open_with_the_default() {
        // Perfil escrito antes do campo: abre com o mecanismo padrão
        // (0 = DuckDuckGo HTML) e mantém as preferências existentes; um
        // perfil que já escolheu relê a escolha sem migração manual.
        let old: Profile =
            serde_json::from_str(r#"{"expanded":true,"agent_model":"local"}"#).unwrap();
        assert_eq!(old.search_engine, 0);
        let with: Profile = serde_json::from_str(r#"{"search_engine":2}"#).unwrap();
        assert_eq!(with.search_engine, 2);
    }

    #[test]
    fn failed_or_malformed_library_edits_leave_records_in_their_original_order() {
        let mut store = Storage::open(None);
        store.profile.exceptions = ["a", "b", "c", "d", "e"].map(String::from).into();
        fn sites(profile: &mut Profile) -> &mut Vec<String> {
            &mut profile.exceptions
        }
        for indices in [vec![], vec![0, 5], vec![2, 2], vec![3, 1]] {
            assert!(store.commit(sites, Edit::Remove { indices }).is_err());
        }
        assert!(
            store
                .commit(
                    sites,
                    Edit::Replace {
                        index: 5,
                        record: "x".into()
                    }
                )
                .is_err()
        );
        store.error = Some("falha simulada".into());
        assert!(
            store
                .commit(
                    sites,
                    Edit::Replace {
                        index: 1,
                        record: "x".into()
                    }
                )
                .is_err()
        );
        assert!(
            store
                .commit(sites, Edit::Append { record: "f".into() })
                .is_err()
        );
        assert!(
            store
                .commit(
                    sites,
                    Edit::Remove {
                        indices: vec![1, 3]
                    }
                )
                .is_err()
        );
        assert_eq!(store.profile.exceptions, ["a", "b", "c", "d", "e"]);
        store.error = None;
        store
            .commit(
                sites,
                Edit::Remove {
                    indices: vec![1, 3],
                },
            )
            .unwrap();
        assert_eq!(store.profile.exceptions, ["a", "c", "e"]);
    }

    #[test]
    fn roundtrip_profile_and_preserve_corrupt_original() {
        let dir = std::env::temp_dir().join(format!(
            "walden-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut store = Storage::open(Some(dir.clone()));
        store.profile.manual_updates = true;
        store.profile.last_update_check = 123;
        store.profile.notes.push(Note {
            text: "nota-secreta".into(),
            page: None,
            space: 1,
        });
        store.save().unwrap();
        let path = dir.join("perfil-v1.dat");
        let data = fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&data).contains("nota-secreta"));
        let mut concurrent = Storage::open(Some(dir.clone()));
        assert!(concurrent.error.is_some() && concurrent.save().is_err());
        assert!(concurrent.profile.notes.is_empty());
        assert_eq!(fs::read(&path).unwrap(), data);
        drop(store);
        let mut store = Storage::open(Some(dir.clone()));
        assert_eq!(store.profile.notes[0].text, "nota-secreta");
        assert!(store.profile.manual_updates);
        assert_eq!(store.profile.last_update_check, 123);
        store.profile.notes.clear();
        store.save().unwrap();
        drop(store);
        assert!(Storage::open(Some(dir.clone())).profile.notes.is_empty());
        fs::write(&path, b"invalid").unwrap();
        let mut failed = Storage::open(Some(dir.clone()));
        assert!(failed.error.is_some() && failed.save().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"invalid");
        fs::remove_file(path).unwrap();
        fs::remove_file(dir.join("perfil-v1.lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn a_panel_removed_bookmark_stays_removed_across_the_profile_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "walden-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut store = Storage::open(Some(dir.clone()));
        store.profile.favorites.push(Link {
            title: "Leitura 🦉".into(),
            url: "https://local.invalid/página".into(),
            space: 2,
            scroll: 12,
            seconds: Some(3.5),
            video: Some(1),
        });
        store.profile.favorites.push(Link {
            title: "Outro espaço".into(),
            url: "https://outra.invalid/".into(),
            space: 3,
            scroll: 0,
            seconds: None,
            video: None,
        });
        store.save().unwrap();
        // Formato do perfil inalterado: o favorito completo relê igual.
        drop(store);
        let mut store = Storage::open(Some(dir.clone()));
        assert_eq!(
            (store.profile.favorites[0].title.as_str(), store.profile.favorites[0].space, store.profile.favorites[0].scroll),
            ("Leitura 🦉", 2, 12)
        );
        // Exclusão pelo painel Bookmarks: o índice é o da lista inteira.
        store
            .commit(|p| &mut p.favorites, Edit::Remove { indices: vec![0] })
            .unwrap();
        drop(store);
        let reopened = Storage::open(Some(dir.clone()));
        assert_eq!(reopened.profile.favorites.len(), 1);
        assert_eq!(reopened.profile.favorites[0].space, 3);
        fs::remove_file(dir.join("perfil-v1.dat")).unwrap();
        fs::remove_file(dir.join("perfil-v1.lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
