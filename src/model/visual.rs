//! Borrowed, synchronous interface to the Blood visual planner.
//! Scene data contains geometry, flags, IDs and UI copy. No page or editor text.
use super::Session;
use super::{checked, ffi};

pub type Input = ffi::walden_VisualInput;
pub type Editor = ffi::walden_Editor;
impl Editor {
    const fn request(target: u32) -> Self {
        Self {
            target,
            address: (target == 1) as u32,
        }
    }
    pub const ADDRESS: Self = Self::request(1);
    pub const HOME: Self = Self::request(2);
    pub const NOTE: Self = Self::request(3);
    pub const SEARCH: Self = Self::request(4);
}
pub type Bounds = ffi::walden_VisualRect;
pub type Node = ffi::walden_VisualNode;
pub type Route = ffi::walden_VisualRoute;
pub type TabInput = ffi::walden_VisualTab;
pub type Style = ffi::walden_VisualStyle;
pub type Theme = ffi::walden_VisualNevoa;
pub type Columns = ffi::walden_VisualColumns;
pub type Gesture = ffi::walden_VisualGesture;
pub type KeyPress = ffi::walden_VisualKey;
pub type Decision = ffi::walden_VisualDecision;

#[derive(Default)]
pub struct View {
    previous: Option<(Session, Input)>,
    slots: Vec<u64>,
    membership: u64,
    index: ffi::walden_VisualRailIndex,
    pub plan: ffi::walden_VisualPlan,
    pub scene: Scene,
    #[cfg(test)]
    pub(crate) plans: usize,
    #[cfg(test)]
    pub(crate) scans: usize,
}

impl View {
    pub fn update(
        &mut self,
        model: &super::Model,
        input: Input,
        focused: u32,
        row: impl Fn(&super::Tab) -> TabInput,
    ) -> usize {
        let state = &model.session;
        let tabs = &model.tabs;
        self.slots.resize(tabs.len(), 0);
        if self.membership != model.membership {
            self.index = Default::default();
            self.membership = model.membership;
        }
        let layout = Input {
            first: 0,
            wheel: 0.,
            pointer_x: 0.,
            pointer_y: 0.,
            ..input
        };
        let changed = self.previous.replace((*state, layout)) != Some((*state, layout));
        let first = self.plan.rail.first;
        let mut key = input;
        if !super::gate(
            "visual_plan",
            super::HOST_ORIGIN,
            true,
            tabs.len() as u64,
            tabs.len() as u64,
            0,
            0,
            0,
        ) {
            return input.first as usize;
        }
        // SAFETY: the immutable state, previous index and tab array are
        // separate from the initialized slots, geometry and normalized input.
        self.index = checked(unsafe {
            ffi::walden_visual_plan_v4(
                state,
                tabs.as_ptr(),
                tabs.len(),
                self.slots.as_mut_ptr(),
                self.slots.len(),
                &self.index,
                &mut self.plan,
                &mut key,
                focused,
                changed.into(),
            )
        });
        #[cfg(test)]
        {
            self.scans += self.index.indexed as usize;
            self.plans += self.index.layout as usize;
        }
        let hit = self.index.hit;
        let rail = &self.plan.rail;
        if self.index.layout != 0 || rail.first != first {
            self.scene.batch = Default::default();
        }
        let start = rail.first as usize;
        self.scene.prepare(state, &key, &self.plan, |n| {
            let tab = &tabs[self.slots[start + n] as usize];
            TabInput {
                hovered: (hit.hovered == n as u64 + 1).into(),
                focused: (hit.focused == tab.id).into(),
                ..row(tab)
            }
        });
        if self.plan.shell.rail != 0 {
            start
        } else {
            input.first as usize
        }
    }

    pub fn tab_id(&self, model: &super::Model, ordinal: u64) -> Option<u32> {
        let slots = self.slots.get(..self.index.count as usize)?;
        let slot = *slots.get(ordinal.checked_sub(1)? as usize)?;
        let tab = model.tabs.get(slot as usize)?;
        (tab.space == model.session.space).then_some(tab.id)
    }
}

pub fn nevoa() -> &'static ffi::walden_VisualNevoa {
    static THEME: std::sync::OnceLock<Theme> = std::sync::OnceLock::new();
    THEME.get_or_init(|| {
        // A getter with no message: the gate still rules every entry.
        if !super::gate("nevoa", super::HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
            return Theme::default();
        }
        // SAFETY: this immutable theme is returned by value with no pointers.
        checked(unsafe { ffi::walden_visual_nevoa() })
    })
}

#[derive(Default)]
pub struct Scene {
    pub batch: ffi::walden_VisualBatch,
    tabs: Vec<TabInput>,
    nodes: Vec<Node>,
    text: Vec<u8>,
    #[cfg(test)]
    pub(crate) builds: usize,
    #[cfg(test)]
    pub(crate) interactions: usize,
}

impl Scene {
    pub fn prepare(
        &mut self,
        state: &Session,
        input: &Input,
        plan: &ffi::walden_VisualPlan,
        row: impl Fn(usize) -> TabInput,
    ) {
        // Visit only the page in view. A title or favicon texture can be replaced
        // without changing the display list that references it by tab ID.
        let count = plan.rail.visible as usize;
        let mut changed = self.batch.ok == 0 || self.tabs.len() != count;
        self.tabs.resize(count, TabInput::default());
        for (n, prior) in self.tabs.iter_mut().enumerate() {
            let row = row(n);
            if *prior != row {
                *prior = row;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        if !super::gate("scene", super::HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
            return;
        }
        // More tabs can come into view after the first paint. Keep enough
        // space for a full page, including changes of ordinal and hover.
        self.nodes
            .resize(self.nodes.len().max(64 + 8 * count), Node::default());
        self.text.resize(self.text.len().max(1024 + 32 * count), 0);
        self.batch = Default::default();
        for _ in 0..2 {
            #[cfg(test)]
            {
                self.builds += 1;
            }
            // SAFETY: disjoint, initialized slices. All lengths are element counts.
            // A size query writes nothing. The second call has the required space.
            let batch = checked(unsafe {
                ffi::walden_visual_scene_v7(
                    state,
                    input,
                    plan,
                    self.tabs.as_ptr(),
                    self.tabs.len(),
                    self.nodes.as_mut_ptr(),
                    self.nodes.len(),
                    self.text.as_mut_ptr(),
                    self.text.len(),
                )
            });
            if batch.rail_end > batch.toolbar_end || batch.toolbar_end > batch.count {
                return;
            }
            if batch.ok != 0 {
                if batch.count <= self.nodes.len() as u64 && batch.bytes <= self.text.len() as u64 {
                    self.batch = batch;
                }
                return;
            }
            // The native frame is fixed plus a bounded number of controls
            // and UTF-8 labels per visible tab, including presentation mode.
            if batch.count == 0
                || batch.count > 128 + 16 * count as u64
                || batch.bytes > 8192 + 128 * count as u64
            {
                return;
            }
            self.nodes
                .resize(self.nodes.len().max(batch.count as usize), Node::default());
            self.text
                .resize(self.text.len().max(batch.bytes as usize), 0);
        }
    }

    pub fn nodes(&self, range: std::ops::Range<u64>) -> &[Node] {
        self.nodes
            .get(range.start as usize..range.end as usize)
            .unwrap_or_default()
    }

    // Only the events of this pass reference positions in the borrowed list.
    pub fn interact(
        &mut self,
        plan: &ffi::walden_VisualPlan,
        owner: u64,
        events: &[Gesture],
    ) -> Decision {
        #[cfg(test)]
        {
            self.interactions += 1;
        }
        let nodes = self.nodes(0..self.batch.count);
        if !super::gate(
            "interact",
            super::HOST_ORIGIN,
            true,
            events.len() as u64,
            events.len() as u64,
            0,
            0,
            0,
        ) {
            return Decision::default();
        }
        // SAFETY: both slices and the matching plan are immutable during this call.
        checked(unsafe {
            ffi::walden_visual_interact_v4(
                nodes.as_ptr(),
                nodes.len(),
                plan,
                owner,
                events.as_ptr(),
                events.len(),
            )
        })
    }

    pub fn text(&self, span: ffi::walden_VisualText) -> &str {
        if span.start == span.end {
            return "";
        }
        let bytes = &self.text[..self.batch.bytes as usize];
        bytes
            .get(span.start as usize..span.end as usize)
            .and_then(|s| std::str::from_utf8(s).ok())
            .unwrap_or_default()
    }
}

pub type Target = ffi::walden_VisualTarget;
