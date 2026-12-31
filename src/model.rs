//! Sole FFI boundary. Commands, selection, workspace state and PiP budget live in Blood.
use url::Url;
pub(crate) mod board;
pub(crate) mod busca;
pub(crate) mod cookies;
pub(crate) mod destino_local;
pub(crate) mod document;
pub(crate) mod download;
pub(crate) mod domain;
pub(crate) mod historico;
pub(crate) mod journal;
pub(crate) mod leaving;
pub(crate) mod library;
pub(crate) mod locate;
pub(crate) mod pagina_imagem;
pub(crate) mod permissoes;
pub(crate) mod privado;
pub(crate) mod review;
pub(crate) mod suspension;
pub(crate) mod tiles;
pub(crate) mod timing;
pub(crate) mod updates;
pub(crate) mod visual;

#[allow(non_camel_case_types, dead_code)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/blood.rs"));
}
pub type Tab = ffi::walden_Tab;
pub(crate) type RestoreSet = ffi::walden_RestoreSet;
pub type Session = ffi::walden_Session;
pub(crate) type Effects = ffi::walden_DomainEffects;
pub type Id = u32;
pub(crate) use ffi::walden_LocalEvent as LocalEvent;
pub type Machine = ffi::walden_Machine;
pub type ProcessSample = ffi::walden_ProcessSample;

pub use ffi::{walden_MeterChange as Trend, walden_MeterPoint as Point};

pub fn usage(
    current: &[ProcessSample],
    old: &[ProcessSample],
    now: &Machine,
    before: &Machine,
    elapsed: std::time::Duration,
    partial: bool,
    history: &mut [Point],
) -> (ffi::walden_Usage, Trend) {
    if !gate(
        "usage",
        HOST_ORIGIN,
        true,
        history.len() as u64,
        history.len() as u64,
        0,
        0,
        0,
    ) {
        return (ffi::walden_Usage::default(), Trend::default());
    }
    let mut trend = Trend::default();
    // SAFETY: read-only samples, separate writable history and trend.
    // Counts are in elements. No reference is retained by Blood.
    let instant = checked(unsafe {
        ffi::walden_measure_v3(
            current.as_ptr(),
            current.len(),
            old.as_ptr(),
            old.len(),
            now,
            before,
            elapsed.as_nanos().try_into().unwrap_or(u64::MAX),
            partial.into(),
            history.as_mut_ptr(),
            history.len(),
            &mut trend,
        )
    });
    (instant, trend)
}

pub const SPACES: [&str; 3] = ["Pessoal", "Trabalho", "Estudos"];

pub use ffi::{
    walden_Bounds as Bounds, walden_PendingFrame as PendingFrame, walden_Surface as Surface,
};

pub fn pip_position(work: Bounds, size: (u32, u32), index: u32, peers: &[Bounds]) -> (i32, i32) {
    if !gate(
        "pip_position",
        HOST_ORIGIN,
        true,
        peers.len() as u64,
        peers.len() as u64,
        0,
        0,
        0,
    ) {
        return (0, 0);
    }
    // SAFETY: the native windows are represented only by their physical bounds.
    let point = checked(unsafe {
        ffi::walden_pip_origin_v1(&work, size.0, size.1, index, peers.as_ptr(), peers.len())
    });
    (point.left, point.top)
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Blood opens some panel IDs directly. Their discriminants are shared with the host."
    )
)]
pub enum Panel {
    None = 0,
    Notes,
    Agent,
    Shield,
    Bookmarks,
    Sessions,
    Spaces,
    Options,
    Resources,
    Search,
    Updates,
    // 11 is the history panel. 12 is the leave panel; 13 is in-page.
    // 14 organizes the persisted per-origin permission decisions.
    Historico = 11,
    Permissoes = 14,
    InPage = 13,
}

pub fn prompt(name: &str, question: &str, excerpt: &str) -> Result<Vec<u8>, &'static str> {
    let total = question.len().saturating_add(excerpt.len()) as u64;
    // The 18,000-byte request cap is the declared limit for both buffers.
    if !gate("prompt", HOST_ORIGIN, true, 18_000, total, 0, 0, 0) {
        return Err("Reduza a pergunta ou o trecho selecionado.");
    }
    // Each control character may require a six-byte JSON escape and its
    // backslash is escaped once more inside the outer message.
    let size = total.min(18_000) as usize;
    let mut bytes = vec![0; size * 7 + 1024];
    // SAFETY: borrowed UTF-8 inputs and a disjoint, initialized output buffer.
    let n = checked(unsafe {
        ffi::walden_local_request(
            name.as_ptr(),
            name.len(),
            question.as_ptr(),
            question.len(),
            excerpt.as_ptr(),
            excerpt.len(),
            bytes.as_mut_ptr(),
            bytes.len(),
        )
    });
    match n {
        0 => Err("Informe o modelo local e uma pergunta."),
        1 => Err("Reduza a pergunta ou o trecho selecionado."),
        2 => Err("A pergunta não coube no pedido local."),
        n if n <= bytes.len() as u64 => {
            bytes.truncate(n as usize);
            Ok(bytes)
        }
        _ => Err("Não foi possível preparar o pedido local."),
    }
}

// Session operations share their IDs with keyboard and panel routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action(pub u32, pub Id);

pub mod op {
    pub const NEW: u32 = 1;
    pub const CLOSE: u32 = 2;
    pub const SELECT: u32 = 3;
    pub const SPACE: u32 = 4;
    pub const EXPAND: u32 = 6;
    pub const PANEL: u32 = 7;
    pub const PRESENT: u32 = 9;
    pub const DETACH: u32 = 10;
    pub const RETURN: u32 = 11;
    pub const SLEEP: u32 = 12;
    pub const CONSUME: u32 = 14;
    pub const REVOKE: u32 = 15;
    pub const RECOVER: u32 = 16;
    pub const FORGET: u32 = 17;
    pub const BOOKMARK: u32 = 19;
    pub const VIDEO: u32 = 20;
    pub const SAVE_NOTE: u32 = 29;
    pub const ZOOM: u32 = 31;
    pub const UPDATE: u32 = 35;
    pub const RESTART: u32 = 37;
    pub const READ: u32 = 38;
    pub const STOP: u32 = 39;
    pub const ASK: u32 = 40;
    pub const SHIELD: u32 = 41;
    pub const SAVE_SESSION: u32 = 42;
    pub const REMOVE_NOTE: u32 = 106;
    pub const REMOVE_SESSION: u32 = 107;
    pub const AUTOMATIC: u32 = 108;
    pub const REMOVE_FAVORITE: u32 = 220;
    // 230..239 is the search engine's range. 230 carries the configured
    // engine id from the Options choices; the decision is walden_busca_v1.
    pub const BUSCA: u32 = 230;
    // 240..249 is the save-page-image range. 240 is the menu command; the
    // permission decision is walden_pagina_imagem_v1.
    pub const SAVE_PAGE_IMAGE: u32 = 240;
    // 250..259 is the download-consent range. There is no user command: the
    // navigation refusal is decided by walden_download_v1 and the host
    // shows the localized warning instead of a blank page.
}

impl Action {
    pub fn panel(kind: Panel) -> Self {
        Self(op::PANEL, kind as u32)
    }
}

pub struct Model {
    pub session: Session,
    pub chat: ffi::walden_Conversation,
    pub recent: [ffi::walden_ClosedTab; 24],
    sheets: [ffi::walden_NoteSheet; 3],
    pub(crate) restore_review: Option<review::Review>,
    pub tabs: Vec<Tab>,
    membership: u64,
    reviews: Vec<ffi::walden_SleepReview>,
    pub batch: ffi::walden_Sweep,
    pub leaving: ffi::walden_Leave,
    pub journal: journal::State,
    pub(crate) journal_dirty: bool,
    // Os ids das abas privadas: estado do host, política do núcleo
    // (core/privado.blood). Nenhum endereço ou título entra aqui.
    pub privado: privado::Private,
    pub find: locate::Find,
    pub timing: timing::Timing,
    pub candidates: Vec<ffi::walden_Candidate>,
    pub players: Vec<ffi::walden_PendingPlayer>,
    epoch: std::time::Instant,
}

fn checked<T>(value: T) -> T {
    // SAFETY: no argument or retained buffer. Read the trap on this same thread.
    let trap = unsafe { ffi::blood_last_trap_code() };
    assert_eq!(trap, 0, "Falha no núcleo Blood");
    value
}

// The host itself, when no page context originates the message. The top bit
// keeps this origin outside the tab id space, which grows from zero.
pub(crate) const HOST_ORIGIN: u32 = 0x8000_0000;
// A message carrying its own timestamp stays valid for one minute of core time.
const MESSAGE_WINDOW_NS: u64 = 60_000_000_000;

// One process-wide monotonic clock, started before the first Model. Every
// Model adopts it as its epoch, so page-context stamps (taken without a
// Model at hand) and host stamps share one base.
static CLOCK_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub(crate) fn clock_ns() -> u64 {
    CLOCK_START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos() as u64
}

// The decision rule lives in Blood (core/validation.blood). Every walden_*_vN
// wrapper gates its call through this rule first: origin, declared size and
// validity window. The host only gathers the facts and logs rejections, so no
// rejection is silent and nothing reaches the core unvalidated.
//
// Size facts come in two shapes: an input payload declares a sender ceiling
// (the 18,000-byte local request, the 8,192-byte address), while a host-owned
// output slice is declared by its own length — the length the core may touch,
// and the core never writes past it.
//
// Duration is an anti-replay rule. Every timed message is stamped with the
// process clock where it is created, and the gate measures that original
// stamp against the delivery clock: a replayed message — one older than the
// window or ahead of it — is rejected, and the Blood tests exercise both
// cases. The core keeps receiving the delivery stamp, re-applied only after
// the gate.
fn gate(
    kind: &'static str,
    origin: u32,
    known: bool,
    declared: u64,
    actual: u64,
    sent_ns: u64,
    now_ns: u64,
    window_ns: u64,
) -> bool {
    // SAFETY: plain numbers only. No buffer or reference crosses this call.
    let verdict = checked(unsafe {
        ffi::walden_validate_v1(
            origin,
            known.into(),
            declared,
            actual,
            sent_ns,
            now_ns,
            window_ns,
        )
    });
    if verdict.ok == 0 {
        log_rejection(kind, origin, verdict.reason);
    }
    verdict.ok != 0
}

fn log_rejection(kind: &'static str, origin: u32, reason: u32) {
    let motive = match reason {
        1 => "origem vazia",
        2 => "origem desconhecida",
        3 => "tamanho acima do limite declarado",
        4 => "mensagem fora da janela de validade",
        _ => "motivo não informado pelo núcleo",
    };
    eprintln!("walden: mensagem rejeitada tipo={kind} origem={origin} motivo={motive}");
}

impl Model {
    pub fn place(&self, main_hidden: bool, content: Bounds, surfaces: &mut [Surface]) -> u32 {
        if !gate(
            "place",
            HOST_ORIGIN,
            true,
            surfaces.len() as u64,
            surfaces.len() as u64,
            0,
            0,
            0,
        ) {
            return 0;
        }
        // SAFETY: the host owns every row in this non-aliasing batch.
        checked(unsafe {
            ffi::walden_place_surfaces_v2(
                &self.session,
                main_hidden.into(),
                &content,
                surfaces.as_mut_ptr(),
                surfaces.len(),
            )
        })
    }

    pub(crate) fn clock(&self) -> u64 {
        self.epoch.elapsed().as_nanos() as u64
    }

    pub(crate) fn assist(&mut self, mut event: LocalEvent) -> ffi::walden_LocalEffects {
        // The page context that emitted the event must be a live tab. The
        // event carries the clock of its origin, and the gate measures that
        // stamp against the delivery clock; the delivery stamp reaches the
        // core, re-applied after validation.
        let now_ns = self.clock();
        let known = self.tab(event.id).is_some();
        if !gate(
            "assist",
            event.id,
            known,
            0,
            0,
            event.now_ns,
            now_ns,
            MESSAGE_WINDOW_NS,
        ) {
            return ffi::walden_LocalEffects::default();
        }
        event.now_ns = now_ns;
        // SAFETY: the session, tab slice and local conversation are disjoint.
        // The event is a value snapshot with no borrowed text or handles.
        checked(unsafe {
            ffi::walden_assist_v3(
                &mut self.session,
                self.tabs.as_mut_ptr(),
                self.tabs.len(),
                &mut self.chat,
                &event,
            )
        })
    }

    pub fn deadline(
        &mut self,
        now: std::time::Instant,
        ui: Option<std::time::Instant>,
        update: Option<std::time::Instant>,
        saving: Option<(std::time::Instant, u32)>,
        frames: &mut [PendingFrame],
    ) -> ffi::walden_WakePlan {
        let delay = |at: Option<std::time::Instant>| {
            at.and_then(|t| t.saturating_duration_since(now).as_nanos().try_into().ok())
                .unwrap_or(u64::MAX)
        };
        let clock = ffi::walden_Deadlines {
            ui_ns: delay(ui),
            measuring: self.timing.active.is_some().into(),
            changed: std::mem::take(&mut self.journal_dirty).into(),
            locate_ns: self.find.state.until_ns,
            update_ns: delay(update),
            save_age_ns: saving.map_or(u64::MAX, |(start, _)| {
                now.saturating_duration_since(start).as_nanos() as u64
            }),
            save_space: saving.map_or(0, |(_, space)| space),
            now_ns: self.clock(),
        };
        // The wake plan is host scheduling: the injected clock is the message
        // itself, computed now, so there is no origin stamp to age and the
        // gate declares no timed window.
        if !gate(
            "deadline",
            HOST_ORIGIN,
            true,
            frames.len() as u64,
            frames.len() as u64,
            0,
            0,
            0,
        ) {
            return ffi::walden_WakePlan::default();
        }
        // SAFETY: the mutable pending queue is distinct from the tab snapshot.
        let plan = checked(unsafe {
            ffi::walden_deadline_v14(
                &self.session,
                self.tabs.as_ptr(),
                self.tabs.len(),
                &clock,
                frames.as_mut_ptr(),
                frames.len(),
                self.reviews.as_mut_ptr(),
                self.reviews.len(),
                &mut self.chat,
                self.players.as_mut_ptr(),
                self.players.len(),
                &mut self.batch,
                &self.leaving,
                &mut self.journal,
            )
        });
        if self.batch.phase == 0 {
            self.candidates.clear();
        }
        self.reviews.retain(|hold| hold.id != 0);
        plan
    }

    pub fn new(expanded: bool) -> Self {
        let mut model = Self {
            session: Session {
                space: 1,
                expanded: expanded.into(),
                ..Default::default()
            },
            tabs: Vec::new(),
            membership: 0,
            restore_review: None,
            epoch: *CLOCK_START.get_or_init(std::time::Instant::now),
            chat: Default::default(),
            recent: Default::default(),
            sheets: Default::default(),
            reviews: Vec::new(),
            batch: Default::default(),
            leaving: Default::default(),
            journal: Default::default(),
            journal_dirty: false,
            privado: Default::default(),
            find: Default::default(),
            timing: Default::default(),
            candidates: Vec::new(),
            players: Vec::new(),
        };
        assert!(model.apply(Action(op::NEW, 0)));
        model
    }
    pub fn active(&self) -> Id {
        self.session.active
    }
    pub fn tab(&self, id: Id) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }
    pub fn current(&self) -> impl DoubleEndedIterator<Item = &Tab> {
        self.tabs
            .iter()
            .filter(|tab| tab.space == self.session.space)
    }
    pub fn show(&self, panel: Panel) -> bool {
        self.session.panel == panel as u32
    }
    pub(crate) fn restore(
        &mut self,
        batch: RestoreSet,
        owners: impl ExactSizeIterator<Item = u32>,
    ) -> Option<std::ops::RangeInclusive<Id>> {
        if !gate(
            "restore",
            HOST_ORIGIN,
            true,
            owners.len() as u64,
            owners.len() as u64,
            0,
            0,
            0,
        ) {
            return None;
        }
        let start = self.tabs.len();
        let previous = self.session.last_id;
        self.tabs.try_reserve(owners.len()).ok()?;
        self.tabs.extend(owners.map(|space| Tab {
            space,
            ..Default::default()
        }));
        // SAFETY: the initialized tail belongs only to this call. The
        // library verifies every owner and rejects before its first write.
        let ok = checked(unsafe {
            ffi::walden_restore_v5(
                &mut self.session,
                self.tabs.as_mut_ptr(),
                self.tabs.len(),
                start as u64,
                &batch,
            )
        }) == 1;
        if !ok {
            self.tabs.truncate(start);
            return None;
        }
        self.restore_review = None;
        self.stop_scan();
        self.reviews.clear();
        // The ABI issues consecutive IDs even when pinned rows were inserted earlier.
        self.journal_dirty = true;
        Some(previous + 1..=self.session.last_id)
    }
    pub fn apply(&mut self, action: Action) -> bool {
        self.dispatch(
            action,
            domain::ActionFacts {
                model_only: 1,
                ..Default::default()
            },
        )
        .accepted
            == 1
    }

    pub fn dispatch(&mut self, action: Action, mut facts: domain::ActionFacts) -> Effects {
        let Action(command, arg) = action;
        (facts.command, facts.arg) = (command, arg);
        facts.find_owner = self.find.state.owner;
        // Commands are host/UI originated and carry no buffer or timestamp.
        if !gate("dispatch", HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
            return Effects::default();
        }
        let reserve = matches!(command, op::NEW | op::SPACE | op::RECOVER);
        if reserve {
            self.tabs.push(Tab::default());
        }
        // SAFETY: session, tabs, recovery, review and player records
        // are disjoint. The call borrows the input only until it returns.
        let effects = checked(unsafe {
            ffi::walden_dispatch_v9(
                &mut self.session,
                self.tabs.as_mut_ptr(),
                self.tabs.len(),
                self.recent.as_mut_ptr(),
                self.recent.len(),
                self.reviews.as_mut_ptr(),
                self.reviews.len(),
                self.players.as_mut_ptr(),
                self.players.len(),
                &facts,
            )
        });
        if reserve || command == op::CLOSE {
            self.tabs.retain(|tab| tab.id != 0);
        }
        self.membership = self.membership.wrapping_add(u64::from(effects.reindex));
        if effects.clear_restore != 0 {
            self.restore_review = None;
        }
        if effects.clear_reviews != 0 {
            self.reviews.clear();
        } else if effects.retired != 0 {
            self.reviews.retain(|r| r.id != 0);
        }
        if effects.stop_scan != 0 && self.batch.phase != 0 {
            self.stop_scan();
        }
        self.journal_dirty |= effects.checkpoint != 0;
        debug_assert!(self.tab(self.active()).is_some());
        effects
    }
}

pub const RECURSO_MIDIA: u32 = 1;
pub const RECURSO_PAGINA: u32 = 2;

/// O canal de E/S em nome do processo de conteúdo é decidido pela regra
/// Blood `walden_clip_range_v2` (core/ranges.blood): só recursos embutidos
/// são servidos, na faixa permitida — nunca um acesso livre do conteúdo.
pub fn clip_decision(kind: u32, header: &str, size: usize) -> ffi::walden_ClipDecision {
    // The range header carries no declared limit of its own; the core still
    // validates every parsed interval against the document size.
    if !gate(
        "clip_decision",
        HOST_ORIGIN,
        true,
        header.len() as u64,
        header.len() as u64,
        0,
        0,
        0,
    ) {
        return ffi::walden_ClipDecision::default();
    }
    // SAFETY: a faixa emprestada não é retida; a saída é um valor por cópia.
    checked(unsafe { ffi::walden_clip_range_v2(kind, header.as_ptr(), header.len(), size as u64) })
}

pub fn web_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn destination(input: &str, engine: u32) -> Result<Url, String> {
    let value = input.trim();
    // The 8192-byte input limit is declared by the output buffer below.
    if !gate(
        "destination",
        HOST_ORIGIN,
        true,
        8192,
        value.len() as u64,
        0,
        0,
        0,
    ) {
        return Err("O endereço passa do limite de 8192 bytes.");
    }
    // Up to 8192 input bytes plus the scheme, IPv6 brackets and diagnostic.
    let mut out = [0u8; 8192 + 128];
    // SAFETY: the borrowed UTF-8 input and initialized output are disjoint.
    // Neither pointer outlives this call.
    let plan = checked(unsafe {
        ffi::walden_intent_v2(value.as_ptr(), value.len(), out.as_mut_ptr(), out.len())
    });
    let (target, reason) = out
        .get(..plan.bytes as usize)
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .and_then(|text| text.split_at_checked(plan.target as usize))
        .filter(|(_, reason)| !reason.is_empty())
        .ok_or("Não foi possível validar o endereço.")?;
    let parsed = match plan.kind {
        1 | 2 | 4 => Url::parse(target),
        3 => Url::parse_with_params(
            busca::template(busca::decide(engine).engine),
            &[("q", value)],
        ),
        _ => return Err(reason.into()),
    };
    parsed.ok().filter(web_url).ok_or_else(|| reason.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_input_is_classified_by_blood_then_parsed() {
        assert_eq!(
            destination("example.org/Café", 0).unwrap().as_str(),
            "https://example.org/Caf%C3%A9"
        );
        assert_eq!(
            destination("HTTP://LOCALHOST:9000/", 0).unwrap().scheme(),
            "http"
        );
        assert_eq!(destination("localhost:7934", 0).unwrap().port(), Some(7934));
        assert_eq!(
            destination("nuvens & montanhas", 0)
                .unwrap()
                .query_pairs()
                .next()
                .unwrap()
                .1,
            "nuvens & montanhas"
        );
        for s in [
            "",
            "about:config",
            "file:///private",
            "javascript:void(0)",
            "data:text/html,hi",
            "https://name:password@example.org",
        ] {
            assert!(destination(s, 0).is_err(), "{s}");
        }
    }

    #[test]
    fn the_configured_engine_changes_only_search_destinations() {
        // Migração: o id 0 é o padrão dos perfis escritos antes do campo.
        // O mecanismo escolhido muda o destino da busca (kind 3) e não
        // afeta endereços (kinds 1/2/4); um id desconhecido mantém o
        // padrão com omissão audível (falha fechada de walden_busca_v1).
        assert_eq!(
            destination("nuvens & montanhas", 0).unwrap().host_str(),
            Some("html.duckduckgo.com")
        );
        assert_eq!(
            destination("nuvens & montanhas", 1).unwrap().host_str(),
            Some("html.duckduckgo.com")
        );
        assert_eq!(
            destination("nuvens & montanhas", 2).unwrap().host_str(),
            Some("lite.duckduckgo.com")
        );
        assert_eq!(
            destination("nuvens & montanhas", 9).unwrap().host_str(),
            Some("html.duckduckgo.com")
        );
        for engine in [0, 1, 2, 9] {
            assert_eq!(
                destination("example.org/Café", engine).unwrap().as_str(),
                "https://example.org/Caf%C3%A9",
                "{engine}"
            );
            assert_eq!(
                destination("localhost:7934", engine).unwrap().port(),
                Some(7934),
                "{engine}"
            );
        }
    }

    #[test]
    fn address_parser_preserves_the_authority_and_encodes_the_path() {
        for (entry, expected) in [
            (
                "  bücher.example/um%20café  ",
                "https://xn--bcher-kva.example/um%20caf%C3%A9",
            ),
            (
                "example.test:8443?a=1#fim",
                "https://example.test:8443/?a=1#fim",
            ),
            (
                "localhost:3000?um:dois#fim",
                "http://localhost:3000/?um:dois#fim",
            ),
            ("2001:db8::1/p", "https://[2001:db8::1]/p"),
            ("[::1]:8080#fim", "http://[::1]:8080/#fim"),
            (
                "https://host/ação com espaço",
                "https://host/a%C3%A7%C3%A3o%20com%20espa%C3%A7o",
            ),
        ] {
            assert_eq!(destination(entry, 0).unwrap().as_str(), expected, "{entry}");
        }
    }

    #[test]
    fn address_search_keeps_a_single_query_parameter() {
        let text = "pão + café & ação=1? #fim 25%";
        for engine in [0, 1, 2, 9] {
            let url = destination(text, engine).unwrap();
            assert_eq!(
                url.host_str(),
                Some(if engine == 2 {
                    "lite.duckduckgo.com"
                } else {
                    "html.duckduckgo.com"
                }),
                "{engine}"
            );
            assert_eq!(url.fragment(), None);
            let mut pairs = url.query_pairs();
            let (key, value) = pairs.next().unwrap();
            assert_eq!(key, "q");
            assert_eq!(value, text);
            assert!(pairs.next().is_none(), "{engine}");
        }
    }

    #[test]
    fn address_errors_never_fall_back_to_search_or_echo_the_input() {
        for (entry, hint) in [
            ("https://nome:segredo@example.test", "senha"),
            ("host:65536?valor", "65535"),
            ("https://host:0", "65535"),
            ("file:///pasta/rascunho", "arquivos"),
            ("javascript:1", "http://"),
            ("999.0.0.1", "IP"),
            ("[1:2:3]", "IPv6"),
            ("https://invalido%00.test", "site"),
        ] {
            let reason = destination(entry, 0).unwrap_err();
            assert!(reason.contains(hint) && !reason.contains(entry), "{entry}");
        }
        assert!(destination(&"á".repeat(4097), 0).unwrap_err().contains("8192"));
    }

    #[test]
    fn clip_decision_rules_the_intermediated_channel() {
        let media = clip_decision(RECURSO_MIDIA, "bytes=1-", 4);
        assert_eq!((media.serve, media.first, media.length), (1, 1, 3));
        assert_eq!(clip_decision(RECURSO_PAGINA, "", 7).length, 7);
        assert_eq!(clip_decision(0, "bytes=0-1", 9).serve, 0);
        assert_eq!(clip_decision(RECURSO_MIDIA, "bytes=11-12", 7).length, 0);
        assert_eq!(clip_decision(RECURSO_MIDIA, "bytes=5-3", 7).length, 0);
    }

    #[test]
    fn failed_open_keeps_the_active_id_used_by_the_address_guard() {
        let mut model = Model::new(false);
        let active = model.active();
        model.session.last_id = u32::MAX;
        let effects = model.dispatch(Action(op::NEW, 0), Default::default());
        assert_eq!(effects.accepted, 0);
        assert_eq!(model.active(), active);
        assert_eq!(model.tabs.len(), 1);
    }

    // A marca da aba privada precede a criação: o host prevê o id que o
    // núcleo vai emitir (o próximo da sequência, last_id + 1) e o marca
    // antes do NEW, então qualquer efeito colateral da criação já a vê
    // como privada. Este teste prende a invariante da previsão — se o
    // núcleo mudar a atribuição de ids, a marca antecipada quebra aqui.
    #[test]
    fn a_tab_marked_before_creation_is_private_from_the_first_effect() {
        let mut model = Model::new(false);
        let marked = model.session.last_id + 1;
        model.privado.mark(marked);
        assert!(model.privado.is(marked));
        assert!(model.apply(Action(op::NEW, 0)));
        assert_eq!(model.active(), marked);
        assert!(model.privado.is(model.active()));
    }

    #[test]
    fn closing_and_restoring_neighbours_in_every_order_preserves_the_rail() {
        let orders = [
            [2, 3, 4],
            [2, 4, 3],
            [3, 2, 4],
            [3, 4, 2],
            [4, 2, 3],
            [4, 3, 2],
        ];
        for close in orders {
            for open in orders {
                let mut m = Model::new(false);
                for _ in 0..4 {
                    assert!(m.apply(Action(op::NEW, 0)));
                }
                assert!(m.apply(Action(op::SPACE, 2)));
                let other = m.tabs.pop().unwrap();
                m.tabs.insert(2, other);
                assert!(m.apply(Action(op::SPACE, 1)));
                let mut wanted = vec![1, 2, 3, 4, 5];
                for id in close {
                    assert_eq!(
                        m.dispatch(
                            Action(op::CLOSE, id),
                            domain::ActionFacts {
                                has_link: 1,
                                ..Default::default()
                            }
                        )
                        .remember,
                        id
                    );
                }
                for id in open {
                    assert!(m.apply(Action::panel(Panel::Sessions)));
                    assert_eq!(
                        m.dispatch(Action(op::RECOVER, id), Default::default())
                            .restored,
                        id
                    );
                    wanted[id as usize - 1] = m.active();
                }
                assert_eq!(
                    m.current().map(|t| t.id).collect::<Vec<_>>(),
                    wanted,
                    "{close:?} {open:?}"
                );
                assert_eq!(m.tab(other.id).unwrap().selected, 1);
            }
        }
    }

    #[test]
    fn session_v3_layout_and_suspend_actions_match_the_dll() {
        assert_eq!(size_of::<Tab>(), 7 * size_of::<u32>());
        assert_eq!(size_of::<Session>(), 8 * size_of::<u32>());
        let mut model = Model::new(false);
        assert!(model.apply(Action(op::NEW, 0)));
        assert_eq!(model.tab(1).unwrap().suspendable, 1);
        assert_eq!(model.tab(2).unwrap().suspendable, 0);
        assert!(model.apply(Action(op::SLEEP, 1)));
        assert!(!model.apply(Action(op::SLEEP, 1)));
        assert_eq!(model.tab(1).unwrap().suspendable, 0);
        assert!(model.apply(Action(op::SELECT, 1)));
        assert_eq!(model.tab(2).unwrap().suspendable, 1);
    }

    #[test]
    fn repeated_window_operations_cross_the_real_abi() {
        let mut m = Model::new(false);
        let mut view = visual::View::default();
        view.update(
            &m,
            visual::Input {
                width: 1280.,
                height: 810.,
                ..Default::default()
            },
            0,
            |tab| visual::TabInput {
                id: tab.id,
                ..Default::default()
            },
        );
        assert_eq!(view.plan.shell.rail, 44);
        for id in 1..=25 {
            assert!(m.apply(Action(op::DETACH, id)));
            assert!(m.apply(Action(op::NEW, 0)));
        }
        assert_eq!(m.tabs.iter().filter(|t| t.floating == 1).count(), 25);
        assert!(!m.apply(Action(op::DETACH, 26)));
        assert!(m.apply(Action(op::CLOSE, 24)));
        assert!(m.apply(Action(op::DETACH, 26)));
        assert!(!m.apply(Action(op::SLEEP, 2)));
        assert!(m.apply(Action(op::SPACE, 2)));
        assert!(m.apply(Action(op::SPACE, 1)));
        assert_eq!(m.active(), 26);
    }
    #[test]
    fn blood_restores_a_batch_in_the_current_space() {
        let mut m = Model::new(false);
        m.apply(Action(op::SPACE, 3));
        let mut batch = RestoreSet {
            space: 3,
            selected: 2,
            pinned: 0,
        };
        assert!(m.restore(batch, [3, 3].into_iter()).is_none());
        assert_eq!(m.tabs.len(), 2);
        batch.selected = 1;
        assert!(m.restore(batch, [3, 3, 2].into_iter()).is_none());
        assert_eq!(m.tabs.len(), 2);
        let ids = m.restore(batch, [3, 3, 3].into_iter()).unwrap();
        assert!(ids.eq([3, 4, 5]));
        assert_eq!(m.active(), 4);
        assert_eq!(m.tab(5).unwrap().space, 3);
        assert_eq!(m.tab(3).unwrap().sleeping, 1);
        assert_eq!(m.tab(4).unwrap().sleeping, 0);
        assert_eq!(m.tab(5).unwrap().sleeping, 1);
    }

    #[test]
    fn invalid_messages_are_rejected_before_the_core_and_logged() {
        assert!(!gate("teste", 0, true, 0, 0, 0, 0, 0));
        assert!(!gate("teste", HOST_ORIGIN, false, 0, 0, 0, 0, 0));
        assert!(!gate("teste", HOST_ORIGIN, true, 10, 11, 0, 0, 0));
        assert!(!gate(
            "teste",
            HOST_ORIGIN,
            true,
            0,
            0,
            0,
            MESSAGE_WINDOW_NS + 1,
            MESSAGE_WINDOW_NS
        ));
        assert!(!gate("teste", HOST_ORIGIN, true, 0, 0, 5, 4, 0));
        assert!(gate("teste", HOST_ORIGIN, true, 10, 10, 0, 0, 0));
        // An event from a tab that does not exist is a silent no-op without
        // the gate, and a logged rejection with it.
        let mut model = Model::new(false);
        let effects = model.assist(LocalEvent {
            id: 99,
            ..Default::default()
        });
        assert_eq!(
            effects.read + effects.preview + effects.submit + effects.show + effects.clear,
            0
        );
    }
}
