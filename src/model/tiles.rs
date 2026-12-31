//! One decision per batch, including post-OS checks. The ABI never sees an HWND.
use super::{Session, checked, ffi};
pub use ffi::{walden_TileOrder as Order, walden_TileWindow as Tile};

#[derive(Debug, PartialEq)]
pub enum Plan {
    Arrange,
    Undo,
    Return,
    Rollback,
}

pub fn decide(
    session: &Session,
    order: &Order,
    rows: &mut [Tile],
    other: &[Tile],
) -> Result<Plan, String> {
    let mut text = [0; 128];
    if !super::gate(
        "tiles",
        super::HOST_ORIGIN,
        true,
        rows.len() as u64,
        rows.len() as u64,
        0,
        0,
        0,
    ) {
        return Err("Não foi possível confirmar a posição dos vídeos.".into());
    }
    // SAFETY: disjoint, initialized slices. Only the plan may set target
    // bounds. Native observations and history are always read-only.
    let result = checked(unsafe {
        ffi::walden_tiles_v2(
            session,
            order,
            rows.as_mut_ptr(),
            rows.len(),
            other.as_ptr(),
            other.len(),
            text.as_mut_ptr(),
            text.len(),
        )
    });
    match result.action {
        140 | 141 if result.action == order.code && order.phase < 2 => Ok(Plan::Arrange),
        142 if order.code == 142 && order.phase < 2 => Ok(Plan::Undo),
        143 if order.code == 143 && order.phase == 0 => Ok(Plan::Return),
        144 if order.phase == 1 => Ok(Plan::Rollback),
        _ => Err(text
            .get(..result.bytes as usize)
            .and_then(|s| std::str::from_utf8(s).ok())
            .filter(|s| !s.is_empty())
            .unwrap_or("Não foi possível confirmar a posição dos vídeos.")
            .into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Bounds, Panel, Tab, board};

    fn plan(
        session: &Session,
        code: u32,
        space: u32,
        work: Bounds,
        controls: Bounds,
        rows: &mut [Tile],
        saved: &[Tile],
    ) -> Result<Plan, String> {
        decide(
            session,
            &Order {
                code,
                space,
                work,
                controls,
                ..Default::default()
            },
            rows,
            saved,
        )
    }

    fn player(id: u32, index: u64) -> Tile {
        Tile {
            tab: Tab {
                id,
                space: 1,
                floating: 1,
                selected: (id == 9).into(),
                ..Default::default()
            },
            ticket: 100 + index,
            index,
            dpi: 120,
            frame_w: 20,
            frame_h: 48,
            current: Bounds {
                x: 30,
                y: -1300,
                w: 540,
                h: 340,
            },
            ..Default::default()
        }
    }

    #[test]
    fn portrait_monitor_and_reordered_tab_slots_round_trip_through_the_abi() {
        let session = Session {
            panel: Panel::Resources as u32,
            active: 9,
            space: 1,
            ..Default::default()
        };
        let work = Bounds {
            x: 0,
            y: -1600,
            w: 900,
            h: 1600,
        };
        let controls = Bounds {
            x: 0,
            y: -420,
            w: 900,
            h: 420,
        };
        let mut original = [player(15, 2), player(9, 6), player(7, 8)];
        original[2].current.x = 175;
        assert_eq!(
            plan(&session, 141, 1, work, controls, &mut original, &[]),
            Ok(Plan::Arrange)
        );
        assert!(original[1].target.w > original[0].target.w);
        assert!(
            original
                .iter()
                .all(|t| t.target.y + t.target.h as i32 <= controls.y)
        );
        let mut moved = original.map(|tile| Tile {
            current: tile.target,
            ..tile
        });
        assert!(plan(&session, 141, 1, work, controls, &mut moved, &original).is_err());
        moved.swap(0, 2);
        moved[0].index = 0;
        moved[2].index = 10;
        assert_eq!(
            plan(&session, 142, 1, work, controls, &mut moved, &original),
            Ok(Plan::Undo)
        );
        assert_eq!(moved[0].target, original[2].current);
        assert_eq!(moved[2].target, original[0].current);
        assert_eq!(
            plan(&session, 143, 1, work, controls, &mut moved, &[]),
            Ok(Plan::Return)
        );
        assert_eq!(moved[1].tab.id, 9);
        assert_eq!(moved[1].tab.suspendable, 0);
        assert!(moved.iter().all(|t| t.tab.floating == 0));
    }

    #[test]
    fn resources_routes_are_scoped_to_the_current_space_and_active_player() {
        let panel = Panel::Resources as u32;
        let mut cache = board::Cache::default();
        let mut model = crate::model::Model::new(false);
        model.tabs = vec![player(15, 2).tab, player(9, 6).tab];
        cache.resources(&model, |_| (1, 0));
        let routes = |cache: &mut board::Cache, space, presentation| {
            let doc = cache
                .document(
                    board::State {
                        panel,
                        space,
                        presentation,
                        ..Default::default()
                    },
                    "",
                    "",
                )
                .unwrap();
            doc.rows
                .iter()
                .filter(|row| row.widget == 10 && (140..=149).contains(&row.action))
                .map(|row| {
                    let route = board::route(
                        &crate::model::Session {
                            panel,
                            space,
                            ..Default::default()
                        },
                        row,
                        0,
                        &mut None,
                    );
                    assert_eq!(route.arg, space);
                    assert!(!doc.text(row.label).is_empty());
                    route.code
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(routes(&mut cache, 1, 0), [140, 141, 142, 143]);
        assert!(routes(&mut cache, 2, 0).is_empty());
        assert!(routes(&mut cache, 1, 1).is_empty());
        model.tabs[1].selected = 0;
        cache.resources(&model, |_| (1, 0));
        assert_eq!(routes(&mut cache, 1, 0), [140, 142, 143]);
    }
}
