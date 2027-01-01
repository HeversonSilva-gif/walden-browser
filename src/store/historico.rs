//! A dedicated encrypted file, under the same OS lock as the profile.
//! The retention policy comes from the core (`walden_historico_v1`); this
//! file only holds what the policy let survive, with the same eligibility
//! the recovery archive applies and the same DPAPI protection.
use super::{Storage, read_protected, write_protected};
use serde::{Deserialize, Serialize};
use std::io;

// A conservative per-record weight for the purge audit. It bounds the
// serialized entry (title, address, space, timestamp and JSON overhead)
// without measuring every record on every visit. The reason codes stay a
// Blood contract, named in historico_test.blood's header.
pub(crate) const UNIT_BYTES: u32 = 192;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Entry {
    pub title: String,
    pub url: String,
    pub space: u32,
    pub at: u64,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            title: String::new(),
            url: String::new(),
            space: 0,
            at: 0,
        }
    }
}

// Newest first, ordered by `at`. Missing fields fall back to the default
// policy, which is what makes a future field addition a tested migration
// instead of a broken archive.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Archive {
    pub days: u32,
    pub cap: u32,
    // The chosen retention window, kept outside the on/off switch: turning
    // the record off never forgets it, so turning it on revives the same
    // window — and expiry keeps measuring while the record is off.
    pub window: u32,
    pub entries: Vec<Entry>,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            days: 90,
            cap: 5000,
            window: 90,
            entries: Vec::new(),
        }
    }
}

impl Archive {
    pub(crate) const MAX_DAYS: u32 = 36_500;
    pub(crate) const MAX_CAP: u32 = 100_000;

    fn validate(&self) -> io::Result<()> {
        // The panel only offers 7, 30, 90 and 365 days; anything else says
        // the file was not written by this contract. `days` carries the
        // switch (0 is off) and, while on, it must be the chosen window.
        if self.window != 7 && self.window != 30 && self.window != 90 && self.window != 365
            || self.days > Self::MAX_DAYS
            || self.days != 0 && self.days != self.window
            || self.cap == 0
            || self.cap > Self::MAX_CAP
        {
            return Err(io::Error::other("política de histórico inválida"));
        }
        let mut last = u64::MAX;
        for entry in &self.entries {
            if entry.space.wrapping_sub(1) >= 3
                || entry.title.chars().count() > 220
                || entry.at > last
                || super::checkpoint::eligible(&entry.url).is_none()
            {
                return Err(io::Error::other("registro de histórico inválido"));
            }
            last = entry.at;
        }
        Ok(())
    }

    // A host fact for the core: how many records are strictly older than
    // the window cutoff. The decision to purge stays in Blood.
    pub(crate) fn stale(&self, now: u64) -> u32 {
        // The window keeps measuring while recording is off: what is past
        // its day expires anyway, at the next opening or policy change.
        let days = if self.days == 0 {
            self.window
        } else {
            self.days
        };
        let cutoff = now.saturating_sub(u64::from(days) * 86_400);
        let fresh = self.entries.partition_point(|entry| entry.at >= cutoff);
        (self.entries.len() - fresh).min(u32::MAX as usize) as u32
    }

    // Opening the browser and changing the option drop what the window
    // already retires. Newest first, the stale records are the tail.
    pub(crate) fn expire(&mut self, now: u64) -> u32 {
        let stale = self.stale(now) as usize;
        if stale > 0 {
            self.entries.truncate(self.entries.len() - stale);
        }
        stale as u32
    }
}

impl Storage {
    fn historico_path(&self) -> io::Result<std::path::PathBuf> {
        self.path
            .as_ref()
            .filter(|_| self._exclusive.is_some())
            .map(|file| file.with_file_name("historico-v1.dat"))
            .ok_or_else(|| io::Error::other("perfil temporário"))
    }

    pub(crate) fn read_historico(&self) -> io::Result<Option<Archive>> {
        let mut copy: Option<Archive> = read_protected(&self.historico_path()?)?;
        if let Some(data) = &mut copy {
            // An archive written before the window lived outside the
            // on/off switch adopts its days as the chosen window.
            if data.days != 0 {
                data.window = data.days;
            }
            data.validate()?;
        }
        Ok(copy)
    }

    // A clear retires the file itself: an unreadable archive must not keep
    // every later write failing. A missing file is already gone.
    pub(crate) fn remove_historico(&self) -> io::Result<()> {
        match std::fs::remove_file(self.historico_path()?) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    pub(crate) fn write_historico(&self, data: &Archive) -> io::Result<()> {
        data.validate()?;
        write_protected(&self.historico_path()?, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, url: &str, space: u32, at: u64) -> Entry {
        Entry {
            title: title.into(),
            url: url.into(),
            space,
            at,
        }
    }

    #[test]
    fn a_url_with_query_is_never_an_eligible_history_record() {
        for url in [
            "https://exemplo.invalid/pagina?busca=sim",
            "https://exemplo.invalid/#topo",
            "https://usuario@exemplo.invalid/",
            "about:blank",
            "file:///local",
        ] {
            assert!(super::super::checkpoint::eligible(url).is_none(), "{url}");
        }
        assert!(super::super::checkpoint::eligible("https://exemplo.invalid/pagina").is_some());
        let archive = Archive {
            entries: vec![entry(
                "Exemplo",
                "https://exemplo.invalid/pagina?sim",
                1,
                10,
            )],
            ..Default::default()
        };
        assert!(archive.validate().is_err());
    }

    #[test]
    fn historico_roundtrip_migrates_missing_fields_and_refuses_broken_archives() {
        let dir = std::env::temp_dir().join(format!(
            "walden-hist-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut store = Storage::open(Some(dir.clone()));
        assert!(store.read_historico().unwrap().is_none());
        let archive = Archive {
            entries: vec![
                entry("Recém", "https://novo.invalid/", 1, 200),
                entry("Antigo", "https://velho.invalid/", 2, 100),
            ],
            ..Default::default()
        };
        store.write_historico(&archive).unwrap();
        let path = dir.join("historico-v1.dat");
        let bytes = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("novo.invalid"));
        drop(store);
        let store = Storage::open(Some(dir.clone()));
        assert_eq!(store.read_historico().unwrap(), Some(archive));

        // A future format that drops a field migrates to the default
        // policy instead of failing the whole archive.
        let clear = crate::dpapi::protect(&bytes, false).unwrap();
        let legacy: serde_json::Value = serde_json::from_slice(&clear).unwrap();
        let migrated: Archive = serde_json::from_value(
            legacy
                .as_object()
                .unwrap()
                .iter()
                .filter(|(k, _)| k.as_str() != "days")
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect::<serde_json::Map<String, serde_json::Value>>()
                .into(),
        )
        .unwrap();
        assert_eq!(migrated.days, 90);

        for broken in [
            Archive {
                days: Archive::MAX_DAYS + 1,
                ..Default::default()
            },
            Archive {
                cap: 0,
                ..Default::default()
            },
            Archive {
                cap: Archive::MAX_CAP + 1,
                ..Default::default()
            },
            Archive {
                entries: vec![entry("Fora", "https://outro.invalid/", 7, 200)],
                ..Default::default()
            },
            Archive {
                entries: vec![
                    entry("Recente", "https://novo.invalid/", 1, 100),
                    entry("Velho", "https://velho.invalid/", 1, 200),
                ],
                ..Default::default()
            },
        ] {
            assert!(broken.validate().is_err());
            assert!(store.write_historico(&broken).is_err());
        }
    }

    #[test]
    fn stale_counts_only_the_records_strictly_older_than_the_cutoff() {
        let archive = Archive {
            entries: vec![
                entry("Hoje", "https://hoje.invalid/", 1, 9_000),
                entry("Ontem", "https://ontem.invalid/", 1, 8_000),
                entry("Antigo", "https://antigo.invalid/", 1, 100),
            ],
            ..Default::default()
        };
        // The boundary day itself survives: only strictly older records go.
        assert_eq!(archive.stale(9_000 + 90 * 86_400), 2);
        assert_eq!(archive.stale(0), 0);
        // With the record off, the chosen window keeps measuring anyway:
        // the next opening or option change retires what is past it.
        assert_eq!(
            Archive {
                days: 0,
                ..archive.clone()
            }
            .stale(u64::MAX),
            3
        );
    }

    #[test]
    fn expire_drops_only_what_the_window_already_retires() {
        let mut archive = Archive {
            entries: vec![
                entry("Hoje", "https://hoje.invalid/", 1, 9_000),
                entry("Antigo", "https://antigo.invalid/", 1, 100),
            ],
            ..Default::default()
        };
        assert_eq!(archive.expire(9_000), 0);
        assert_eq!(archive.entries.len(), 2);
        assert_eq!(archive.expire(9_000 + 90 * 86_400), 1);
        assert_eq!(archive.entries.len(), 1);
        // Recording off does not freeze expiry: the chosen window keeps
        // measuring, newest first, the stale records are the tail.
        archive.days = 0;
        assert_eq!(archive.expire(u64::MAX), 1);
        assert!(archive.entries.is_empty());
    }
}
