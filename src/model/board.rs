//! The static portion of the visible panel is rebuilt only when its inputs
//! change. Dynamic text and list items are read from the owner while painting.
use super::{Model, Session, checked, ffi, visual};
use crate::store::{Link, Note, Profile};
use ffi::walden_BoardEntry as Entry;
pub use ffi::{
    walden_BoardRow as Row, walden_BoardState as State, walden_BoardTask as Task,
    walden_PanelFont as Font, walden_Usage as Usage, walden_VisualBrush as Brush,
};
use std::{rc::Rc, sync::OnceLock};

#[derive(Default)]
pub struct Theme {
    pub look: ffi::walden_PanelLook,
    pub headings: [Font; 4],
    pub meters: [ffi::walden_PanelPair; 4],
    pub fields: [ffi::walden_WidgetField; 3],
    pub buttons: [ffi::walden_WidgetButton; 5],
    labels: String,
}

pub fn theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| {
        if !super::gate("panel_look", super::HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
            return Theme::default();
        }
        let mut t = Theme::default();
        let mut text = [0; 96];
        // SAFETY: the initialized destinations are disjoint and borrowed only here.
        t.look = checked(unsafe {
            ffi::walden_panel_look_v3(
                t.headings.as_mut_ptr(),
                t.headings.len(),
                t.meters.as_mut_ptr(),
                t.meters.len(),
                t.fields.as_mut_ptr(),
                t.fields.len(),
                t.buttons.as_mut_ptr(),
                t.buttons.len(),
                text.as_mut_ptr(),
                text.len(),
            )
        });
        assert_ne!(t.look.words, 0);
        t.labels = std::str::from_utf8(&text[..t.look.words as usize])
            .unwrap()
            .into();
        t
    })
}

fn span(text: &str, r: ffi::walden_BoardText) -> &str {
    let start = r.start as usize;
    text.get(start..start + r.size as usize).unwrap_or_default()
}

impl Theme {
    pub fn label(&self, button: &ffi::walden_WidgetButton) -> &str {
        span(&self.labels, button.label)
    }
}

pub fn route(
    state: &Session,
    row: &Row,
    slot: u32,
    pending: &mut Option<visual::Target>,
) -> visual::Route {
    let mut target = pending.unwrap_or_default();
    if !super::gate("route", super::HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return visual::Route::default();
    }
    // SAFETY: a private, initialized target is the only writable record.
    let route = checked(unsafe { ffi::walden_panel_route_v4(state, row, slot, &mut target) });
    *pending = (target.panel != 0).then_some(target);
    route
}

pub type Viewport = ffi::walden_PanelViewport;
pub type ListPlan = ffi::walden_PanelList;

impl ListPlan {
    pub fn positions<'a>(&'a self, rows: &'a [Row]) -> impl Iterator<Item = (usize, f32)> + 'a {
        [self.previous, self.head, self.tail, self.next]
            .into_iter()
            .flat_map(move |part| {
                (part.first..part.end).map(move |i| {
                    (
                        i as usize,
                        i as f32 * self.stride + rows[i as usize].offset + part.shift,
                    )
                })
            })
    }
}

pub fn note_page(note: &Note) -> Option<&Link> {
    note.page.as_ref().filter(|p| p.space == note.space)
}

pub struct Document {
    pub head: ffi::walden_BoardHeader,
    pub rows: Vec<Row>,
    windows: std::cell::RefCell<std::collections::HashMap<usize, (Viewport, ListPlan)>>,
    text: String,
}

fn loan<T: Default + Clone>(buffer: &mut Vec<T>, size: usize) -> Option<()> {
    buffer.try_reserve(size.saturating_sub(buffer.len())).ok()?;
    buffer.resize(size, T::default());
    Some(())
}

impl Document {
    fn reclaim(old: Option<Rc<Self>>) -> (Vec<Row>, Vec<u8>) {
        old.and_then(|doc| Rc::try_unwrap(doc).ok())
            .map(|doc| (doc.rows, doc.text.into_bytes()))
            .unwrap_or_default()
    }

    pub(super) fn unpack(
        head: ffi::walden_BoardHeader,
        mut rows: Vec<Row>,
        mut text: Vec<u8>,
    ) -> Option<Rc<Self>> {
        if head.bytes == 0 || head.rows as usize > rows.len() || head.bytes as usize > text.len() {
            return None;
        }
        rows.truncate(head.rows as usize);
        text.truncate(head.bytes as usize);
        Some(Rc::new(Self {
            head,
            rows,
            windows: Default::default(),
            text: String::from_utf8(text).ok()?,
        }))
    }

    // Cache one plan per immutable block, including a single mixed-height
    // block for the entire global search. No per-row layout in the host.
    pub fn list_plan(
        &self,
        start: usize,
        rows: &[Row],
        mut view: Viewport,
        read_key: impl FnOnce(&ListPlan, &mut Viewport),
    ) -> ListPlan {
        let mut windows = self.windows.borrow_mut();
        let previous = windows.get(&start).copied();
        let layout = Viewport { key: 0, ..view };
        if let Some((old, plan)) = previous {
            // Reuse Blood's extent during a scroll past the whole block.
            // Tab alone can register the nearest off-screen focus stop.
            if view.key == 0
                && old.pending == view.pending
                && old.gap == view.gap
                && old.button == view.button
                && (view.bottom <= 0. || view.top >= plan.extent)
            {
                return ListPlan {
                    extent: plan.extent,
                    ..Default::default()
                };
            }
            read_key(&plan, &mut view);
            if view.key == 0 && old == view {
                return plan;
            }
        }
        if !super::gate(
            "list",
            super::HOST_ORIGIN,
            true,
            rows.len() as u64,
            rows.len() as u64,
            0,
            0,
            0,
        ) {
            return ListPlan::default();
        }
        // SAFETY: a single read-only slice of the current document. All
        // geometry and navigation results are returned by value.
        let plan = checked(unsafe { ffi::walden_panel_list_v3(&view, rows.as_ptr(), rows.len()) });
        // An in-window key changes focus only. Keep the idle layout so
        // releasing the key neither repeats the gesture nor calls Blood.
        let local = plan.focus > plan.head.first && plan.focus <= plan.tail.end;
        if view.key != 1 && !(local && previous.is_some_and(|(old, _)| old == layout)) {
            windows.insert(start, (view, plan));
        }
        plan
    }

    pub fn text(&self, r: ffi::walden_BoardText) -> &str {
        span(&self.text, r)
    }
}

// The profile has no revision counter. Compare borrowed text with the previous
// snapshot so an in-place edit of the same length cannot leave a stale hit.
// No hashing, string construction or DLL call is needed on an unchanged frame.
type Span = ffi::walden_BoardText;
type SearchField = ffi::walden_SearchField;
type SearchPlan = ffi::walden_SearchPlan;
type SearchClause = ffi::walden_SearchClause;

const URL: u32 = 0;
const TITLE: u32 = 1;
const BODY: u32 = 2;
const URL_TITLE: u32 = 3;
const SITE: u32 = 3;
const EXACT_SITE: u32 = 4;

pub(super) const MAX_ITEMS: usize = 262_144;
const MAX_FIELDS: usize = 1_048_576;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_QUERY: usize = 2048;
const MAX_PREPARED: usize = 8192;
const MAX_PARTS: usize = 24;

#[derive(Default)]
struct SearchCache {
    scope: Option<(u32, u32, u32, u32)>,
    query: String,
    too_long: bool,
    prepared: Option<String>,
    clauses: [SearchClause; MAX_PARTS],
    plan: SearchPlan,
    overflow: bool,
    items: Vec<Entry>,
    fields: Vec<SearchField>,
    source: String,
    document: Option<Rc<Document>>,
}

// Blood handles tokenization, ASCII, Portuguese accents and relevance. Keep
// the standard library's Unicode conversion for other alphabets, once per
// changed field. Most fields share one span for comparison and search.
fn unicode_lower(text: &str) -> Option<String> {
    (!text.is_ascii()
        && text
            .chars()
            .any(|c| !c.is_ascii() && c.to_lowercase().next() != Some(c)))
    .then(|| text.to_lowercase())
}

// Apply the same URL host parser to the requested name, without accepting
// a scheme, user information, port or path as part of a site filter.
fn search_host(raw: &str) -> Option<String> {
    if raw.contains(['/', '\\', '@', '?', '#', '%']) || raw.chars().any(char::is_whitespace) {
        return None;
    }
    let mut host = url::Host::parse(raw).ok()?.to_string();
    if host.ends_with('.') {
        host.pop();
    }
    if host.is_empty() || host.split('.').any(str::is_empty) {
        return None;
    }
    Some(host)
}

impl SearchCache {
    fn prepare(&mut self, state: &Session, query: &str) -> Option<bool> {
        let scope = (state.panel, state.space, state.focus, state.presentation);
        let too_long = query.len() > MAX_QUERY;
        let changed_scope = self.scope != Some(scope);
        if !changed_scope && too_long == self.too_long && (too_long || query == self.query) {
            return Some(false);
        }
        let input = if too_long { "" } else { query };
        let mut prepared = unicode_lower(input);
        // Only the length of an oversized query is used. Keep it borrowed.
        let raw = prepared.as_deref().unwrap_or(query).as_bytes();
        // One byte beyond the upper bound is enough to reject oversized
        // input. Blood checks the length before interpreting UTF-8.
        let raw = &raw[..raw.len().min(MAX_QUERY + 1)];
        // Blood keeps the user-visible diagnostic for an oversized query; the
        // gate only carries the declared buffer limit.
        if !super::gate(
            "search_plan",
            super::HOST_ORIGIN,
            true,
            raw.len() as u64,
            raw.len() as u64,
            0,
            0,
            0,
        ) {
            return None;
        }
        // SAFETY: the session and UTF-8 query are disjoint from the fixed
        // clause array, which stays initialized across calls.
        let mut plan = checked(unsafe {
            ffi::walden_search_plan_v4(
                state,
                raw.as_ptr(),
                raw.len(),
                self.clauses.as_mut_ptr(),
                self.clauses.len(),
            )
        });
        // A denied scope returns before touching clauses or the cached frame.
        if plan.space == 0 {
            return None;
        }
        self.scope = Some(scope);
        self.too_long = too_long;
        input.clone_into(&mut self.query);
        if plan.count as usize > MAX_PARTS {
            plan.error = 1;
        } else if plan.error == 0 && plan.hosts != 0 {
            for clause in &mut self.clauses[..plan.count as usize] {
                if !matches!(clause.field, SITE | EXACT_SITE) {
                    continue;
                }
                let start = clause.value.start as usize;
                let end = start + clause.value.size as usize;
                let raw = prepared.as_deref().unwrap_or(input).get(start..end);
                let Some(host) = raw.and_then(search_host) else {
                    plan.error = 4;
                    break;
                };
                if Some(host.as_str()) == raw {
                    continue;
                }
                let arena = prepared.get_or_insert_with(|| input.to_owned());
                if host.len() > MAX_PREPARED - arena.len() {
                    plan.error = 1;
                    break;
                }
                clause.value = Span {
                    start: arena.len() as u32,
                    size: host.len() as u32,
                };
                arena.push_str(&host);
            }
        }
        let changed_fields = self.plan.hosts != plan.hosts || self.plan.urls != plan.urls;
        if changed_scope || changed_fields || plan.error != 0 {
            self.truncate(0);
        }
        self.prepared = prepared.filter(|_| plan.count != 0 && plan.error == 0);
        self.plan = plan;
        Some(true)
    }

    fn truncate(&mut self, n: usize) {
        self.fields.truncate(n);
        self.source
            .truncate(self.fields.last().map_or(0, SearchField::end));
    }

    fn append(&mut self, text: &str) -> Option<u32> {
        if text.len() > MAX_BYTES - self.source.len() {
            return None;
        }
        self.source.push_str(text);
        Some(text.len() as u32)
    }

    fn encode(&mut self, value: &str, role: u32) -> Option<SearchField> {
        let mut field = SearchField {
            field: role,
            start: self.source.len() as u32,
            size: self.append(value)?,
            ..Default::default()
        };
        if (role != URL || self.plan.urls != 0)
            && let Some(lower) = unicode_lower(value)
        {
            field.lower = self.append(&lower)?;
        }
        if self.plan.hosts != 0
            && matches!(role, URL | URL_TITLE)
            && let Ok(url) = url::Url::parse(value)
            && let Some(host) = url.host_str()
        {
            let host = host.strip_suffix('.').unwrap_or(host);
            if !host.split('.').any(str::is_empty) {
                field.host = self.append(host)?;
            }
        }
        Some(field)
    }
}

impl SearchField {
    // Constructed locally, bounded by the size of the native UTF-8 arena.
    fn end(&self) -> usize {
        (self.start + self.size + self.lower + self.host) as usize
    }
}

struct Snapshot<'a> {
    cache: &'a mut SearchCache,
    items: usize,
    fields: usize,
    changed: bool,
}

impl Snapshot<'_> {
    fn field(&mut self, value: &str, role: u32) -> Option<()> {
        if value.is_empty() {
            return Some(());
        }
        let i = self.fields;
        if i == MAX_FIELDS {
            return None;
        }
        let data = &mut self.cache;
        if let Some(old) = data.fields.get(i).copied() {
            let start = old.start as usize;
            if old.field == role && data.source.get(start..start + old.size as usize) == Some(value)
            {
                self.fields += 1;
                return Some(());
            }
            // Keep the unchanged prefix. Rebuild into the same allocation
            // instead of copying up to 32 MiB to rebase later fields.
            data.truncate(i);
        }
        let field = data.encode(value, role)?;
        data.fields.push(field);
        self.changed = true;
        self.fields += 1;
        Some(())
    }

    fn page(&mut self, title: &str, url: &str) -> Option<()> {
        let addresses = self.cache.plan.addresses != 0;
        let titles = self.cache.plan.titles != 0;
        let shared = titles && addresses && title == url;
        if titles && !shared {
            self.field(title, TITLE)?;
        }
        if addresses {
            self.field(url, if shared { URL_TITLE } else { URL })?;
        }
        Some(())
    }

    fn item(&mut self, mut item: Entry) -> Option<()> {
        let i = self.items;
        if i == self.cache.plan.item_limit as usize {
            return None;
        }
        item.space = self.cache.plan.space;
        item.end = self.fields as u32;
        self.items += 1;
        match self.cache.items.get_mut(i) {
            Some(old) if *old == item => return Some(()),
            Some(old) => *old = item,
            None => self.cache.items.push(item),
        }
        self.changed = true;
        Some(())
    }

    fn collect<'a>(
        &mut self,
        tabs: impl Iterator<Item = (u32, &'a str, &'a str)>,
        profile: &Profile,
        recent: &[ffi::walden_ClosedTab],
        history: &[crate::store::historico::Entry],
        permissions: &[crate::store::PermissionRule],
    ) -> Option<()> {
        let plan = self.cache.plan;
        let space = plan.space;
        if plan.error != 0 {
            return Some(());
        }
        if plan.notes != 0 {
            for (i, note) in profile
                .notes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.space == space)
            {
                let page = note_page(note);
                if plan.bodies != 0 {
                    self.field(&note.text, BODY)?
                }
                if let Some(p) = page {
                    self.page(&p.title, &p.url)?
                }
                self.item(Entry {
                    kind: 1,
                    index: i.try_into().ok()?,
                    linked: page.is_some().into(),
                    seconds: seconds(page.and_then(|p| p.seconds)),
                    ..Default::default()
                })?;
            }
        }
        if plan.favorites != 0 {
            for (i, link) in profile
                .favorites
                .iter()
                .enumerate()
                .filter(|(_, p)| p.space == space)
            {
                self.page(&link.title, &link.url)?;
                self.item(Entry {
                    kind: 4,
                    index: i.try_into().ok()?,
                    ..Default::default()
                })?;
            }
        }
        if plan.recent != 0 {
            for t in recent
                .iter()
                .take_while(|t| t.id != 0)
                .filter(|t| t.space == space)
            {
                self.item(Entry {
                    kind: 11,
                    index: t.id,
                    ..Default::default()
                })?;
            }
        }
        if plan.sessions != 0 {
            for (i, saved) in profile
                .sessions
                .iter()
                .enumerate()
                .filter(|(_, s)| s.space == space)
            {
                // Filtering includes metadata-only queries. The plain list
                // still needs the original index to delete a mixed record.
                if plan.filtering != 0 && saved.pages.iter().any(|p| p.space != space) {
                    continue;
                }
                if plan.titles != 0 {
                    self.field(&saved.label, TITLE)?
                }
                if plan.pages != 0 {
                    for page in &saved.pages {
                        self.page(&page.title, &page.url)?;
                    }
                }
                self.item(Entry {
                    kind: 5,
                    index: i.try_into().ok()?,
                    pages: saved.pages.len().try_into().ok()?,
                    selected: saved.selected.try_into().unwrap_or(u32::MAX),
                    pinned: saved.pinned.try_into().unwrap_or(u32::MAX),
                    ..Default::default()
                })?;
            }
        }
        if plan.history != 0 {
            // History rows get their text from the host at paint time, like
            // notes and saved sessions; Blood never needs the label bytes.
            for (i, _) in history
                .iter()
                .enumerate()
                .filter(|(_, visit)| visit.space == space)
            {
                self.item(Entry {
                    kind: 12,
                    index: i.try_into().ok()?,
                    ..Default::default()
                })?;
            }
        }
        if plan.permissions != 0 {
            // Permission decisions are global per origin, not per space:
            // every decision row reaches the list in every space, and the
            // origin bytes stay host-side like every other label.
            for (i, _) in profile.permissions.iter().enumerate() {
                self.item(Entry {
                    kind: 13,
                    index: i.try_into().ok()?,
                    ..Default::default()
                })?;
            }
        }
        if plan.tabs != 0 {
            for (id, title, url) in tabs {
                self.page(title, url)?;
                self.item(Entry {
                    kind: 9,
                    index: id,
                    ..Default::default()
                })?;
            }
        }
        Some(())
    }

    fn finish(self, overflow: bool) -> bool {
        let cache = self.cache;
        let changed = self.changed
            || self.items != cache.items.len()
            || self.fields != cache.fields.len()
            || overflow != cache.overflow;
        cache.items.truncate(self.items);
        cache.truncate(self.fields);
        cache.overflow = overflow;
        changed
    }
}

#[derive(Default)]
pub struct Cache {
    search: SearchCache,
    key: Option<(State, String, String, Rc<Document>)>,
    tasks: Vec<Task>,
    reviews: Vec<ffi::walden_SleepReview>,
    candidates: Vec<ffi::walden_Candidate>,
    changed: bool,
    pub baseline: ffi::walden_Measurement,
}

impl Cache {
    // Only native facts participate in the cache key. Risk and choice are
    // outputs written into these same slots when the document is published.
    pub fn resources(&mut self, model: &Model, page: impl Fn(u32) -> (u32, u32)) {
        self.changed |= self.tasks.len() != model.tabs.len();
        self.tasks.resize(model.tabs.len(), Task::default());
        for (slot, &tab) in self.tasks.iter_mut().zip(&model.tabs) {
            let (site, away) = page(tab.id);
            self.changed |= slot.tab != tab || (slot.site, slot.away) != (site, away);
            (slot.tab, slot.site, slot.away) = (tab, site, away);
        }
        if self.reviews != model.reviews || self.candidates != model.candidates {
            self.changed = true;
            self.reviews.clone_from(&model.reviews);
            self.candidates.clone_from(&model.candidates);
        }
    }

    pub(crate) fn release(&mut self) {
        // The user's comparison baseline outlives the panel.
        *self = Self {
            baseline: self.baseline,
            ..Default::default()
        };
    }

    pub fn mark_reading(&mut self, keep: bool) {
        self.baseline = self
            .key
            .as_ref()
            .filter(|(k, ..)| keep && k.panel == 8)
            .map(|(k, ..)| k.trend.latest)
            .unwrap_or_default();
    }

    pub fn document(&mut self, state: State, kind: &str, next: &str) -> Option<Rc<Document>> {
        if let Some((key, old, version, doc)) = &self.key
            && *key == state
            && old == kind
            && version == next
            && !self.changed
        {
            return Some(doc.clone());
        }
        if state.panel != 8 {
            self.tasks.clear();
            self.reviews.clear();
            self.candidates.clear();
        }
        let version = crate::updates::VERSION;
        let (mut rows, mut text) = Document::reclaim(self.key.take().map(|(.., d)| d));
        let mut size = (rows.capacity().max(48), text.capacity().max(2048));
        for _ in 0..2 {
            loan(&mut rows, size.0)?;
            loan(&mut text, size.1)?;
            if !super::gate(
                "board",
                super::HOST_ORIGIN,
                true,
                text.len() as u64,
                text.len() as u64,
                0,
                0,
                0,
            ) {
                return None;
            }
            // SAFETY: Task slots and both outputs are initialized and disjoint. A short loan
            // returns exact sizes; validate them before the single retry.
            let result = checked(unsafe {
                ffi::walden_board_v18(
                    &state,
                    version.as_ptr(),
                    version.len(),
                    kind.as_ptr(),
                    kind.len(),
                    next.as_ptr(),
                    next.len(),
                    self.tasks.as_mut_ptr(),
                    self.tasks.len(),
                    self.reviews.as_ptr(),
                    self.reviews.len(),
                    self.candidates.as_ptr(),
                    self.candidates.len(),
                    rows.as_mut_ptr(),
                    rows.len(),
                    text.as_mut_ptr(),
                    text.len(),
                )
            });
            if result.head.bytes != 0 {
                let doc = Document::unpack(result.head, rows, text)?;
                self.changed = false;
                self.key = Some((state, kind.into(), next.into(), doc.clone()));
                return Some(doc);
            }
            if result.needed_rows > 64 * 1024 * 1024 / size_of::<Row>() as u64
                || result.needed_bytes > MAX_BYTES as u64
                || (result.needed_rows <= rows.len() as u64
                    && result.needed_bytes <= text.len() as u64)
            {
                return None;
            }
            size = (result.needed_rows as usize, result.needed_bytes as usize);
        }
        None
    }

    fn catalog<'a>(
        &mut self,
        state: &Session,
        query: &str,
        tabs: impl Iterator<Item = (u32, &'a str, &'a str)>,
        profile: &Profile,
        recent: &[ffi::walden_ClosedTab],
        history: &[crate::store::historico::Entry],
        permissions: &[crate::store::PermissionRule],
    ) -> Option<Rc<Document>> {
        let query = if matches!(state.panel, 4 | 9) {
            query.trim()
        } else {
            ""
        };
        let cache = &mut self.search;
        let changed = cache.prepare(state, query)?;
        let mut snapshot = Snapshot {
            cache,
            changed,
            items: 0,
            fields: 0,
        };
        let overflow = snapshot
            .collect(tabs, profile, recent, history, permissions)
            .is_none();
        let changed = snapshot.finish(overflow);
        if !changed && let Some(document) = &cache.document {
            return Some(document.clone());
        }
        let mut plan = cache.plan;
        if overflow {
            plan.error = 6;
        }
        // A rejected batch needs only the status. Keep its reusable prefix
        // local and expose no query, field or source bytes to the renderer.
        let visible = |len: usize| if plan.error == 0 { len } else { 0 };
        let size = visible(cache.items.len());
        let (mut rows, mut bytes) = Document::reclaim(cache.document.take());
        let budget =
            |unit: u32, base: u32| size.checked_mul(unit as usize)?.checked_add(base as usize);
        let capacity = budget(plan.item_rows, plan.base_rows)?;
        let arena = budget(plan.item_bytes, plan.base_bytes)?;
        loan(&mut rows, capacity)?;
        loan(&mut bytes, arena)?;
        let query = if plan.count == 0 {
            ""
        } else {
            cache.prepared.as_deref().unwrap_or(&cache.query)
        };
        if !super::gate(
            "catalog",
            super::HOST_ORIGIN,
            true,
            query.len() as u64,
            query.len() as u64,
            0,
            0,
            0,
        ) {
            return None;
        }
        // SAFETY: both immutable UTF-8 arenas, descriptors and initialized,
        // disjoint output buffers live for this single synchronous call.
        let head = checked(unsafe {
            ffi::walden_catalog_v5(
                state,
                &plan,
                query.as_ptr(),
                visible(query.len()),
                cache.clauses.as_ptr(),
                visible(plan.count as usize),
                cache.items.as_ptr(),
                size,
                cache.fields.as_ptr(),
                visible(cache.fields.len()),
                cache.source.as_ptr(),
                visible(cache.source.len()),
                rows.as_mut_ptr(),
                rows.len(),
                bytes.as_mut_ptr(),
                bytes.len(),
            )
        });
        let document = Document::unpack(head, rows, bytes)?;
        cache.document = Some(document.clone());
        Some(document)
    }

    pub fn collection<'a>(
        &mut self,
        model: &Model,
        profile: &Profile,
        query: &str,
        tabs: impl Iterator<Item = (u32, &'a str, &'a str)>,
        history: &[crate::store::historico::Entry],
        permissions: &[crate::store::PermissionRule],
    ) -> Option<Rc<Document>> {
        self.catalog(
            &model.session,
            query,
            tabs,
            profile,
            &model.recent,
            history,
            permissions,
        )
    }
}

pub fn seconds(value: Option<f64>) -> u64 {
    value
        .filter(|s| crate::media::valid_time(*s))
        .map_or(u64::MAX, |s| s as u64)
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use crate::store::{Link, Note, Profile, Research};

    #[test]
    fn resources_retry_one_large_loan_and_reuse_only_unshared_storage() {
        let mut cache = Cache::default();
        let state = State {
            panel: 8,
            space: 1,
            ..Default::default()
        };
        let mut model = Model::new(false);
        model.tabs = (1..=256)
            .map(|id| super::super::Tab {
                id,
                space: 1,
                ..Default::default()
            })
            .collect();
        cache.resources(&model, |_| (1, 0));
        let first = cache.document(state, "", "").unwrap();
        assert_eq!(first.rows.iter().filter(|r| r.widget == 15).count(), 256);
        let old = first.rows.as_ptr();
        assert!(Rc::ptr_eq(&first, &cache.document(state, "", "").unwrap()));
        drop(first);
        cache.resources(&model, |id| (if id == 1 { 2 } else { 1 }, 0));
        let changed = cache.document(state, "", "").unwrap();
        assert_eq!(old, changed.rows.as_ptr());
        model.tabs.clear();
        cache.resources(&model, |_| (1, 0));
        let empty = cache.document(state, "", "").unwrap();
        assert_ne!(changed.rows.as_ptr(), empty.rows.as_ptr());
        assert_eq!(changed.rows.iter().filter(|r| r.widget == 15).count(), 256);
        assert!(!empty.rows.iter().any(|r| r.widget == 15));
        assert!(cache.document(State::default(), "", "").is_none());
    }

    #[test]
    fn review_and_sweep_caches_track_the_right_tab_after_reordering_and_expiry() {
        let mut model = Model::new(false);
        let mut cache = Cache::default();
        let mut state = State {
            panel: 8,
            space: 1,
            ..Default::default()
        };
        for id in [9, 17] {
            model.tabs.push(super::super::Tab {
                id,
                space: 1,
                suspendable: 1,
                ..Default::default()
            });
        }
        model.reviews.push(ffi::walden_SleepReview {
            id: 9,
            risk: 1,
            ticket: 40,
            ..Default::default()
        });
        let held = |cache: &mut Cache, model: &Model| {
            cache.resources(model, |_| (1, 0));
            cache
                .document(state, "", "")
                .unwrap()
                .rows
                .iter()
                .filter(|r| r.widget == 19)
                .map(|r| r.action)
                .collect::<Vec<_>>()
        };
        assert_eq!(held(&mut cache, &model), [9, 9]);
        model.tabs.swap(1, 2);
        assert_eq!(held(&mut cache, &model), [9, 9]);
        model.reviews.clear();
        assert!(held(&mut cache, &model).is_empty());
        state.sweep = 2;
        model
            .candidates
            .resize(model.tabs.len(), Default::default());
        model.candidates[1] = ffi::walden_Candidate {
            id: 17,
            choice: 2,
            ..Default::default()
        };
        cache.resources(&model, |_| (1, 0));
        let sweep = cache.document(state, "", "").unwrap();
        assert!(sweep.rows.iter().any(|r| r.widget == 15 && r.action == 17));
        model.tabs.swap(1, 2);
        cache.resources(&model, |_| (1, 0));
        assert!(
            !cache
                .document(state, "", "")
                .unwrap()
                .rows
                .iter()
                .any(|r| r.widget == 15)
        );
    }

    #[test]
    fn search_reuses_identical_frames_but_checks_equal_length_edits_and_removals() {
        let mut cache = Cache::default();
        let state = Session {
            panel: 9,
            space: 1,
            ..Default::default()
        };
        let mut profile = Profile::default();
        profile.notes.push(Note {
            text: "Outro espaço".into(),
            space: 2,
            page: None,
        });
        profile.notes.push(Note {
            text: "Névoa".into(),
            space: 1,
            page: None,
        });
        let first = cache
            .catalog(&state, "nevoa", std::iter::empty(), &profile, &[])
            .unwrap();
        assert_eq!(cache.search.source, "Névoa");
        assert_eq!(
            (
                first.rows[2].widget,
                first.rows[2].style,
                first.rows[2].action
            ),
            (18, 0, 1)
        );
        let mut hidden = state;
        hidden.presentation = 1;
        assert!(
            cache
                .catalog(&hidden, "nevoa", std::iter::empty(), &profile, &[])
                .is_none()
        );
        let same = cache
            .catalog(&state, " nevoa ", std::iter::empty(), &profile, &[])
            .unwrap();
        assert!(Rc::ptr_eq(&first, &same));

        profile.notes[1].text.replace_range(.., "Pátio");
        let edited = cache
            .catalog(&state, "nevoa", std::iter::empty(), &profile, &[])
            .unwrap();
        assert!(edited.rows.iter().all(|r| r.widget != 18));
        let hit = cache
            .catalog(&state, "patio", std::iter::empty(), &profile, &[])
            .unwrap();
        assert_eq!(hit.rows[2].action, 1);
        profile.notes.truncate(1);
        let removed = cache
            .catalog(&state, "patio", std::iter::empty(), &profile, &[])
            .unwrap();
        assert!(removed.rows.iter().all(|r| r.widget != 18));
        assert!(cache.search.source.is_empty());
    }

    #[test]
    fn only_search_can_restore_a_session_and_only_from_its_own_space() {
        let mut cache = Cache::default();
        let mut state = Session {
            panel: 9,
            space: 1,
            ..Default::default()
        };
        let mut profile = Profile::default();
        let link = Link {
            title: "Радуга".into(),
            url: "https://pagina.invalid/trilha".into(),
            space: 1,
            scroll: 0,
            seconds: None,
            video: None,
        };
        profile.sessions.push(Research {
            pinned: 0,
            label: "Estudos".into(),
            space: 1,
            pages: vec![link],
            selected: 0,
        });
        let hit = cache
            .catalog(&state, "РАДУГА trilha", std::iter::empty(), &profile, &[])
            .unwrap();
        assert_eq!((hit.rows[4].style, hit.rows[4].action), (5, 0));
        profile.sessions[0].pinned = 2;
        let corrupt = cache
            .catalog(&state, "Estudos", std::iter::empty(), &profile, &[])
            .unwrap();
        assert!(corrupt.rows.iter().all(|r| r.widget != 18));
        profile.sessions[0].pinned = 1;
        let valid = cache
            .catalog(&state, "Estudos", std::iter::empty(), &profile, &[])
            .unwrap();
        assert!(valid.rows.iter().any(|r| r.widget == 18 && r.style == 5));
        profile.sessions[0].pages[0].space = 2;
        let mixed = cache
            .catalog(&state, "Estudos", std::iter::empty(), &profile, &[])
            .unwrap();
        assert!(mixed.rows.iter().all(|r| r.widget != 18));
        assert!(cache.search.source.is_empty());
        let metadata = results(&mut cache, &state, "tipo:sessao", &profile);
        assert!(hits(&metadata).is_empty() && cache.search.items.is_empty());

        // A mixed record stays removable by its original profile index.
        let mut foreign = profile.sessions[0].clone();
        foreign.space = 2;
        profile.sessions.insert(0, foreign);
        state.panel = 5;
        let list = results(&mut cache, &state, "site:invalido/", &profile);
        assert_eq!(list.rows.len(), 1);
        assert_eq!((list.rows[0].widget, list.rows[0].action), (17, 1));
        assert!(cache.search.source.is_empty() && cache.search.query.is_empty());
        assert!(Rc::ptr_eq(
            &list,
            &results(&mut cache, &state, "", &profile)
        ));

        state.panel = 4;
        profile.sessions[1].pages[0].space = 1;
        let tabs = [(93, "Estudos", "https://aba.invalid/")];
        let bookmarks = cache
            .catalog(&state, "Estudos", tabs.into_iter(), &profile, &[])
            .unwrap();
        assert_eq!(bookmarks.rows[0].widget, 2);
        assert!(cache.search.source.is_empty());
    }

    fn page(title: &str, url: &str) -> Link {
        Link {
            title: title.into(),
            url: url.into(),
            space: 1,
            scroll: 0,
            seconds: None,
            video: None,
        }
    }

    fn results(cache: &mut Cache, state: &Session, query: &str, profile: &Profile) -> Rc<Document> {
        cache
            .catalog(state, query, std::iter::empty(), profile, &[])
            .unwrap()
    }

    fn hits(doc: &Document) -> Vec<(u32, u32)> {
        doc.rows
            .iter()
            .filter(|r| r.widget == 18)
            .map(|r| (r.style, r.action))
            .collect()
    }

    #[test]
    fn sites_use_url_authority_and_preserve_idna_boundaries() {
        let mut cache = Cache::default();
        let state = Session {
            panel: 4,
            space: 1,
            ..Default::default()
        };
        let mut profile = Profile::default();
        profile.favorites = [
            "https://RIO.invalid.:8443/a",
            "https://a.rio.invalid/",
            "https://falsorio.invalid/",
            "https://rio.invalid.outro.invalid/",
            "https://rio.invalid@outro.invalid/rio.invalid?q=rio.invalid#rio.invalid",
            "file:///rio.invalid/",
            "sem protocolo/rio.invalid",
            "https://café.invalid/",
        ]
        .map(|url| page("Rótulo rio.invalid", url))
        .into();
        let doc = results(&mut cache, &state, "domínio:RIO.invalid", &profile);
        assert_eq!(hits(&doc), [(4, 1), (4, 0)]);
        assert!(!cache.search.source.contains("Rótulo"));
        assert!(
            cache
                .search
                .fields
                .iter()
                .all(|s| s.field == URL && s.lower == 0)
        );
        assert!(Rc::ptr_eq(
            &doc,
            &results(&mut cache, &state, "domínio:RIO.invalid", &profile)
        ));
        assert_eq!(
            hits(&results(&mut cache, &state, "site:=rio.invalid.", &profile)),
            [(4, 0)]
        );
        assert_eq!(
            hits(&results(&mut cache, &state, "site:CAFÉ.invalid", &profile)),
            [(4, 7)]
        );
        assert!(hits(&results(&mut cache, &state, "site:cafe.invalid", &profile)).is_empty());
        for bad in [
            "site:rio.invalid/caminho",
            "site:rio.invalid:80",
            "site:a@rio.invalid",
            "site:rio..invalid",
        ] {
            let doc = results(&mut cache, &state, bad, &profile);
            assert_eq!(doc.rows.len(), 1);
            assert!(doc.text(doc.rows[0].label).contains("só o domínio"));
            assert!(cache.search.source.is_empty());
        }
        let text = results(&mut cache, &state, "rio.invalid", &profile);
        assert_eq!(hits(&text).len(), 8);
        assert!(cache.search.fields.iter().all(|tag| tag.host == 0));
    }

    #[test]
    fn a_video_note_requires_a_valid_time_in_this_space_and_no_note_copy() {
        let mut cache = Cache::default();
        let state = Session {
            panel: 9,
            space: 1,
            ..Default::default()
        };
        let mut profile = Profile::default();
        for seconds in [None, Some(f64::NAN), Some(-1.), Some(0.), Some(4.)] {
            let mut link = page("Filme", "https://rio.invalid/");
            link.seconds = seconds;
            profile.notes.push(Note {
                text: "Trecho único".into(),
                page: Some(link),
                space: 1,
            });
        }
        profile.notes[4].page.as_mut().unwrap().space = 2;
        let doc = results(&mut cache, &state, "tipo:nota tem:vídeo", &profile);
        assert_eq!(hits(&doc), [(1, 3)]);
        assert!(cache.search.source.is_empty() && cache.search.fields.is_empty());
        profile.notes[3].page.as_mut().unwrap().seconds = None;
        let changed = results(&mut cache, &state, "tipo:nota tem:vídeo", &profile);
        assert!(hits(&changed).is_empty());
        assert!(!Rc::ptr_eq(&doc, &changed));
        let body = results(&mut cache, &state, "nota:unico -tem:video", &profile);
        assert_eq!(hits(&body), [(0, 4), (1, 3), (1, 2), (1, 1), (1, 0)]);
        assert!(!cache.search.source.contains("Filme"));
        let linked = results(&mut cache, &state, "nota:unico site:rio.invalid", &profile);
        assert_eq!(hits(&linked), [(1, 3), (1, 2), (1, 1), (1, 0)]);
    }

    #[test]
    fn editing_a_prefix_rebases_cached_utf8_and_host_spans_and_keeps_stable_ids() {
        let mut cache = Cache::default();
        let mut state = Session {
            panel: 9,
            space: 1,
            ..Default::default()
        };
        let mut profile = Profile::default();
        profile.favorites = vec![
            page("Café", "https://a.rio.invalid/"),
            page("CAFÉ 🌱", "https://b.rio.invalid/"),
            page("https://c.rio.invalid/", "https://c.rio.invalid/"),
        ];
        let q = "título:cafe site:rio.invalid";
        let first = results(&mut cache, &state, q, &profile);
        assert_eq!(hits(&first), [(4, 0), (4, 1)]);
        assert_eq!(cache.search.fields.last().unwrap().field, URL_TITLE);
        profile.favorites[0].title = "Um título bem maior".into();
        let edited = results(&mut cache, &state, q, &profile);
        assert_eq!(hits(&edited), [(4, 1)]);
        assert!(Rc::ptr_eq(
            &edited,
            &results(&mut cache, &state, q, &profile)
        ));
        profile.favorites[1].url = "https://b.sol.invalid/".into();
        assert!(hits(&results(&mut cache, &state, q, &profile)).is_empty());
        let id = u32::MAX;
        let tabs = [(id, "CAFÉ", "https://rio.invalid/")];
        let doc = cache
            .catalog(&state, q, tabs.into_iter(), &profile, &[])
            .unwrap();
        assert_eq!(hits(&doc), [(9, id)]);
        assert_eq!(
            (doc.rows[1].widget, doc.rows[1].style, doc.rows[1].action),
            (18, 9, id)
        );
        assert_eq!(doc.rows[1].other.size, 0);
        state.space = 2;
        assert!(hits(&results(&mut cache, &state, q, &profile)).is_empty());
        assert!(cache.search.source.is_empty() && cache.search.fields.is_empty());
    }

    #[test]
    fn search_releases_text_and_rows_on_dismissal_and_preserves_a_reading() {
        let mut ui =
            crate::ui::Interface::new(&egui::Context::default(), crate::store::Storage::open(None));
        let show = super::super::Action::panel(super::super::Panel::Search);
        let mut profile = Profile::default();
        profile
            .favorites
            .push(page("Vento", "https://local.invalid/"));
        ui.board.baseline.group = 84;
        for close in [
            super::super::Action(super::super::op::SELECT, 1),
            super::super::Action(super::super::op::SPACE, 2),
            super::super::Action(super::super::op::PRESENT, 0),
        ] {
            assert_eq!(ui.act(show, true, false).accepted, 1);
            ui.search = "vento".to_owned();
            profile.favorites[0].space = ui.model.session.space;
            let doc = results(&mut ui.board, &ui.model.session, &ui.search, &profile);
            assert_eq!(hits(&doc), [(4, 0)]);
            assert!(ui.board.search.source.capacity() > 0);
            assert_eq!(ui.act(close, true, false).clear_catalog, 1);
            assert!(ui.search.is_empty());
            assert_eq!(ui.board.baseline.group, 84);
            assert!(ui.board.search.document.is_none());
            assert_eq!(ui.board.search.source.capacity(), 0);
            assert_eq!(ui.board.search.fields.capacity(), 0);
            assert_eq!(ui.board.search.items.capacity(), 0);
            assert_eq!(Rc::strong_count(&doc), 1);
        }
    }

    #[test]
    fn long_collections_and_oversized_queries_show_one_message_without_partial_results() {
        let mut cache = Cache::default();
        let state = Session {
            panel: 9,
            space: 1,
            ..Default::default()
        };
        let profile = Profile::default();
        let tabs = (0..=MAX_ITEMS).map(|i| (i as u32 + 1, "Aba", "https://rio.invalid/"));
        let limit = cache
            .catalog(&state, "tipo:aba", tabs, &profile, &[])
            .unwrap();
        assert_eq!(limit.rows.len(), 1);
        assert!(limit.text(limit.rows[0].label).contains("dados demais"));
        assert!(cache.search.source.is_empty());
        for q in ["a ".repeat(MAX_PARTS + 1), "x".repeat(MAX_QUERY + 1)] {
            let doc = results(&mut cache, &state, &q, &profile);
            assert_eq!(doc.rows.len(), 1);
            assert!(doc.text(doc.rows[0].label).contains("24 termos"));
            assert!(Rc::ptr_eq(&doc, &results(&mut cache, &state, &q, &profile)));
        }
        let short = cache
            .catalog(
                &state,
                "tipo:a",
                [(7, "Aba", "")].into_iter(),
                &profile,
                &[],
            )
            .unwrap();
        assert_eq!(hits(&short), [(9, 7)]);
    }
}
