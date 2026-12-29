//! Manual PiP placement. Only inspect Walden's own top-level players on a
//! Resources gesture. Never enumerate windows or retain an HWND for undo.
use super::{Area, Browser, Page, Panel, desktop};
use crate::model::tiles::{self, Plan, Tile};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        BeginDeferWindowPos, DeferWindowPos, EndDeferWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
        SWP_NOZORDER,
    },
};
use winit::{
    monitor::MonitorHandle,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

type Result<T> = std::result::Result<T, String>;
const CHANGED: &str = "As janelas ou o monitor mudaram. Tente novamente.";

pub(super) struct Last {
    monitor: MonitorHandle,
    work: Area,
    rows: Vec<Tile>,
}

fn eligible(window: &Window, monitor: &MonitorHandle) -> bool {
    window.current_monitor().as_ref() == Some(monitor)
        && window.is_visible() == Some(true)
        && window.is_minimized() == Some(false)
        && !window.is_maximized()
        && window.fullscreen().is_none()
}

fn checked_player<'a>(page: &'a Page, item: &Tile, monitor: &MonitorHandle) -> Result<&'a Window> {
    let window = page.pip.as_ref().ok_or(CHANGED)?;
    let inner = window.inner_size();
    if page.pip_ticket != Some(item.ticket)
        || !eligible(window, monitor)
        || page.player_bounds() != Some(item.current)
        || (window.scale_factor() * 96.).round() as u32 != item.dpi
        || item.current.w.checked_sub(inner.width) != Some(item.frame_w)
        || item.current.h.checked_sub(inner.height) != Some(item.frame_h)
    {
        return Err(CHANGED.into());
    }
    Ok(window)
}

impl Browser {
    pub(super) fn arrange_players(&mut self, code: u32, space: u32) {
        let session = self.ui.model.session;
        if cfg!(test)
            || self.testing
            || self.main_hidden
            || !self.ui.model.show(Panel::Resources)
            || session.presentation != 0
            || session.focus != 0
            || session.space != space
            || !(1..=3).contains(&space)
            || self.ui.model.batch.phase != 0
        {
            return;
        }
        if let Err(reason) = self.player_batch(code, space) {
            self.ui.toast(reason);
        }
        self.pending.redraw = true;
    }

    fn player_snapshot(&self, space: u32, monitor: &MonitorHandle) -> Result<Vec<Tile>> {
        let mut rows = Vec::with_capacity(25);
        for (index, &tab) in self.ui.model.tabs.iter().enumerate() {
            if tab.space != space || tab.floating == 0 {
                continue;
            }
            let page = self.views.get(&tab.id).ok_or(CHANGED)?;
            let window = page.pip.as_ref().ok_or(CHANGED)?;
            if page.pip_hidden || !eligible(window, monitor) {
                continue;
            }
            let current = page.player_bounds().ok_or(CHANGED)?;
            let inner = window.inner_size();
            if rows.len() == 25 || inner.width == 0 || inner.height == 0 {
                return Err(CHANGED.into());
            }
            rows.push(Tile {
                tab,
                index: index as u64,
                ticket: page.pip_ticket.ok_or(CHANGED)?,
                dpi: (window.scale_factor() * 96.).round() as u32,
                frame_w: current.w.checked_sub(inner.width).ok_or(CHANGED)?,
                frame_h: current.h.checked_sub(inner.height).ok_or(CHANGED)?,
                current,
                ..Default::default()
            });
        }
        Ok(rows)
    }

    fn player_batch(&mut self, code: u32, space: u32) -> Result<()> {
        let shell = &self.shell.window;
        let monitor = shell.current_monitor().ok_or(CHANGED)?;
        let work = desktop::work_area(shell).ok_or(CHANGED)?;
        let origin = shell.inner_position().map_err(|_| CHANGED)?;
        let mut controls = Area::from_rect(
            crate::art::bounds(self.ui.view.plan.panel.bounds),
            self.shell.gui.pixels_per_point(),
        );
        controls.x = controls.x.checked_add(origin.x).ok_or(CHANGED)?;
        controls.y = controls.y.checked_add(origin.y).ok_or(CHANGED)?;

        let mut rows = self.player_snapshot(space, &monitor)?;

        let slot = (space - 1) as usize;
        let saved = self.tile_history[slot]
            .as_ref()
            .filter(|last| last.monitor == monitor && last.work == work)
            .map_or(&[][..], |last| last.rows.as_slice());
        let session = self.ui.model.session;
        let mut order = tiles::Order {
            code,
            space,
            work,
            controls,
            ..Default::default()
        };
        let plan = tiles::decide(&session, &order, &mut rows, saved)?;
        if shell.current_monitor().as_ref() != Some(&monitor)
            || desktop::work_area(shell) != Some(work)
        {
            return Err(CHANGED.into());
        }
        if plan == Plan::Return {
            let history = &mut self.tile_history[slot];
            // Verify the complete group before reparenting its first child.
            for item in &rows {
                checked_player(self.views.get(&item.tab.id).ok_or(CHANGED)?, item, &monitor)?;
            }
            let mut failed = false;
            for item in rows {
                let page = self.views.get_mut(&item.tab.id).ok_or(CHANGED)?;
                let tab = self
                    .ui
                    .model
                    .tabs
                    .get_mut(item.index as usize)
                    .ok_or(CHANGED)?;
                if tab.id != item.tab.id || page.pip_ticket != Some(item.ticket) {
                    return Err(CHANGED.into());
                }
                if page.return_pip(shell).is_ok() {
                    *tab = item.tab;
                    self.ui.left_page(item.tab.id);
                    if history.as_ref().is_some_and(|last| last.monitor == monitor) {
                        *history = None;
                    }
                    self.pending.layout = true;
                    self.pending.spin = true;
                } else {
                    failed = true;
                }
            }
            return if failed {
                Err("Nem todos os vídeos puderam voltar às abas.".into())
            } else {
                Ok(())
            };
        }

        // Resolve every handle before beginning the native transaction.
        let mut moves = Vec::with_capacity(rows.len());
        for item in &rows {
            let page = self.views.get(&item.tab.id).ok_or(CHANGED)?;
            let window = checked_player(page, item, &monitor)?;
            let RawWindowHandle::Win32(handle) =
                window.window_handle().map_err(|_| CHANGED)?.as_raw()
            else {
                return Err(CHANGED.into());
            };
            moves.push(Move {
                hwnd: handle.hwnd.get() as HWND,
                from: item.current,
                to: item.target,
            });
        }
        self.pending.layout = true;
        order.phase = 1;
        loop {
            // SAFETY: all handles were borrowed from this window thread.
            // No events are dispatched here. Re-observe the complete group
            // and the monitor before accepting a move or attempting rollback.
            order.applied = unsafe { position(&moves, order.phase == 2) }.into();
            let seen = if shell.current_monitor().as_ref() == Some(&monitor)
                && desktop::work_area(shell) == Some(work)
            {
                self.player_snapshot(space, &monitor).unwrap_or_default()
            } else {
                Vec::new()
            };
            match tiles::decide(&session, &order, &mut rows, &seen)? {
                Plan::Rollback => order.phase = 2,
                Plan::Arrange => {
                    self.tile_history[slot] = Some(Last {
                        monitor,
                        work,
                        rows,
                    });
                    break;
                }
                Plan::Undo => {
                    self.tile_history[slot] = None;
                    break;
                }
                Plan::Return => return Err(CHANGED.into()),
            }
        }
        Ok(())
    }
}

struct Move {
    hwnd: HWND,
    from: Area,
    to: Area,
}

unsafe fn position(moves: &[Move], rollback: bool) -> bool {
    // SAFETY: all HWNDs are live top-level PiPs borrowed on their UI thread.
    // A failed DeferWindowPos invalidates the batch, so do not end it then.
    unsafe {
        let mut batch = BeginDeferWindowPos(moves.len() as i32);
        if batch.is_null() {
            return false;
        }
        for item in moves {
            let r = if rollback { item.from } else { item.to };
            batch = DeferWindowPos(
                batch,
                item.hwnd,
                std::ptr::null_mut(),
                r.x,
                r.y,
                r.w as i32,
                r.h as i32,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            );
            if batch.is_null() {
                return false;
            }
        }
        EndDeferWindowPos(batch) != 0
    }
}

#[cfg(test)]
#[test]
fn hidden_win32_windows_follow_the_batch_and_recover_a_partial_move() {
    use crate::model::{Session, Tab};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetWindowRect, IsWindowVisible, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_POPUP,
    };
    struct Owned(HWND);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    impl Owned {
        fn area(&self) -> Area {
            let mut r = RECT::default();
            // SAFETY: exclusively owned test popup, never shown or activated.
            unsafe {
                assert_eq!(IsWindowVisible(self.0), 0);
                assert_ne!(GetWindowRect(self.0, &mut r), 0);
            }
            Area {
                x: r.left,
                y: r.top,
                w: (r.right - r.left) as u32,
                h: (r.bottom - r.top) as u32,
            }
        }
    }
    let windows = [20, 40, 60].map(|x| {
        // SAFETY: built-in class, no parent, menu, hook or application data.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                x,
                30,
                300,
                186,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!handle.is_null());
        Owned(handle)
    });
    let mut rows: [Tile; 3] = std::array::from_fn(|i| Tile {
        tab: Tab {
            id: i as u32 + 1,
            space: 1,
            floating: 1,
            ..Default::default()
        },
        index: i as u64,
        ticket: 11 + i as u64,
        current: windows[i].area(),
        dpi: 96,
        ..Default::default()
    });
    let state = Session {
        space: 1,
        active: 1,
        panel: Panel::Resources as u32,
        ..Default::default()
    };
    let mut order = tiles::Order {
        code: 140,
        space: 1,
        work: Area {
            w: 990,
            h: 620,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        tiles::decide(&state, &order, &mut rows, &[]),
        Ok(Plan::Arrange)
    );
    let moves: [Move; 3] = std::array::from_fn(|i| Move {
        hwnd: windows[i].0,
        from: rows[i].current,
        to: rows[i].target,
    });
    let mut verify = |phase| {
        order.phase = phase;
        order.applied = 1;
        let observed: [Tile; 3] = std::array::from_fn(|i| Tile {
            current: windows[i].area(),
            ..rows[i]
        });
        tiles::decide(&state, &order, &mut rows, &observed)
    };
    // SAFETY: all handles are the hidden windows on this thread. Move
    // one first to reproduce partial application independently of the OS.
    unsafe {
        assert!(position(&moves[..1], false));
        assert_eq!(verify(1), Ok(Plan::Rollback));
        assert!(position(&moves, true));
        assert!(verify(2).unwrap_err().contains("anteriores foram mantidas"));
        assert!(position(&moves, false));
        assert_eq!(verify(1), Ok(Plan::Arrange));
        assert!(position(&moves, true));
    }
    for (w, movement) in windows.iter().zip(&moves) {
        assert_eq!(w.area(), movement.from);
    }
}
