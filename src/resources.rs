//! Private resident memory and CPU of this window's host and direct Servo children.
//! System-wide readings use aggregate counters only, independent of tab lifetime.
//! A reading is collected on demand for the resources panel and integration
//! checks only. Avoid sampling the whole system on each animation frame.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_NO_MORE_FILES, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{
            GetPerformanceInfo, GetProcessMemoryInfo, PERFORMANCE_INFORMATION,
            PROCESS_MEMORY_COUNTERS_EX2,
        },
        Threading::{
            GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, GetSystemTimes, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

#[derive(Default, Clone, Copy)]
pub struct Reading {
    pub processes: usize,
    pub mib: usize,
    pub cpu: Option<f64>,
    pub partial: bool,
    pub available_mib: Option<usize>,
    pub system_cpu: Option<f64>,
}

#[derive(Default)]
struct Counters {
    // An OS process ID can be reused after a tab exits.
    members: Vec<(u32, u64)>,
    used: u64,
    available: u64,
    idle: u64,
}

impl Counters {
    fn interval_since(&self, old: &Self, elapsed: Duration) -> Option<u64> {
        if old.available == 0 || elapsed > Duration::from_secs(5) {
            return None;
        }
        self.available.checked_sub(old.available).filter(|n| *n > 0)
    }

    fn system_usage_since(&self, old: &Self, elapsed: Duration) -> Option<f64> {
        let total = self.interval_since(old, elapsed)?;
        let idle = self.idle.checked_sub(old.idle)?;
        Some(100. * total.checked_sub(idle)? as f64 / total as f64)
    }

    fn usage_since(&self, old: &Self, elapsed: Duration) -> Option<f64> {
        // Opening the panel after a long break, losing access to a process
        // or replacing a renderer all require a fresh baseline.
        if self.members.is_empty() || self.members != old.members {
            return None;
        }
        let total = self.interval_since(old, elapsed)?;
        let used = self.used.checked_sub(old.used)?;
        if used > total {
            return None;
        }
        Some(100. * used as f64 / total as f64)
    }
}

fn ticks(value: FILETIME) -> u64 {
    (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
}

fn times(handle: HANDLE) -> Option<(u64, u64)> {
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the current process or query handle is valid until the caller
    // closes it. All four outputs are distinct, writable FILETIME values.
    let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    (ok != 0).then(|| (ticks(creation), ticks(kernel) + ticks(user)))
}

fn capacity() -> Option<(u64, u64)> {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    // SAFETY: the three output pointers are distinct and valid. Windows
    // includes idle time in kernel time, so it must not be counted twice.
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    (ok != 0).then(|| (ticks(kernel) + ticks(user), ticks(idle)))
}

fn available_mib() -> Option<usize> {
    let mut info = PERFORMANCE_INFORMATION {
        cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    // SAFETY: the writable structure and its size match the Windows API.
    let ok = unsafe { GetPerformanceInfo(&mut info, info.cb) };
    if ok == 0 || info.PageSize == 0 || info.PhysicalAvailable > info.PhysicalTotal {
        return None;
    }
    Some(info.PhysicalAvailable.checked_mul(info.PageSize)? / (1024 * 1024))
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

fn snapshot() -> (Reading, Counters) {
    let mut result = Reading::default();
    let mut cpu = Counters::default();
    let mut total = 0;
    let mut add = |id: u32, process: Option<HANDLE>| {
        if let Some(n) = process.and_then(private_bytes) {
            result.processes += 1;
            total += n;
        } else {
            result.partial = true;
        }
        if let Some((created, used)) = process.and_then(times) {
            cpu.members.push((id, created));
            cpu.used += used;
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
        add(host, Some(GetCurrentProcess()));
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
                            add(entry.th32ProcessID, Some(child));
                            CloseHandle(child);
                        } else {
                            add(entry.th32ProcessID, None);
                        }
                    }
                }
                found = Process32NextW(snapshot, &mut entry);
            }
            result.partial |= GetLastError() != ERROR_NO_MORE_FILES;
            CloseHandle(snapshot);
        } else {
            result.partial = true;
        }
    }
    result.partial |= name.is_none();
    result.mib = total / (1024 * 1024);
    result.available_mib = available_mib();
    if let Some((total, idle)) = capacity() {
        cpu.available = total;
        cpu.idle = idle;
    } else {
        result.partial = true;
    }
    if result.partial {
        cpu.members.clear();
    }
    cpu.members.sort_unstable();
    (result, cpu)
}

pub fn measure() -> Reading {
    snapshot().0
}

pub fn recent() -> Reading {
    thread_local! { static LAST: RefCell<Option<(Instant, Reading, Counters)>> = const { RefCell::new(None) }; }
    LAST.with(|cache| {
        let mut last = cache.borrow_mut();
        if let Some((at, data, _)) = last.as_ref()
            && at.elapsed() < Duration::from_secs(1)
        {
            return *data;
        }
        let (mut data, counters) = snapshot();
        let now = Instant::now();
        if let Some((at, _, old)) = last.as_ref() {
            let elapsed = now.duration_since(*at);
            data.cpu = counters.usage_since(old, elapsed);
            data.system_cpu = counters.system_usage_since(old, elapsed);
        }
        *last = Some((now, data, counters));
        data
    })
}

#[test]
fn private_memory_includes_the_current_process() {
    // The standalone test binary can have less than 1 MiB of private pages.
    // Touch an allocation and keep it live while Windows takes the reading.
    let allocation = vec![0x5au8; 2 * 1024 * 1024];
    let (data, counters) = snapshot();
    std::hint::black_box(&allocation);
    assert!(data.processes >= 1 && data.mib > 0 && !data.partial);
    assert_eq!(data.processes, counters.members.len());
    assert!(counters.available > 0);
    assert!(data.available_mib.is_some());
    assert!(counters.idle <= counters.available);
}

#[test]
fn cpu_is_a_share_of_machine_time_and_requires_a_stable_group() {
    let interval = Duration::from_secs(2);
    let old = Counters {
        members: vec![(1, 3), (2, 8)],
        used: 50,
        available: 800,
        idle: 100,
    };
    let mut new = Counters {
        members: old.members.clone(),
        used: 75,
        available: 1000,
        idle: 230,
    };
    assert_eq!(new.usage_since(&old, interval), Some(12.5));
    assert_eq!(new.usage_since(&old, Duration::from_secs(7)), None);
    new.members[0].1 += 1;
    assert_eq!(new.usage_since(&old, interval), None);
    assert_eq!(new.system_usage_since(&old, interval), Some(35.0));
    new.members.pop();
    assert_eq!(new.usage_since(&old, interval), None);
    new.members.clear();
    assert_eq!(new.usage_since(&Counters::default(), interval), None);
}

#[test]
fn cpu_rejects_counter_resets_and_reports_real_idle() {
    let dt = Duration::from_secs(1);
    let sample = |used, available| Counters {
        members: vec![(1, 2)],
        used,
        available,
        idle: 0,
    };
    let old = sample(20, 200);
    assert_eq!(sample(20, 300).usage_since(&old, dt), Some(0.0));
    for invalid in [
        sample(10, 300),
        sample(22, 100),
        sample(20, 200),
        sample(200, 250),
    ] {
        assert_eq!(invalid.usage_since(&old, dt), None);
    }
}

#[test]
fn computer_usage_distinguishes_idle_busy_and_unavailable() {
    let dt = Duration::from_secs(2);
    let sample = |available, idle| Counters {
        available,
        idle,
        ..Default::default()
    };
    let old = sample(1000, 500);
    assert_eq!(sample(1200, 700).system_usage_since(&old, dt), Some(0.));
    assert_eq!(sample(1200, 500).system_usage_since(&old, dt), Some(100.));
    for invalid in [
        sample(900, 500),
        sample(1200, 750),
        sample(1200, 490),
        sample(1000, 500),
    ] {
        assert_eq!(invalid.system_usage_since(&old, dt), None);
    }
    assert_eq!(old.system_usage_since(&Counters::default(), dt), None);
    assert_eq!(sample(1200, 650).system_usage_since(&old, 3 * dt), None);
}
