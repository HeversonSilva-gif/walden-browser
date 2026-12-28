//! Sole FFI boundary. Commands, selection, workspace state and PiP budget live in Blood.
use url::Url;

#[allow(non_camel_case_types, dead_code)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/blood.rs"));
}
pub type Tab = ffi::walden_Tab;
pub type Session = ffi::walden_Session;
pub type Layout = ffi::walden_Layout;
pub type Id = u32;

pub const SPACES: [&str; 3] = ["Pessoal", "Trabalho", "Estudos"];

pub fn frame_period(count: u32, floating: bool, focused: bool) -> std::time::Duration {
    // SAFETY: the scheduler only accepts and returns plain integers.
    let ms = checked(unsafe { ffi::walden_frame_period(count, floating.into(), focused.into()) });
    std::time::Duration::from_millis(ms.into())
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
}

pub fn update_delay(now: u64, last: u64) -> u64 {
    // SAFETY: no pointers or persistent state cross the DLL boundary.
    checked(unsafe { ffi::walden_update_delay(now, last) })
}

pub fn should_draw(active: bool, main_hidden: bool, floating: bool, video_hidden: bool) -> bool {
    // SAFETY: these flags and the result are scalar integers.
    checked(unsafe {
        ffi::walden_should_draw(
            active.into(),
            main_hidden.into(),
            floating.into(),
            video_hidden.into(),
        )
    }) == 1
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    New,
    Close(Id),
    Select(Id),
    Space(u32),
    Cycle(bool),
    Expand(bool),
    Panel(Panel),
    Focus,
    Present,
    Detach(Id),
    Return(Id),
    Sleep(Id),
    Grant(Id),
    Consume(Id),
    Revoke(Id),
}

impl Action {
    fn command(self) -> (u32, u32) {
        match self {
            Self::New => (1, 0),
            Self::Close(id) => (2, id),
            Self::Select(id) => (3, id),
            Self::Space(n) => (4, n),
            Self::Cycle(back) => (5, back.into()),
            Self::Expand(yes) => (6, yes.into()),
            Self::Panel(which) => (7, which as u32),
            Self::Focus => (8, 0),
            Self::Present => (9, 0),
            Self::Detach(id) => (10, id),
            Self::Return(id) => (11, id),
            Self::Sleep(id) => (12, id),
            Self::Grant(id) => (13, id),
            Self::Consume(id) => (14, id),
            Self::Revoke(id) => (15, id),
        }
    }
}

pub struct Model {
    pub session: Session,
    pub tabs: Vec<Tab>,
}

fn checked<T>(value: T) -> T {
    // SAFETY: no argument or retained buffer. Read the trap on this same thread.
    let trap = unsafe { ffi::blood_last_trap_code() };
    assert_eq!(trap, 0, "Falha no núcleo Blood");
    value
}

impl Model {
    pub fn new(expanded: bool) -> Self {
        let mut model = Self {
            session: Session {
                space: 1,
                expanded: expanded.into(),
                ..Default::default()
            },
            tabs: Vec::new(),
        };
        assert!(model.apply(Action::New));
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
    pub fn restore(&mut self, count: usize, selected: usize) -> Option<Vec<Id>> {
        let start = self.tabs.len();
        self.tabs.resize(start.checked_add(count)?, Tab::default());
        // SAFETY: the DLL receives an exclusive session and initialized slots
        // including the tail it fills. Blood checks all indices before writing.
        let ok = checked(unsafe {
            ffi::walden_restore(
                &mut self.session,
                self.tabs.as_mut_ptr(),
                self.tabs.len(),
                start as u64,
                selected as u64,
            )
        }) == 1;
        if !ok {
            self.tabs.truncate(start);
            return None;
        }
        Some(self.tabs[start..].iter().map(|t| t.id).collect())
    }
    pub fn apply(&mut self, action: Action) -> bool {
        let (command, arg) = action.command();
        if matches!(action, Action::New | Action::Space(_)) {
            self.tabs.push(Tab::default());
        }
        // SAFETY: bindings were generated from this DLL's header. The two mutable
        // regions are disjoint, exclusively borrowed and only used during the call.
        let ok = checked(unsafe {
            ffi::walden_step(
                &mut self.session,
                self.tabs.as_mut_ptr(),
                self.tabs.len(),
                command,
                arg,
            )
        }) == 1;
        self.tabs.retain(|tab| tab.id != 0);
        debug_assert!(self.tab(self.active()).is_some());
        ok
    }
    pub fn slots(&self) -> u32 {
        // SAFETY: the slice is live, immutable and its length is in Tab units.
        checked(unsafe { ffi::walden_pip_slots(self.tabs.as_ptr(), self.tabs.len()) })
    }
    pub fn layout(&self, width: f32) -> Layout {
        // SAFETY: session is read-only. Blood returns a plain value.
        checked(unsafe { ffi::walden_layout(&self.session, width as u32) })
    }
}

pub fn web_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn destination(input: &str) -> Option<Url> {
    let value = input.trim();
    let lower = value.to_ascii_lowercase();
    // SAFETY: the buffer belongs to lower for this call.
    let kind = checked(unsafe { ffi::walden_intent(lower.as_ptr(), lower.len()) });
    let url = match kind {
        1 => Url::parse(value).ok()?,
        2 | 3
            if lower == "localhost"
                || lower.starts_with("localhost:")
                || lower.starts_with("127.0.0.1:")
                || lower.starts_with("localhost/") =>
        {
            Url::parse(&format!("http://{value}")).ok()?
        }
        2 => Url::parse(&format!("https://{value}")).ok()?,
        3 => Url::parse_with_params("https://html.duckduckgo.com/html/", &[("q", value)]).ok()?,
        _ => return None,
    };
    web_url(&url).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_input_is_classified_by_blood_then_parsed() {
        assert_eq!(
            destination("example.org/Café").unwrap().as_str(),
            "https://example.org/Caf%C3%A9"
        );
        assert_eq!(
            destination("HTTP://LOCALHOST:9000/").unwrap().scheme(),
            "http"
        );
        assert_eq!(destination("localhost:7934").unwrap().port(), Some(7934));
        assert_eq!(
            destination("nuvens & montanhas")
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
            assert!(destination(s).is_none(), "{s}");
        }
    }
    #[test]
    fn repeated_window_operations_cross_the_real_abi() {
        let mut m = Model::new(false);
        assert_eq!(m.layout(1280.).rail, 44);
        for id in 1..=25 {
            assert!(m.apply(Action::Detach(id)));
            assert!(m.apply(Action::New));
        }
        assert_eq!(m.slots(), 0);
        assert!(!m.apply(Action::Detach(26)));
        assert!(m.apply(Action::Close(24)));
        assert!(m.apply(Action::Detach(26)));
        assert!(!m.apply(Action::Sleep(2)));
        assert!(m.apply(Action::Space(2)));
        assert!(m.apply(Action::Space(1)));
        assert_eq!(m.active(), 26);
    }
    #[test]
    fn blood_restores_a_batch_in_the_current_space() {
        let mut m = Model::new(false);
        m.apply(Action::Space(3));
        assert!(m.restore(2, 2).is_none());
        assert_eq!(m.tabs.len(), 2);
        let ids = m.restore(3, 1).unwrap();
        assert_eq!(ids, [3, 4, 5]);
        assert_eq!(m.active(), 4);
        assert_eq!(m.tab(5).unwrap().space, 3);
        assert_eq!(m.tab(3).unwrap().sleeping, 1);
        assert_eq!(m.tab(4).unwrap().sleeping, 0);
        assert_eq!(m.tab(5).unwrap().sleeping, 1);
    }
}
