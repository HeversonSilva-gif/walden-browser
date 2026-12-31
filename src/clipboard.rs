//! Native clipboard text. Bytes stay in the host; Blood only sees the decision.
use servo::{ClipboardDelegate, StringRequest, WebView};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use winit::event_loop::EventLoopProxy;

use crate::{
    Wake,
    model::{Id, clipboard},
};

pub struct Hub {
    pub grants: RefCell<Vec<(String, u32, bool)>>,
}

enum Pending {
    Read(StringRequest),
    Write(String),
    Clear,
}

pub struct Gate {
    id: Id,
    instance: u64,
    events: EventLoopProxy<Wake>,
    hub: Rc<Hub>,
    pending: RefCell<Option<(u32, String, Pending)>>,
    asking: Cell<bool>,
}

impl Gate {
    pub fn new(id: Id, instance: u64, events: EventLoopProxy<Wake>, hub: Rc<Hub>) -> Self {
        Self {
            id,
            instance,
            events,
            hub,
            pending: RefCell::new(None),
            asking: Cell::new(false),
        }
    }

    pub fn asking(&self) -> bool {
        self.asking.get()
    }

    pub fn pending_origin(&self) -> Option<(u32, String)> {
        self.pending
            .borrow()
            .as_ref()
            .map(|(action, origin, _)| (*action, origin.clone()))
    }

    fn decide(&self, action: u32) -> clipboard::Decision {
        let origin = clipboard::requester_origin();
        let stored = clipboard::stored(&self.hub.grants.borrow(), origin.as_deref(), action);
        clipboard::decide(origin.as_deref(), action, stored, 0)
    }

    fn deny_pending(&self) {
        if let Some((_, _, pending)) = self.pending.borrow_mut().take() {
            finish(pending, false);
        }
        self.asking.set(false);
    }

    pub fn cancel(&self) {
        self.deny_pending();
    }

    pub fn answer(&self, allow: bool) {
        let Some((action, origin, pending)) = self.pending.borrow_mut().take() else {
            return;
        };
        self.asking.set(false);
        // The pending origin is the one the engine named when the request
        // arrived. A missing requester never reaches this prompt.
        let decision = clipboard::decide(Some(&origin), action, 0, if allow { 1 } else { 2 });
        let granted = decision.verdict == clipboard::ALLOW;
        finish(pending, granted);
        if decision.persist == 0 && clipboard::remember(decision.verdict, true) {
            self.hub.grants.borrow_mut().push((origin, action, granted));
        }
    }

    fn begin(&self, action: u32, pending: Pending) {
        self.deny_pending();
        let decision = self.decide(action);
        if decision.verdict == clipboard::ALLOW {
            finish(pending, true);
            return;
        }
        if decision.verdict == clipboard::ASK && decision.show != 0 {
            if let Some(origin) = clipboard::requester_origin() {
                *self.pending.borrow_mut() = Some((action, origin, pending));
                self.asking.set(true);
                let _ = self
                    .events
                    .send_event(Wake::Clipboard(self.id, self.instance));
                return;
            }
        }
        finish(pending, false);
    }
}

impl ClipboardDelegate for Gate {
    fn clear(&self, _webview: WebView) {
        self.begin(clipboard::CLEAR, Pending::Clear);
    }

    fn get_text(&self, _webview: WebView, request: StringRequest) {
        self.begin(clipboard::READ, Pending::Read(request));
    }

    fn set_text(&self, _webview: WebView, new_contents: String) {
        self.begin(clipboard::WRITE, Pending::Write(new_contents));
    }
}

fn finish(pending: Pending, allow: bool) {
    match pending {
        Pending::Read(request) => {
            if allow {
                match read_text() {
                    Some(text) => request.success(text),
                    None => request.failure("Clipboard unavailable.".into()),
                }
            } else {
                request.failure("Clipboard request denied.".into());
            }
        }
        Pending::Write(text) => {
            if allow {
                let _ = write_text(&text);
            }
        }
        Pending::Clear => {
            if allow {
                let _ = write_text("");
            }
        }
    }
}

fn read_text() -> Option<String> {
    #[cfg(windows)]
    {
        windows_clipboard::read()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn write_text(text: &str) -> bool {
    #[cfg(windows)]
    {
        windows_clipboard::write(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        false
    }
}

#[cfg(windows)]
mod windows_clipboard {
    use windows_sys::Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };

    const CF_UNICODETEXT: u32 = 13;

    pub fn read() -> Option<String> {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let handle: HGLOBAL = GetClipboardData(CF_UNICODETEXT);
            let text = if handle.is_null() {
                None
            } else {
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    None
                } else {
                    let mut len = 0;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                    GlobalUnlock(handle);
                    Some(text)
                }
            };
            CloseClipboard();
            text
        }
    }

    pub fn write(text: &str) -> bool {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            if EmptyClipboard() == 0 {
                CloseClipboard();
                return false;
            }
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            wide.push(0);
            let handle = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
            if handle.is_null() {
                CloseClipboard();
                return false;
            }
            let ptr = GlobalLock(handle) as *mut u16;
            if ptr.is_null() {
                GlobalFree(handle);
                CloseClipboard();
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            GlobalUnlock(handle);
            let set: HANDLE = SetClipboardData(CF_UNICODETEXT, handle);
            if set.is_null() {
                GlobalFree(handle);
                CloseClipboard();
                return false;
            }
            CloseClipboard();
            true
        }
    }
}
