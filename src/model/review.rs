//! Ephemeral review of a single saved record. Only ownership and two flags
//! per page cross the ABI. No title, address or preview request leaves Rust.
use super::{Panel, Session, board, document, ffi};
use crate::store::Research;
use std::{collections::HashSet, rc::Rc};

pub(crate) struct Review {
    pub index: usize,
    pub ticket: u64,
    pub document: Rc<board::Document>,
    source: Research,
    records: usize,
    items: Vec<ffi::walden_ReviewItem>,
    captions: Vec<(String, String)>,
    plan: ffi::walden_ReviewPlan,
}

impl Review {
    pub fn visible(&self, state: &Session) -> bool {
        state.panel == Panel::Sessions as u32
            && state.space == self.source.space
            && state.presentation == 0
            && state.focus == 0
    }

    // The profile has no persistent record id. Check all page fields,
    // including playback state, even if the label and length still match.
    pub fn current(&self, state: &Session, sessions: &[Research]) -> bool {
        self.visible(state)
            && sessions.len() == self.records
            && sessions.get(self.index) == Some(&self.source)
    }

    pub fn caption(&self, index: u32) -> Option<&(String, String)> {
        self.captions
            .get(index.checked_sub(self.plan.first)? as usize)
    }

    pub fn ready(&self) -> bool {
        self.plan.ready == 1
    }

    pub fn selection(&self) -> super::RestoreSet {
        super::RestoreSet {
            space: self.source.space,
            selected: self.plan.selected.into(),
            pinned: self.plan.pinned.into(),
        }
    }

    pub fn count(&self) -> usize {
        self.plan.count as usize
    }

    pub fn marked(&self, i: usize) -> bool {
        self.items.get(i).is_some_and(|p| p.marked == 1)
    }

    pub fn update<'a>(
        previous: Option<Self>,
        state: &Session,
        sessions: &[Research],
        kind: u32,
        arg: u32,
        open: impl Iterator<Item = &'a str>,
    ) -> Option<Self> {
        let (index, source, mut items, first) = if kind == 80 {
            let index = arg as usize;
            let saved = sessions.get(index)?;
            if saved.pages.is_empty() || saved.pages.len() > board::MAX_ITEMS {
                return None;
            }
            let items = saved
                .pages
                .iter()
                .map(|p| ffi::walden_ReviewItem {
                    space: p.space,
                    ..Default::default()
                })
                .collect();
            (index, saved.clone(), items, 0)
        } else {
            let old = previous.filter(|p| p.current(state, sessions))?;
            (old.index, old.source, old.items, old.plan.first)
        };
        // Exact URL membership, including sleeping tabs in this space.
        // Only build the set when the user asks to deselect open pages.
        if kind == 84 {
            let mut urls = HashSet::new();
            for url in open {
                urls.insert(url);
                if urls.len() > board::MAX_ITEMS {
                    return None;
                }
            }
            for (p, item) in source.pages.iter().zip(&mut items) {
                item.opened = urls.contains(p.url.as_str()).into();
            }
        }
        let event = ffi::walden_ReviewEvent {
            kind,
            space: source.space,
            selected: source.selected as u64,
            pinned: source.pinned as u64,
            first,
            index: arg,
        };
        let mut rows = vec![board::Row::default(); 16];
        let mut text = vec![0; 2048];
        if !super::gate(
            "restore_review",
            super::HOST_ORIGIN,
            true,
            items.len() as u64,
            items.len() as u64,
            0,
            0,
            0,
        ) {
            return None;
        }
        // SAFETY: initialized, disjoint metadata and output slices live only
        // for this synchronous call. Reject a trap before consulting the plan.
        let plan = unsafe {
            let result = ffi::walden_restore_review_v3(
                state,
                &event,
                items.as_mut_ptr(),
                items.len(),
                rows.as_mut_ptr(),
                rows.len(),
                text.as_mut_ptr(),
                text.len(),
            );
            if ffi::blood_last_trap_code() != 0 {
                return None;
            }
            result
        };
        let document = board::Document::unpack(plan.head, rows, text)?;
        if plan.first as usize >= items.len()
            || plan.selected >= plan.count.max(1)
            || plan.pinned > plan.count
            || plan.ready > 1
            || (plan.ready != 0 && plan.count == 0)
            || items.iter().any(|p| p.space != state.space || p.marked > 1)
            || items.iter().filter(|p| p.marked == 1).count() != plan.count as usize
        {
            return None;
        }
        // Derive text only for the visible page, once per document. Do not
        // expose credentials, query parameters or fragments in the preview.
        let mut captions = Vec::new();
        for row in document.rows.iter().filter(|row| row.widget == 81) {
            if row.argument != plan.first + captions.len() as u32 {
                return None;
            }
            let page = source.pages.get(row.argument as usize)?;
            let location = match url::Url::parse(&page.url).ok().filter(super::web_url) {
                Some(url) => url[..url::Position::AfterPath]
                    .chars()
                    .take(96)
                    .collect::<String>(),
                None => "Endereço inválido".into(),
            };
            let name = if page.title.is_empty() || page.title == page.url {
                &location
            } else {
                &page.title
            };
            let title = name.chars().filter(|c| !c.is_control()).take(64).collect();
            captions.push((title, location));
        }
        Some(Self {
            index,
            source,
            records: sessions.len(),
            items,
            captions,
            plan,
            document,
            ticket: document::token(),
        })
    }
}
