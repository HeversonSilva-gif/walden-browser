use servo::{RenderingContext, WindowRenderingContext};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};
use webrender_api::units::{DeviceIntPoint, DeviceIntRect};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{ClientToScreen, CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event_loop::ActiveEventLoop,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
};

pub type Result<T> = std::result::Result<T, String>;
pub type Graphics = Rc<WindowRenderingContext>;

pub fn context(events: &ActiveEventLoop, window: &Window) -> Result<Graphics> {
    let display = events.display_handle().map_err(|e| e.to_string())?;
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    WindowRenderingContext::new(display, handle, window.inner_size())
        .map(Rc::new)
        .map_err(|e| format!("Falha ao abrir OpenGL. {e:?}"))
}

fn hwnd(window: &Window) -> HWND {
    let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
        unreachable!()
    };
    handle.hwnd.get() as HWND
}

pub fn work_area(window: &Window) -> Option<Area> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: this is our top-level window. Windows writes the work area
    // into a correctly sized stack record without enumerating other apps.
    unsafe {
        let screen = MonitorFromWindow(hwnd(window), MONITOR_DEFAULTTONEAREST);
        if screen.is_null() || GetMonitorInfoW(screen, &mut info) == 0 {
            return None;
        }
    }
    let r = info.rcWork;
    (r.right > r.left && r.bottom > r.top).then(|| Area {
        x: r.left,
        y: r.top,
        w: r.right.abs_diff(r.left),
        h: r.bottom.abs_diff(r.top),
    })
}

pub fn focus(window: &Window) {
    // SAFETY: calls run on the creating thread and the window is borrowed.
    unsafe {
        SetFocus(hwnd(window));
    }
}

pub fn child(events: &ActiveEventLoop, parent: &Window, area: Area) -> Result<Window> {
    let attrs = WindowAttributes::default()
        .with_title("Conteúdo · Walden")
        .with_decorations(false)
        .with_resizable(false)
        .with_visible(false)
        .with_active(false)
        .with_inner_size(area.size());
    // SAFETY: created on the UI thread. Browser drops/reattaches all children
    // before dropping either their primary window or a floating parent.
    let attrs = unsafe { attrs.with_parent_window(Some(parent.window_handle().unwrap().as_raw())) };
    events.create_window(attrs).map_err(|e| e.to_string())
}

pub fn attach(child: &Window, parent: &Window) -> Result<()> {
    // SAFETY: both handles belong to Walden. The child keeps WS_CHILD and
    // remains on the same event loop when switching between native parents.
    let old = unsafe { SetParent(hwnd(child), hwnd(parent)) };
    if old.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

pub use crate::model::Bounds as Area;
impl Area {
    pub fn size(self) -> PhysicalSize<u32> {
        PhysicalSize::new(self.w.max(1), self.h.max(1))
    }
    pub fn from_rect(rect: egui::Rect, scale: f32) -> Self {
        Self {
            x: (rect.left() * scale).round() as i32,
            y: (rect.top() * scale).round() as i32,
            w: (rect.width() * scale).round().max(1.) as u32,
            h: (rect.height() * scale).round().max(1.) as u32,
        }
    }
    pub fn place(self, child: &Window, radius: i32) {
        let (w, h) = (self.w.max(1) as i32, self.h.max(1) as i32);
        // SAFETY: SetWindowRgn takes ownership of the region on success.
        unsafe {
            SetWindowPos(
                hwnd(child),
                std::ptr::null_mut(),
                self.x,
                self.y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2);
            if !region.is_null() && SetWindowRgn(hwnd(child), region, 1) == 0 {
                DeleteObject(region);
            }
        }
    }
}

pub fn menu(window: &Window, at: PhysicalPosition<f64>, items: &[(u32, String)]) -> Option<u32> {
    if items.is_empty() {
        return None;
    }
    // SAFETY: the OS owns its popup until the modal call returns. Each label
    // is NUL-terminated and copied by AppendMenuW. There is no page-supplied text.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (id, label) in items {
            let text = label.encode_utf16().chain([0]).collect::<Vec<_>>();
            if AppendMenuW(menu, MF_STRING, *id as usize, text.as_ptr()) == 0 {
                DestroyMenu(menu);
                return None;
            }
        }
        let mut pt = POINT {
            x: at.x as i32,
            y: at.y as i32,
        };
        ClientToScreen(hwnd(window), &mut pt);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd(window),
            std::ptr::null(),
        );
        DestroyMenu(menu);
        items
            .iter()
            .find(|(id, _)| *id as i32 == cmd)
            .map(|(id, _)| *id)
    }
}

fn frame(gfx: &dyn RenderingContext) -> Option<image::RgbaImage> {
    let s = gfx.size();
    let rect = DeviceIntRect::new(
        DeviceIntPoint::zero(),
        DeviceIntPoint::new(s.width as i32, s.height as i32),
    );
    gfx.read_to_image(rect)
}

pub fn snapshot(gfx: &dyn RenderingContext, path: &Path) -> Result<()> {
    frame(gfx)
        .ok_or("Sem quadro")?
        .save(path)
        .map_err(|e| e.to_string())
}

// A separate render target per document, backed by a single GPU context.
pub fn copy_frame(window: &Window, gfx: &dyn RenderingContext) {
    use windows_sys::Win32::Graphics::Gdi::*;
    let Some(image) = frame(gfx) else { return };
    let (width, height) = image.dimensions();
    // A BITMAPINFO with BI_BITFIELDS stores three DWORD channel masks directly
    // after the header. Let GDI consume Servo's bytes without a CPU channel swap.
    #[repr(C)]
    struct RgbaInfo {
        header: BITMAPINFOHEADER,
        masks: [u32; 3],
    }
    let info = RgbaInfo {
        header: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biBitCount: 32,
            biPlanes: 1,
            biCompression: BI_BITFIELDS,
            ..Default::default()
        },
        masks: [0xff, 0xff00, 0xff0000],
    };
    let handle = hwnd(window);
    // SAFETY: Servo owns a correctly sized RGBA8 frame. GDI consumes the
    // top-down data and the three masks synchronously on the window thread.
    unsafe {
        let dc = GetDC(handle);
        if dc.is_null() {
            return;
        }
        SetDIBitsToDevice(
            dc,
            0,
            0,
            width,
            height,
            0,
            0,
            0,
            height,
            image.as_ptr().cast(),
            (&raw const info).cast(),
            DIB_RGB_COLORS,
        );
        ReleaseDC(handle, dc);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn filter_text(patterns: &[String]) -> Vec<u16> {
    let mut spec = String::from("*.*");
    if !patterns.is_empty() {
        spec = patterns
            .iter()
            .map(|pattern| {
                let clean = pattern.trim_start_matches('.');
                format!("*.{clean}")
            })
            .collect::<Vec<_>>()
            .join(";");
    }
    let mut out = wide("Arquivos");
    out.pop();
    out.push(0);
    out.extend(spec.encode_utf16());
    out.push(0);
    out.push(0);
    out
}

/// Native file dialog. Cancel returns no paths. The caller decides whether
/// the page may receive the selection.
pub fn pick_files(
    window: &Window,
    title: &str,
    patterns: &[String],
    multiple: bool,
    directory: bool,
) -> Option<Vec<PathBuf>> {
    if directory {
        return pick_folder(window, title).map(|path| vec![path]);
    }
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut file = vec![0u16; 32_768];
    let filter = filter_text(patterns);
    let caption = wide(title);
    let mut open = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd(window),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: caption.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | if multiple { OFN_ALLOWMULTISELECT } else { 0 },
        ..Default::default()
    };
    // SAFETY: the dialog reads the filter, title and owner and writes into
    // the file buffer. All of those live until the modal call returns.
    if unsafe { GetOpenFileNameW(&mut open) } == 0 {
        return None;
    }
    let parts = file
        .split(|unit| *unit == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect::<Vec<_>>();
    match parts.as_slice() {
        [] => None,
        [only] => Some(vec![PathBuf::from(only)]),
        [folder, names @ ..] => Some(
            names
                .iter()
                .map(|name| PathBuf::from(folder).join(name))
                .collect(),
        ),
    }
}

fn pick_folder(window: &Window, title: &str) -> Option<PathBuf> {
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW},
    };
    let caption = wide(title);
    let mut display = [0u16; 260];
    let browse = BROWSEINFOW {
        hwndOwner: hwnd(window),
        pszDisplayName: display.as_mut_ptr(),
        lpszTitle: caption.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS,
        ..Default::default()
    };
    // SAFETY: the browse record and title live for the modal call. A returned
    // item list is freed after the path is copied.
    unsafe {
        let pidl = SHBrowseForFolderW(&browse);
        if pidl.is_null() {
            return None;
        }
        let mut path = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr());
        CoTaskMemFree(pidl.cast());
        if ok == 0 {
            return None;
        }
        let end = path
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(path.len());
        Some(PathBuf::from(String::from_utf16_lossy(&path[..end])))
    }
}
