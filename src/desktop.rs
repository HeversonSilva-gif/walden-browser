use servo::{RenderingContext, WindowRenderingContext};
use std::{path::Path, rc::Rc};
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

pub fn hwnd(window: &Window) -> HWND {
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

/// Diálogo nativo "Salvar como" para a exportação da página como imagem
/// (PNG). Superfície nova do host — o precedente `snapshot` grava PNG sem
/// diálogo, com caminho fixo. Roda na thread do chamador (o diálogo abre
/// em thread própria, com o HWND da janela como dono cruzando a chamada
/// como `isize`), para as outras abas e vídeos não pararem; a captura já
/// aconteceu antes, então nada aqui depende da página. Cancelar (ou erro
/// do diálogo) devolve nenhum caminho, e nada é gravado.
pub fn save_image(owner: isize, suggested: &str) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    // Filtro terminado em vazio duplo e extensão padrão vivem além da chamada.
    let filter: Vec<u16> = "Imagem PNG\0*.png\0\0".encode_utf16().collect();
    let ext: Vec<u16> = "png\0".encode_utf16().collect();
    let mut file = [0u16; 260];
    for (i, c) in suggested.encode_utf16().take(file.len() - 1).enumerate() {
        file[i] = c;
    }
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as HWND;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrDefExt = ext.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
    // SAFETY: the dialog is modal; every buffer outlives the call and no
    // page-supplied text reaches it — the suggested name comes from the
    // sanitized page title.
    if unsafe { GetSaveFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let end = match file.iter().position(|c| *c == 0) {
        Some(end) => end,
        // A name that fills the 260 u16 without a NUL never comes from the
        // dialog (nor from the sanitized title); fail closed instead of
        // inventing an empty path.
        None => return None,
    };
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &file[..end],
    )))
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

pub fn frame(gfx: &dyn RenderingContext) -> Option<image::RgbaImage> {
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
