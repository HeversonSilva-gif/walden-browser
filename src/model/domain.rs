//! Typed, call-scoped adapters for the Browser policies. All unsafe calls use
//! bindgen's definitions from the same DLL. No reference outlives its call.
pub(crate) use super::ffi::{
    walden_DomainAction as ActionFacts, walden_DomainActivation as Activation,
    walden_DomainCapture as CaptureFacts, walden_DomainContext as Context,
    walden_DomainKey as KeyFacts, walden_DomainMenu as MenuFacts, walden_DomainReply as Reply,
    walden_DomainSave as Save, walden_DomainSessionRow as SessionRow,
    walden_DomainWindow as WindowFacts, walden_PlayerEvent as PlayerEvent,
};
use super::{Model, Session, checked, ffi};

// SAFETY for the adapters below: every record is an initialized repr(C) value.
// Shared borrows remain immutable. Slices use element counts, not byte sizes.
// Output buffers and pending captures are exclusively borrowed. checked reads the
// thread-local trap code immediately, before any other entry into the DLL.
pub(crate) fn activate(model: &Model, view: Activation) -> ffi::walden_DomainPlacement {
    if !super::gate("activate", super::HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return ffi::walden_DomainPlacement::default();
    }
    checked(unsafe {
        ffi::walden_domain_activate_v4(&model.session, model.tabs.as_ptr(), model.tabs.len(), &view)
    })
}

pub(crate) fn zoom(current: f32, direction: u32) -> f32 {
    if !super::gate("zoom", super::HOST_ORIGIN, true, 0, 0, 0, 0, 0) {
        return current;
    }
    checked(unsafe { ffi::walden_domain_zoom_v2(current, direction) })
}

// Only IDs interpreted by the native host. Page actions are resolved by Blood.
pub const PIP: u32 = 1;

pub(crate) fn menu(model: &Model, facts: MenuFacts) -> Vec<(u32, String)> {
    let mut rows = [ffi::walden_BoardRow::default(); 10];
    let mut bytes = [0u8; 384];
    if !super::gate(
        "menu",
        super::HOST_ORIGIN,
        true,
        bytes.len() as u64,
        bytes.len() as u64,
        0,
        0,
        0,
    ) {
        return Vec::new();
    }
    // SAFETY: no references are retained. Validate the complete reply before
    // passing any command to the native menu.
    let head = checked(unsafe {
        ffi::walden_menu_v5(
            &model.session,
            model.tabs.as_ptr(),
            model.tabs.len(),
            model.recent.as_ptr(),
            model.recent.len(),
            &facts,
            rows.as_mut_ptr(),
            rows.len(),
            bytes.as_mut_ptr(),
            bytes.len(),
        )
    });
    let parse = || {
        let body = std::str::from_utf8(bytes.get(..head.bytes as usize)?).ok()?;
        rows.get(..head.rows as usize)?
            .iter()
            .map(|row| {
                let start = row.label.start as usize;
                let name = body.get(start..start + row.label.size as usize)?;
                let allowed = if facts.tab_menu == 0 {
                    // 240 saves the page as an image (walden_pagina_imagem_v1).
                    matches!(row.action, 1..=6 | 9 | 10 | 240)
                } else {
                    matches!(row.action, 2 | 12 | 20 | 28 | 51..=57 | 59)
                };
                (allowed && !name.is_empty() && !name.contains('\0'))
                    .then(|| (row.action, name.to_owned()))
            })
            .collect::<Option<Vec<_>>>()
    };
    parse().unwrap_or_default()
}

impl Model {
    pub fn player_event(&mut self, mut event: PlayerEvent) -> ffi::walden_PlayerPlan {
        // The player reply belongs to a live tab. The event carries the clock
        // of its origin, and the gate measures that stamp against the
        // delivery clock; the delivery stamp reaches the core, re-applied
        // after validation.
        let now_ns = self.clock();
        let known = self.tab(event.reply.id).is_some();
        if !super::gate(
            "player",
            event.reply.id,
            known,
            0,
            0,
            event.now_ns,
            now_ns,
            super::MESSAGE_WINDOW_NS,
        ) {
            return ffi::walden_PlayerPlan::default();
        }
        if event.kind == 2 && event.menu.chosen == PIP {
            self.players.push(Default::default());
        }
        event.now_ns = now_ns;
        // SAFETY: initialized disjoint tab and request storage. The native
        // window and renderer stay in the host and only IDs cross the ABI.
        let result = checked(unsafe {
            ffi::walden_player_v3(
                &mut self.session,
                self.tabs.as_mut_ptr(),
                self.tabs.len(),
                self.players.as_mut_ptr(),
                self.players.len(),
                &event,
            )
        });
        self.players.retain(|p| p.id != 0);
        result
    }
}

pub(crate) type WindowPlan = ffi::walden_DomainRoute;

pub(crate) fn window(state: &Session, facts: WindowFacts, name: &[u8]) -> WindowPlan {
    if !super::gate(
        "window",
        super::HOST_ORIGIN,
        true,
        name.len() as u64,
        name.len() as u64,
        0,
        0,
        0,
    ) {
        return WindowPlan::default();
    }
    checked(unsafe { ffi::walden_window_input_v2(state, &facts, name.as_ptr(), name.len()) })
}

pub(crate) fn capture(
    state: &Session,
    reply: Reply,
    facts: CaptureFacts,
    plan: &mut Save,
    rows: &mut [SessionRow],
    known: bool,
) -> ffi::walden_DomainCaptured {
    if !super::gate("capture", reply.id, known, 0, 0, 0, 0, 0) {
        return ffi::walden_DomainCaptured::default();
    }
    checked(unsafe {
        ffi::walden_domain_capture_v10(state, &reply, &facts, plan, rows.as_mut_ptr(), rows.len())
    })
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Panel, op};
    use super::*;

    #[test]
    fn model_commands_and_panel_ids_reach_the_real_domain_abi() {
        let mut model = Model::new(false);
        let action = Action::panel(Panel::Bookmarks);
        let effects = model.dispatch(action, ActionFacts::default());
        assert_eq!(effects.accepted, 1);
        assert_eq!((effects.edit_panel, effects.editor.target), (1, 4));
        let key = KeyFacts {
            shift: 1,
            shift_only: 1,
            ..Default::default()
        };
        let binding = window(
            &model.session,
            WindowFacts {
                target: if key.floating != 0 { 2 } else { 1 },
                event: 11,
                key,
                ..Default::default()
            },
            b"Escape",
        )
        .binding;
        let Action(command, arg) = Action::panel(Panel::Resources);
        assert_eq!((binding.code, binding.arg), (command, arg));

        assert!(model.apply(Action(op::NEW, 0)));
        let placement = activate(
            &model,
            Activation {
                height: 265.0,
                kind: crate::model::timing::SWITCH,
                ..Default::default()
            },
        );
        assert_eq!((placement.rail_start, placement.reload), (1, 1));
    }

    #[test]
    fn session_replies_keep_the_full_serial_and_document_generation() {
        let model = Model::new(false);
        let state = &model.session;
        let id = state.active;
        let mut rows = [SessionRow {
            id,
            live: 1,
            space: state.space,
            ..Default::default()
        }];
        use crate::model::library::{Facts, plan};
        let request = Facts {
            kind: 42,
            serial: 1u64 << 32,
            empty: 1,
            ..Default::default()
        };
        let (result, name) = plan(state, request, &rows).unwrap();
        let serial = result.save.serial;
        let remaining = result.save.pending;
        assert_eq!((serial, remaining), (1u64 << 32, 1));
        assert_eq!(name, "Sessão 1");
        let reply = Reply {
            id,
            live: 1,
            generation: 1u64 << 32,
            ..Default::default()
        };
        let mut pending = result.save;
        let facts = CaptureFacts {
            kind: 4,
            serial,
            source_space: state.space,
            ..Default::default()
        };
        let late = capture(
            state,
            reply,
            CaptureFacts { serial: 0, ..facts },
            &mut pending,
            &mut rows,
        );
        assert_eq!(
            (
                late.commit,
                late.update_position,
                rows[0].live,
                pending.pending
            ),
            (0, 0, 1, 1)
        );
        let applied = capture(state, reply, facts, &mut pending, &mut rows);
        assert_eq!(
            (
                applied.commit,
                applied.update_position,
                pending.pending,
                rows[0].live
            ),
            (1, 0, 0, 0)
        );
        let twice = capture(state, reply, facts, &mut pending, &mut rows);
        assert_eq!((twice.commit, twice.update_position), (0, 0));
    }
}
