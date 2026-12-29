//! Windows channel lifetime checks, isolated from the browser and real profiles.
#![cfg(windows)]

use ipc_channel::ipc::{IpcReceiverSet, IpcSender, IpcSharedMemory, channel};
use std::sync::Mutex;
use windows_sys::Win32::System::{
    ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
    Threading::{GetCurrentProcess, GetProcessHandleCount},
};

static EXCLUSIVE: Mutex<()> = Mutex::new(());

#[test]
fn large_display_lists_cross_processes_without_retaining_handles() {
    use ipc_channel::ipc::IpcOneShotServer;
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    const SERVER: &str = "WALDEN_TEST_DISPLAY_PIPE";
    const ROUNDS: u8 = 64;
    const BYTES: usize = 384 * 1024;
    let _lock = EXCLUSIVE.lock().unwrap();

    // Run the producer in a different process. A same-process channel will
    // miss handle ownership errors when endpoints change processes.
    if let Ok(name) = std::env::var(SERVER) {
        let sender = IpcSender::<IpcSharedMemory>::connect(name).unwrap();
        let send = |id| sender.send(IpcSharedMemory::from_byte(id, BYTES)).unwrap();
        send(0);
        let before = resources().0;
        for id in 1..=ROUNDS {
            send(id);
        }
        let after = resources().0;
        assert!(after <= before + 8, "sender handles: {before} -> {after}");
        return;
    }

    let before = resources().0;
    let (server, name) = IpcOneShotServer::<IpcSharedMemory>::new().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "large_display_lists_cross_processes_without_retaining_handles",
        ])
        .env(SERVER, name)
        .spawn()
        .unwrap();
    let (done, finished) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let (receiver, first) = server.accept().unwrap();
        assert_eq!(first.len(), BYTES);
        for id in 1..=ROUNDS {
            let bytes = receiver.recv().unwrap();
            assert_eq!(bytes.len(), BYTES);
            // Discard alternating frames just as the compositor can do for
            // closed tabs. Validate data integrity on the remaining frames.
            if id % 2 == 1 {
                assert!(bytes.iter().all(|b| *b == id));
            }
        }
        done.send(()).unwrap();
    });
    if finished.recv_timeout(Duration::from_secs(15)).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        panic!("a transferência de desenhos não terminou");
    }
    reader.join().unwrap();
    assert!(child.wait().unwrap().success());
    drop(child);
    let after = resources().0;
    assert!(after <= before + 8, "receiver handles: {before} -> {after}");
}

#[test]
fn closing_a_session_with_pending_and_completed_reads() {
    // A completed read may still have a notification in the completion port.
    let _lock = EXCLUSIVE.lock().unwrap();
    for _ in 0..16 {
        let mut receivers = IpcReceiverSet::new().unwrap();
        let (ready, delivered) = channel::<u8>().unwrap();
        let (waiting, idle) = channel::<u8>().unwrap();
        receivers.add(delivered).unwrap();
        receivers.add(idle).unwrap();
        ready.send(1).unwrap();
        drop(receivers);
        drop((ready, waiting));
    }
}

fn resources() -> (u32, u64) {
    let mut count = 0;
    let mut memory = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: both calls read aggregate counters of this test process only.
    // The writable EX2 structure extends the base structure accepted by Windows.
    unsafe {
        let me = GetCurrentProcess();
        assert_ne!(GetProcessHandleCount(me, &mut count), 0);
        assert_ne!(
            GetProcessMemoryInfo(me, (&raw mut memory).cast(), memory.cb),
            0
        );
    }
    (count, memory.SharedCommitUsage)
}

#[test]
fn receiving_frames_and_reply_channels_releases_their_handles() {
    let _lock = EXCLUSIVE.lock().unwrap();
    let (tx, rx) = channel::<(IpcSharedMemory, IpcSender<u8>)>().unwrap();
    let (reply, result) = channel::<u8>().unwrap();
    let transfer = |n: u8| {
        let pixels = IpcSharedMemory::from_byte(n, 64 * 1024);
        tx.send((pixels, reply.clone())).unwrap();
        let (frame, ack) = rx.recv().unwrap();
        assert_eq!(frame.len(), 64 * 1024);
        ack.send(frame[frame.len() - 1]).unwrap();
        assert_eq!(result.recv().unwrap(), n);
    };
    transfer(0);
    let before = resources();
    for n in 0..=u8::MAX {
        transfer(n);
    }
    let after = resources();
    eprintln!("handles and shared commit (bytes): {before:?} -> {after:?}");
    // Leave room for runtime bookkeeping, never for per-message growth.
    assert!(after.0 <= before.0 + 8, "unreleased IPC handles");
    assert!(after.1 <= before.1 + 1_048_576, "unreleased frame memory");
}
