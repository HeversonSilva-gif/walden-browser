//! Single, bounded decision per library action. Text and media stay in the
//! profile. The shared rows contain numeric facts and never borrow strings.
use super::{Model, Session, domain::SessionRow, ffi};
use crate::store::{Edit, Link, Note, Research};
pub(crate) use ffi::{walden_LibraryFacts as Facts, walden_NoteEvent as NoteEvent};

impl super::Model {
    pub fn sheet(&self) -> ffi::walden_NoteSheet {
        self.sheets[(self.session.space - 1) as usize]
    }
    pub fn edit_note(&mut self, event: NoteEvent) -> ffi::walden_NoteEffect {
        if !super::gate("notebook", super::HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
            return ffi::walden_NoteEffect::default();
        }
        // SAFETY: three fixed editor slots. No native strings or references
        // are borrowed after the synchronous call.
        super::checked(unsafe {
            ffi::walden_notebook_v1(
                &self.session,
                self.sheets.as_mut_ptr(),
                self.sheets.len(),
                &event,
            )
        })
    }
}

pub const REMOVE: u32 = 1;
pub const CAPTURE: u32 = 2;
pub const APPEND: u32 = 3;

pub fn plan(
    state: &Session,
    input: Facts,
    rows: &[SessionRow],
) -> Result<(ffi::walden_LibraryPlan, String), String> {
    let mut bytes = [0; 192];
    if !super::gate(
        "library",
        super::HOST_ORIGIN,
        true,
        bytes.len() as u64,
        bytes.len() as u64,
        0,
        0,
        0,
    ) {
        return Err("Biblioteca indisponível.".into());
    }
    // SAFETY: all facts and rows are read-only. Only the bounded message
    // buffer is writable, and no reference outlives this call.
    let reply = super::checked(unsafe {
        ffi::walden_library_v12(
            state,
            &input,
            rows.as_ptr(),
            rows.len(),
            bytes.as_mut_ptr(),
            bytes.len(),
        )
    });
    let text = bytes
        .get(..reply.bytes as usize)
        .and_then(|s| std::str::from_utf8(s).ok())
        .ok_or("Resposta inválida da biblioteca.")?
        .to_owned();
    if reply.accepted == 1 {
        Ok((reply, text))
    } else {
        Err(text)
    }
}

// Both the command and its asynchronous reply use the original private key.
pub(crate) fn favorite_indices<'a>(
    favorites: &'a [Link],
    key: &'a (u32, String),
) -> impl Iterator<Item = usize> + 'a {
    favorites
        .iter()
        .enumerate()
        .filter_map(move |(i, p)| (p.space == key.0 && p.url == key.1).then_some(i))
}

pub fn note(
    model: &Model,
    notes: &[Note],
    text: &str,
    page: Option<&Link>,
    waiting: bool,
) -> Result<Edit<Note>, String> {
    let editing = model.sheet().editing;
    let index = editing.checked_sub(1).map(|i| i as usize);
    let text = text.trim();
    let facts = Facts {
        kind: 29,
        editing,
        owner: index.and_then(|i| notes.get(i)).map_or(0, |n| n.space),
        source: page.map_or(0, |p| p.space),
        linked: page.is_some().into(),
        empty: text.is_empty().into(),
        waiting: waiting.into(),
        ..Default::default()
    };
    let (chosen, _) = plan(&model.session, facts, &[])?;
    let record = Note {
        text: text.into(),
        page: page.cloned(),
        space: chosen.space,
    };
    Ok(match index {
        Some(index) => Edit::Replace { index, record },
        None => Edit::Append { record },
    })
}

/// Borrow only the pages to install. URLs are validated before changing
/// any tabs. Text is cloned into the live pages only after the batch commits.
pub fn restore<'a>(
    model: &Model,
    sessions: &'a [Research],
    index: usize,
    ticket: Option<u64>,
) -> Result<(Vec<&'a Link>, super::RestoreSet), &'static str> {
    let changed = "A sessão mudou. Revise as abas novamente.";
    let saved = sessions.get(index).ok_or(changed)?;
    let choice = match ticket {
        None => None,
        Some(key) => Some(
            model
                .restore_review
                .as_ref()
                .filter(|p| {
                    p.index == index
                        && p.ticket == key
                        && p.ready()
                        && p.current(&model.session, sessions)
                })
                .ok_or(changed)?,
        ),
    };
    let batch = choice.map_or(
        super::RestoreSet {
            space: saved.space,
            selected: saved.selected as u64,
            pinned: saved.pinned as u64,
        },
        |p| p.selection(),
    );
    let mut pages = Vec::new();
    pages
        .try_reserve_exact(choice.map_or(saved.pages.len(), |p| p.count()))
        .map_err(|_| changed)?;
    for (i, page) in saved.pages.iter().enumerate() {
        if choice.is_some_and(|p| !p.marked(i)) {
            continue;
        }
        if !url::Url::parse(&page.url).is_ok_and(|u| super::web_url(&u)) {
            return Err("Esta sessão contém endereços inválidos.");
        }
        pages.push(page);
    }
    Ok((pages, batch))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_editor_can_only_replace_one_note_in_its_workspace() {
        let mut model = Model::new(false);
        model.sheets[0].editing = 1;
        let mut notes = [Note {
            space: 2,
            page: None,
            text: "Antes".into(),
        }];
        assert!(note(&model, &notes, "novo", None, false).is_err());
        notes[0].space = 1;
        let Edit::Replace { index, record } =
            note(&model, &notes, "Última revisão 🪐", None, false).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (index, record.space, record.text.as_str()),
            (0, 1, "Última revisão 🪐")
        );
        let facts = Facts {
            kind: 106,
            editing: 1,
            index: 0,
            owner: 1,
            ..Default::default()
        };
        assert!(plan(&model.session, facts, &[]).is_err_and(|s| s.contains("edição")));
    }

    #[test]
    fn linked_note_keeps_unicode_and_second_player_without_transcoding_the_record() {
        let model = Model::new(false);
        let text = format!("\u{3000}{}\u{a0}", "Ação 🦉 日本語".repeat(5000));
        let clip = Link {
            title: "Vídeo 🦉".into(),
            url: "https://local.invalid/".into(),
            space: 2,
            scroll: 99,
            seconds: Some(2.03),
            video: Some(1),
        };
        let Edit::Append { record } = note(&model, &[], &text, Some(&clip), false).unwrap() else {
            panic!()
        };
        assert_eq!(record.space, 2);
        assert_eq!(record.text, text.trim());
        assert_eq!(record.page, Some(clip));
        assert!(note(&model, &[], &text, None, true).is_err_and(|e| e.contains("posição")));
    }

    #[test]
    fn panel_removal_requires_the_same_space_and_an_existing_bookmark() {
        let model = Model::new(false);
        let facts = |owner: u32, index: u64, count: u64| Facts {
            kind: crate::model::op::REMOVE_FAVORITE,
            owner,
            index,
            count,
            ..Default::default()
        };
        // A bookmark of another space is refused by name; a missing one has
        // owner 0, which is never a space.
        assert!(plan(&model.session, facts(2, 0, 3), &[]).is_err());
        assert!(plan(&model.session, facts(0, 0, 0), &[]).is_err());
        // Beyond the list the host counted: refused before touching storage.
        assert!(plan(&model.session, facts(1, 3, 3), &[]).is_err());
        let (ok, _) = plan(&model.session, facts(1, 1, 3), &[]).unwrap();
        assert_eq!(ok.accepted, 1);
    }

    #[test]
    fn bookmark_mask_accepts_only_same_space_and_url() {
        let model = Model::new(false);
        let key = (model.session.space, "https://local.invalid/".to_owned());
        let mut links = [1, 2, 1, 1].map(|space| Link {
            space,
            title: String::new(),
            url: key.1.clone(),
            scroll: 0,
            seconds: None,
            video: None,
        });
        links[2].url.push_str("outra");
        let indices: Vec<_> = favorite_indices(&links, &key).collect();
        assert_eq!(indices, [0, 3]);
        let input = Facts {
            kind: 19,
            source: key.0,
            count: indices.len() as u64,
            ..Default::default()
        };
        let (remove, _) = plan(&model.session, input, &[]).unwrap();
        assert_eq!(remove.edit, REMOVE);
        let mut add = Facts {
            owner: 2,
            live: 1,
            ready: 1,
            count: 0,
            ..input
        };
        assert!(plan(&model.session, add, &[]).is_err());
        add.owner = key.0;
        let (capture, _) = plan(&model.session, add, &[]).unwrap();
        assert_eq!(capture.edit, CAPTURE);
        add.ready = 0;
        let (snapshot, _) = plan(&model.session, add, &[]).unwrap();
        assert_eq!(snapshot.edit, APPEND);
    }
}
