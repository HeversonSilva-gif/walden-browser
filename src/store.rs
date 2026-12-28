//! Local profile, encrypted for the current Windows user. There is no credentials schema.
use crate::dpapi::protect;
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
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    pub page: Option<Link>,
    pub space: u32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Research {
    pub label: String,
    pub space: u32,
    #[serde(default)]
    pub selected: usize,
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
    pub agent_model: String,
    pub manual_updates: bool,
    pub last_update_check: u64,
}

pub struct Storage {
    path: Option<PathBuf>,
    // Keep the OS lock until the instance closes, including on a crash.
    _exclusive: Option<fs::File>,
    pub profile: Profile,
    pub error: Option<String>,
}

const MAX_FILE: u64 = 16 * 1024 * 1024;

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

    pub fn save(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            if self.error.is_some() {
                return Err(io::Error::other("perfil indisponível"));
            }
            return Ok(());
        };
        let bytes = protect(&serde_json::to_vec(&self.profile)?, true)?;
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
}

fn read_profile(path: &std::path::Path) -> io::Result<Profile> {
    match fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Profile::default()),
        Ok(meta) if meta.len() <= MAX_FILE => (),
        _ => return Err(io::Error::other("arquivo inválido")),
    }
    let clear = protect(&fs::read(path)?, false)?;
    Ok(serde_json::from_slice(&clear)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_profiles_default_to_the_first_check_and_keep_existing_preferences() {
        let old: Profile =
            serde_json::from_str(r#"{"expanded":true,"agent_model":"local"}"#).unwrap();
        assert!(old.expanded && old.agent_model == "local");
        assert!(!old.manual_updates && old.last_update_check == 0);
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
}
