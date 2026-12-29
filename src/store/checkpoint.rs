//! A dedicated encrypted file, under the same OS lock as the profile.
//! No profile key, temporary session or IPC process can opt in implicitly.
use super::{Link, Research, Storage, read_protected, write_protected};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};
use url::Url;

#[derive(Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Archive {
    pub sessions: Vec<Research>,
    pub omitted: u32,
}

pub(crate) fn eligible(text: &str) -> Option<Url> {
    let url = (text.len() <= 8192)
        .then(|| Url::parse(text).ok())
        .flatten()?;
    (crate::model::web_url(&url) && url.query().is_none() && url.fragment().is_none())
        .then_some(url)
}

fn valid_entry(page: &Link, space: u32) -> bool {
    page.space == space
        && eligible(&page.url).is_some_and(|u| u.host_str() == Some(page.title.as_str()))
        && page.seconds.is_none_or(crate::media::valid_time)
}

impl Archive {
    pub fn validate(&self) -> io::Result<()> {
        let mut seen = [false; 3];
        let mut left = 256usize;
        for item in &self.sessions {
            let i = item.space.wrapping_sub(1) as usize;
            if i >= seen.len()
                || seen[i]
                || item.pages.len() > left
                || item.selected >= item.pages.len()
                || item.pinned > item.pages.len()
                || item.label != "Recuperada"
                || !item.pages.iter().all(|p| valid_entry(p, item.space))
            {
                return Err(io::Error::other("cópia de recuperação inválida"));
            }
            seen[i] = true;
            left -= item.pages.len();
        }
        Ok(())
    }
}

impl Storage {
    fn journal_path(&self) -> io::Result<PathBuf> {
        self.path
            .as_ref()
            .filter(|_| self._exclusive.is_some())
            .map(|file| file.with_file_name("recuperacao-v1.dat"))
            .ok_or_else(|| io::Error::other("perfil temporário"))
    }

    pub fn journal_available(&self) -> bool {
        self._exclusive.is_some() && self.path.is_some()
    }

    pub fn read_journal(&self) -> io::Result<Option<Archive>> {
        let copy: Option<Archive> = read_protected(&self.journal_path()?)?;
        if let Some(data) = &copy {
            data.validate()?;
        }
        Ok(copy)
    }

    pub fn write_journal(&self, data: &Archive) -> io::Result<()> {
        data.validate()?;
        write_protected(&self.journal_path()?, data)
    }

    pub fn disable_journal(&self) -> io::Result<()> {
        fs::remove_file(self.journal_path()?)
    }

    pub fn import_journal(&mut self, data: &Archive) -> io::Result<()> {
        data.validate()?;
        let first = self.profile.sessions.len();
        // A crash between the two atomic replacements must not duplicate
        // the sessions when import is repeated on the next run.
        for item in &data.sessions {
            if !self.profile.sessions.contains(item) {
                self.profile.sessions.push(item.clone());
            }
        }
        if self.profile.sessions.len() != first {
            self.save()
                .inspect_err(|_| self.profile.sessions.truncate(first))?;
        }
        self.write_journal(&Archive::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Archive {
        Archive {
            sessions: vec![Research {
                label: "Recuperada".into(),
                space: 2,
                selected: 0,
                pinned: 1,
                pages: vec![Link {
                    title: "janela.invalid".into(),
                    url: "https://janela.invalid/teste".into(),
                    space: 2,
                    scroll: 75,
                    seconds: None,
                    video: None,
                }],
            }],
            omitted: 2,
        }
    }

    #[test]
    fn checkpoint_excludes_credentials_transient_parameters_and_broken_metadata() {
        for url in [
            "about:blank",
            "https://exemplo.invalid/?temporario=sim",
            "https://exemplo.invalid/#a",
            "https://teste@exemplo.invalid/",
            "file:///teste",
        ] {
            assert!(eligible(url).is_none());
        }
        assert!(eligible("https://janela.invalid/teste").is_some());
        let mut data = example();
        data.validate().unwrap();
        data.sessions[0].pinned = 2;
        assert!(data.validate().is_err());
        data.sessions[0].pinned = 1;
        data.sessions[0].pages[0].space = 3;
        assert!(data.validate().is_err());
        assert!(Storage::open(None).write_journal(&data).is_err());
    }

    #[test]
    fn checkpoint_requires_lock_preserves_failed_import_and_handles_replay() {
        let dir = std::env::temp_dir().join(format!(
            "walden-cp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let mut db = Storage::open(Some(dir.clone()));
        let data = example();
        assert!(db.read_journal().unwrap().is_none());
        db.write_journal(&data).unwrap();
        let file = db.journal_path().unwrap();
        let bytes = fs::read(&file).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("janela.invalid"));
        assert!(Storage::open(Some(dir.clone())).read_journal().is_err());
        let occupied = dir.join("perfil-v1.dat");
        fs::create_dir(&occupied).unwrap();
        assert!(db.import_journal(&data).is_err());
        assert!(db.profile.sessions.is_empty());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        fs::remove_dir(&occupied).unwrap();
        drop(db);
        let mut db = Storage::open(Some(dir.clone()));
        assert!(db.read_journal().unwrap().as_ref() == Some(&data));
        db.import_journal(&data).unwrap();
        db.write_journal(&data).unwrap();
        db.import_journal(&data).unwrap();
        assert!(db.profile.sessions == data.sessions);
        assert!(db.read_journal().unwrap().unwrap().sessions.is_empty());
        fs::write(&file, b"corrompida").unwrap();
        assert!(db.read_journal().is_err());
        db.save().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"corrompida");
        drop(db);
        for entry in fs::read_dir(&dir).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
