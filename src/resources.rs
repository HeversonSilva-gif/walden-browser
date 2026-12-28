//! Private resident memory of this window's host and direct Servo children.
//! A reading is collected on demand for the resources panel and integration
//! checks only. Avoid sampling the whole system on each animation frame.
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::{
            GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

#[derive(Default, Clone, Copy)]
pub struct Reading {
    pub processes: usize,
    pub mib: usize,
    pub partial: bool,
}

fn private_bytes(handle: HANDLE) -> Option<usize> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: the EX2 structure extends PROCESS_MEMORY_COUNTERS. The handle
    // remains live for this query and cb includes the private working set.
    let ok = unsafe { GetProcessMemoryInfo(handle, (&raw mut counters).cast(), counters.cb) };
    (ok != 0 && counters.PrivateWorkingSetSize > 0).then_some(counters.PrivateWorkingSetSize)
}

pub fn measure() -> Reading {
    let mut result = Reading::default();
    let mut total = 0;
    let mut add = |process: Option<HANDLE>| {
        if let Some(n) = process.and_then(private_bytes) {
            result.processes += 1;
            total += n;
        } else {
            result.partial = true;
        }
    };
    let name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    // SAFETY: snapshot entries have the SDK size. Only direct children matching
    // this executable are opened, with query permission and no handle inheritance.
    unsafe {
        let host = GetCurrentProcessId();
        add(Some(GetCurrentProcess()));
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot != INVALID_HANDLE_VALUE {
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = Process32FirstW(snapshot, &mut entry);
            while found != 0 {
                if entry.th32ParentProcessID == host {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|c| *c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    if name.as_ref().is_some_and(|n| n.eq_ignore_ascii_case(&exe)) {
                        let child =
                            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                        if !child.is_null() {
                            add(Some(child));
                            CloseHandle(child);
                        } else {
                            add(None);
                        }
                    }
                }
                found = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
        } else {
            result.partial = true;
        }
    }
    result.partial |= name.is_none();
    result.mib = total / (1024 * 1024);
    result
}

pub fn recent() -> Reading {
    thread_local! { static LAST: Cell<Option<(Instant, Reading)>> = const { Cell::new(None) }; }
    LAST.with(|cache| {
        if let Some((at, data)) = cache.get()
            && at.elapsed() < Duration::from_secs(1)
        {
            return data;
        }
        let data = measure();
        cache.set(Some((Instant::now(), data)));
        data
    })
}

#[test]
fn private_memory_includes_the_current_process() {
    let data = measure();
    assert!(data.processes >= 1 && data.mib > 0 && !data.partial);
}
