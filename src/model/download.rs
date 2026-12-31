//! Download consent crosses the ABI as flags, the request origin and the
//! chosen folder. The host never fills the origin from the tab URL.
use super::{checked, ffi};
use url::Url;

pub const PENDING: u32 = 0;
pub const ACCEPT: u32 = 1;
pub const REFUSE: u32 = 2;
pub const ALLOW: u32 = 1;
pub const ASK: u32 = 2;

pub type Ask = ffi::walden_DownloadAsk;
pub type Decision = ffi::walden_DownloadDecision;

/// The request URL is the origin of the bytes. The tab URL is not used.
pub fn request_origin(url: &Url) -> Option<String> {
    if !super::web_url(url) {
        return None;
    }
    let origin = url.origin().ascii_serialization();
    (!origin.is_empty() && origin != "null").then_some(origin)
}

pub fn candidate(main_frame: bool, path: &str) -> bool {
    let bytes = path.as_bytes();
    // SAFETY: the path bytes are borrowed for this call only.
    checked(unsafe {
        ffi::walden_download_candidate_v1(main_frame.into(), bytes.as_ptr(), bytes.len()) != 0
    })
}

pub fn folder_ok(folder: &str) -> bool {
    let bytes = folder.as_bytes();
    // SAFETY: the folder bytes are borrowed for this call only.
    checked(unsafe { ffi::walden_download_folder_v1(bytes.as_ptr(), bytes.len()) != 0 })
}

pub fn file_name(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut out = [0u8; 128];
    // SAFETY: path and output buffers are disjoint and live for this call.
    let n = checked(unsafe {
        ffi::walden_download_name_v1(bytes.as_ptr(), bytes.len(), out.as_mut_ptr(), out.len())
    });
    let name = std::str::from_utf8(out.get(..n as usize)?).ok()?;
    (!name.is_empty()).then(|| name.to_owned())
}

pub fn decide(
    origin: Option<&str>,
    destination: Option<&str>,
    answer: u32,
    main_frame: bool,
) -> Decision {
    let origin_known = origin.is_some();
    let destination_known = destination.is_some();
    let origin = origin.unwrap_or("").as_bytes();
    let destination = destination.unwrap_or("").as_bytes();
    let ask = Ask {
        origin_known: origin_known.into(),
        destination_known: destination_known.into(),
        answer,
        main_frame: main_frame.into(),
    };
    // SAFETY: origin and destination bytes are borrowed for this call only.
    checked(unsafe {
        ffi::walden_download_v1(
            ask,
            origin.as_ptr(),
            origin.len(),
            destination.as_ptr(),
            destination.len(),
        )
    })
}
