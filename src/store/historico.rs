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

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Entry {
    pub title: String,
    pub url: String,
    pub space: u32,
    pub at: u64,
}

// Newest first, ordered by `at`. Missing fields fall back to the default
// policy, which is what makes a future field addition a tested migration
// instead of a broken archive.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Archive {
    pub days: u32,
    pub cap: u32,
    pub entries: Vec<Entry>,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            days: 90,
            cap: 5000,
            entries: Vec::new(),
        }
    }
}

impl Archive {
    pub(crate) const MAX_DAYS: u32 = 36_500;
    pub(crate) const MAX_CAP: u32 = 100_000;

    fn validate(&self) -> io::Result<()> {
        if self.days > Self::MAX_DAYS || self.cap == 0 || self.cap > Self::MAX_CAP {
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
    fn stale(&self, now: u64) -> u32 {
        if self.days == 0 {
            return 0;
        }
        let cutoff = now.saturating_sub(u64::from(self.days) * 86_400);
        let fresh = self
            .entries
            .partition_point(|entry| entry.at >= cutoff);
        (self.entries.len() - fresh).min(u32::MAX as usize) as u32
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
        let copy: Option<Archive> = read_protected(&self.historico_path()?)?;
        if let Some(data) = &copy {
            data.validate()?;
        }
        Ok(copy)
    }

    pub(crate) fn write_historico(&self, data: &Archive) -> io::Result<()> {
        data.validate()?;
        write_protected(&self.historico_path()?, data)
    }
}

// Uma linha por página na lista visível: dos registros que dividem o
// mesmo espaço e endereço, sobra só o mais recente — a lista é "newest
// first" e o retain preserva a primeira ocorrência. O mesmo endereço em
// outro espaço é outra linha, porque a lista visível filtra por espaço.
// Devolve quantos registros antigos saíram.
pub(crate) fn dedupe(entries: &mut Vec<Entry>) -> usize {
    let before = entries.len();
    let mut seen = std::collections::HashSet::new();
    entries.retain(|e| seen.insert((e.space, e.url.as_str())));
    before - entries.len()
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
            entries: vec![entry("Exemplo", "https://exemplo.invalid/pagina?sim", 1, 10)],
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
    fn a_revisit_leaves_a_single_row_for_the_page() {
        // Visita recorrente a uma URL elegível (sem consulta nem
        // fragmento): o registro antigo sai e o mais recente fica.
        let mut entries = vec![
            entry("Exemplo", "https://exemplo.invalid/", 1, 300),
            entry("Outro", "https://outro.invalid/", 1, 200),
            entry("Exemplo", "https://exemplo.invalid/", 1, 100),
        ];
        let retired = dedupe(&mut entries);
        assert_eq!(retired, 1);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.url.as_str(), e.at))
                .collect::<Vec<_>>(),
            [
                ("https://exemplo.invalid/", 300),
                ("https://outro.invalid/", 200)
            ]
        );
    }

    #[test]
    fn the_same_address_in_another_space_is_not_a_duplicate() {
        let mut entries = vec![
            entry("Exemplo", "https://exemplo.invalid/", 1, 300),
            entry("Exemplo", "https://exemplo.invalid/", 2, 200),
        ];
        assert_eq!(dedupe(&mut entries), 0);
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn stale_counts_only_the_records_strictly_older_than_the_cutoff() {
        let archive = Archive {
            entries: vec![
                entry("Hoje", "https://hoje.invalid/", 1, 9_000),
                entry("Ontem", "https://ontem.invalid/", 1, 8_000),
                entry("Antigo", "https://antigo.invalid/", 1, 100),
            ],
            days: 90,
            cap: 5000,
        };
        // The boundary day itself survives: only strictly older records go.
        assert_eq!(archive.stale(9_000 + 90 * 86_400), 1);
        assert_eq!(archive.stale(0), 0);
        assert_eq!(
            Archive {
                days: 0,
                ..archive.clone()
            }
            .stale(u64::MAX),
            0
        );
    }
}
