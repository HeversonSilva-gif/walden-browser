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
            GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount, GetProcessTimes,
            GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

#[derive(Default, Clone, Copy)]
pub struct Reading {
    pub sample: crate::model::board::Usage,
    pub trend: Trend,
}

use crate::model::{Machine, Point, ProcessSample, Trend, usage};

#[derive(Default)]
struct Counters {
    members: Vec<ProcessSample>,
    clock: Machine,
    partial: bool,
}

impl Counters {
    fn reading(&self, old: &Self, elapsed: Duration) -> Reading {
        self.observe(old, elapsed, &mut [])
    }

    fn observe(&self, old: &Self, elapsed: Duration, points: &mut [Point]) -> Reading {
        let previous = if old.partial {
            &[][..]
        } else {
            &old.members[..]
        };
        let (sample, trend) = usage(
            &self.members,
            previous,
            &self.clock,
            &old.clock,
            elapsed,
            self.partial,
            points,
        );
        Reading { sample, trend }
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

fn machine() -> Machine {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let stamp = START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
    let (capacity, idle) = capacity().unwrap_or_default();
    let mut info = PERFORMANCE_INFORMATION {
        cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    // SAFETY: caller owns this initialized SDK struct. No process data or
    // application identity leaves the OS query, only aggregate page counts.
    if unsafe { GetPerformanceInfo(&mut info, info.cb) } == 0 {
        return Machine {
            stamp,
            capacity,
            idle,
            ..Default::default()
        };
    }
    Machine {
        capacity,
        idle,
        stamp,
        page_size: info.PageSize as u64,
        physical: info.PhysicalTotal as u64,
        available: info.PhysicalAvailable as u64,
        allocated: info.CommitTotal as u64,
        limit: info.CommitLimit as u64,
    }
}

fn private_bytes(handle: HANDLE) -> Option<(u64, u64)> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: the EX2 structure extends PROCESS_MEMORY_COUNTERS. The handle
    // remains live for this query and cb includes the private working set.
    let ok = unsafe { GetProcessMemoryInfo(handle, (&raw mut counters).cast(), counters.cb) };
    (ok != 0).then_some((
        counters.PrivateWorkingSetSize as u64,
        counters.PrivateUsage as u64,
    ))
}

fn snapshot() -> Counters {
    let mut counters = Counters::default();
    let mut add = |pid: u32, process: Option<HANDLE>| {
        let (created, ticks) = process.and_then(times).unwrap_or_default();
        let (resident, committed) = process.and_then(private_bytes).unwrap_or_default();
        let mut handles = 0;
        if let Some(handle) = process {
            // SAFETY: the handle is live for this query, with a writable DWORD.
            if unsafe { GetProcessHandleCount(handle, &mut handles) } == 0 {
                handles = 0;
            }
        }
        counters.members.push(ProcessSample {
            pid,
            created,
            ticks,
            resident,
            handles,
            committed,
        });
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
            counters.partial |= GetLastError() != ERROR_NO_MORE_FILES;
            CloseHandle(snapshot);
        } else {
            counters.partial = true;
        }
    }
    counters.partial |= name.is_none();
    counters.clock = machine();
    counters.members.sort_unstable_by_key(|p| p.pid);
    counters
}

pub fn measure() -> Reading {
    snapshot().reading(&Counters::default(), Duration::ZERO)
}

pub fn recent() -> Reading {
    thread_local! { static CACHE: RefCell<(Option<(Instant, Reading, Counters)>, [Point; 61])> =
    RefCell::new((None, [Point::default(); 61])); }
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let (last, points) = &mut *cache;
        if let Some((at, data, _)) = last.as_ref()
            && at.elapsed() < Duration::from_secs(1)
        {
            return *data;
        }
        let mut counters = snapshot();
        let now = Instant::now();
        let data = match last.as_ref() {
            Some((at, _, old)) => counters.observe(old, now.duration_since(*at), points),
            None => counters.observe(&Counters::default(), Duration::ZERO, points),
        };
        counters.partial = data.sample.partial != 0;
        *last = Some((now, data, counters));
        data
    })
}

#[test]
fn private_memory_includes_the_current_process() {
    // The standalone test binary can have less than 1 MiB of private pages.
    // Touch an allocation and keep it live while Windows takes the reading.
    let allocation = vec![0x5au8; 2 * 1024 * 1024];
    let counters = snapshot();
    let data = counters
        .reading(&Counters::default(), Duration::ZERO)
        .sample;
    std::hint::black_box(&allocation);
    assert!(data.processes >= 1 && data.mib > 0 && data.partial == 0);
    assert_eq!(data.processes as usize, counters.members.len());
    assert!(counters.clock.capacity > 0);
    assert!(data.available_mib <= data.total_mib && data.total_mib < u64::MAX);
    assert!(data.headroom_mib <= data.limit_mib && data.limit_mib < u64::MAX);
    assert!((1..u64::MAX).contains(&data.handles));
    assert!((1..u64::MAX).contains(&data.committed_mib));
    assert!(counters.clock.idle <= counters.clock.capacity);
}

#[cfg(test)]
fn sample(ticks: u64, capacity: u64, idle: u64) -> Counters {
    Counters {
        members: vec![
            ProcessSample {
                pid: 1,
                created: 3,
                ticks,
                resident: 1048576,
                ..Default::default()
            },
            ProcessSample {
                pid: 2,
                created: 8,
                ticks: 0,
                resident: 512,
                ..Default::default()
            },
        ],
        clock: Machine {
            capacity,
            idle,
            ..Default::default()
        },
        partial: false,
    }
}

#[test]
fn cpu_is_a_share_of_machine_time_and_requires_a_stable_group() {
    let interval = Duration::from_secs(2);
    let old = sample(50, 800, 100);
    let mut new = sample(75, 1000, 230);
    assert_eq!(new.reading(&old, interval).sample.cpu, 12.5);
    assert_eq!(new.reading(&old, Duration::from_secs(7)).sample.cpu, -1.0);
    new.members[0].created += 1;
    assert_eq!(new.reading(&old, interval).sample.cpu, -1.0);
    assert_eq!(new.reading(&old, interval).sample.system, 35.0);
    new.members.pop();
    assert_eq!(new.reading(&old, interval).sample.cpu, -1.0);
    new.members.clear();
    assert_eq!(new.reading(&Counters::default(), interval).sample.cpu, -1.0);
}

#[test]
fn cpu_rejects_counter_resets_and_reports_real_idle() {
    let dt = Duration::from_secs(1);
    let sample = |used, available| sample(used, available, 0);
    let old = sample(20, 200);
    assert_eq!(sample(20, 300).reading(&old, dt).sample.cpu, 0.0);
    for invalid in [
        sample(10, 300),
        sample(22, 100),
        sample(20, 200),
        sample(200, 250),
    ] {
        assert_eq!(invalid.reading(&old, dt).sample.cpu, -1.0);
    }
}

#[test]
fn computer_usage_distinguishes_idle_busy_and_unavailable() {
    let dt = Duration::from_secs(2);
    let sample = |available, idle| sample(0, available, idle);
    let old = sample(1000, 500);
    assert_eq!(sample(1200, 700).reading(&old, dt).sample.system, 0.);
    assert_eq!(sample(1200, 500).reading(&old, dt).sample.system, 100.);
    for invalid in [
        sample(900, 500),
        sample(1200, 750),
        sample(1200, 490),
        sample(1000, 500),
    ] {
        assert_eq!(invalid.reading(&old, dt).sample.system, -1.);
    }
    assert_eq!(old.reading(&Counters::default(), dt).sample.system, -1.);
    assert_eq!(sample(1200, 650).reading(&old, 3 * dt).sample.system, -1.);
}
