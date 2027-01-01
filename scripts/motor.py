"""Prepare pinned engine sources locally, leaving Cargo's registry untouched.
Only modified files need the Walden changes. The source archive is verified
before extraction on both cache hits and downloads.
"""
from hashlib import sha256
import os
from pathlib import Path
import tarfile
from tempfile import TemporaryDirectory
from urllib.request import urlopen

if __package__:
    from . import quadros
else:
    import quadros

ROOT = Path(__file__).resolve().parents[1]
MOTOR = ROOT / ".tools" / "motor"
CARGO = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))

SCRIPT = "servo-script-0.9.0"
HASH = "3fc8f877264cb7ff9371003223bbca36fee826d06a0c5937c930af57f3c95208"

# Servo's cache, web storage and query adapter must use the same rusqlite.
# Only their manifest version constraints change. Retain the upstream
# feature flags and build the supported bundled SQLite (RUSTSEC-2026-0459).
SQLITE_CONSUMERS = {
    "servo-net-0.9.0": "4e4a81cdfd98a2462d0aa61223048c4a33cced3839b14f63034b988c8173456f",
    "servo-storage-0.9.0": "2fc6c232d334f194f9f0bfbea355182a8c0b38348feee0ffdf6f526aeb8982df",
    "sea-query-rusqlite-0.8.0": "1ec6038023c8517c623e5bf9606b3c54d40bc8296bb6b2986040428dd84deddd",
}
SQLITE_PATCH = {"Cargo.toml": [
    ('[dependencies.rusqlite]\nversion = "0.38"',
     '[dependencies.rusqlite]\nversion = "=0.43.0"'),
]}

# An early cancellation can arrive after publishing the response channel but
# before spawning the body reader. Signal that channel as the reader would.
# Otherwise wait_for_response waits forever on a sender it owns itself.
NET_PATCH = SQLITE_PATCH | {"http_loader.rs": [
    ("""    if cancellation_listener.cancelled() {
        return Response::network_error(NetworkError::LoadCancelled);
    }""",
     """    if cancellation_listener.cancelled() {
        let _ = done_sender.send(Data::Cancelled);
        return Response::network_error(NetworkError::LoadCancelled);
    }"""),
]}

# ipc-channel (MIT OR Apache-2.0). A completed overlapped read may still have
# its packet in the completion port when CancelIoEx returns ERROR_NOT_FOUND.
# A receiver set owns its reads until its existing drain loop consumes those
# packets. Leave the separate, non-IOCP reader path unchanged.
IPC = "ipc-channel-0.23.2"
IPC_HASH = "65bc10d8e621bb8225c07c04b8e650c4a1b35fff5de8f5ede8facc6c795e5fcc"
NOT_FOUND = "                assert!(error.code() == ERROR_NOT_FOUND.to_hresult());"
RECOVER_HANDLES = "    fn recover_handles(&mut self) -> Result<(), WinError> {"
IPC_PATCH = {
    "src/platform/windows/mod.rs": [
        (RECOVER_HANDLES, RECOVER_HANDLES + """
        // Walden: the sender has already transferred these handles into
        // this process. Wrap them exactly once in get_message, otherwise
        // the extra copies keep whole video mappings alive until exit.
        // Only a receiver moved to another process requires recovery.
        if self.target_process_id == *CURRENT_PROCESS_ID {
            return Ok(());
        }
"""),
        (NOT_FOUND, NOT_FOUND + """

                // Walden: a completed IOCP operation can already be queued.
                // Keep the reader until OsIpcReceiverSet::drop drains it.
                if self.entry_id.is_some() {
                    return;
                }"""),
        # Walden (AppContainer): a content process inside an AppContainer
        # runs at low integrity and cannot open the medium-integrity UI
        # process with PROCESS_DUP_HANDLE, so it cannot transfer handles into
        # it. Whenever opening the server fails (the content process is
        # always inside the container since Frente A Entrega 2), send the
        # local handle values instead and let the receiver recover
        # them from this process: recover_handles already duplicates from
        # target_process_id, and the existing gate activates exactly for
        # messages whose target is not the receiver. The source objects are
        # kept alive on purpose (one kernel handle leaked per message until
        # exit) so the receiver can still duplicate them.
        ("""        let (server_h, server_pid) = if !shared_memory_regions.is_empty() || !ports.is_empty() {
            self.get_pipe_server_process_handle_and_pid()?
        } else {
            (WinHandle::invalid(), 0)
        };""",
         """        let (server_h, server_pid) = if !shared_memory_regions.is_empty() || !ports.is_empty() {
            match self.get_pipe_server_process_handle_and_pid() {
                Ok(result) => result,
                Err(_) => (WinHandle::invalid(), *CURRENT_PROCESS_ID),
            }
        } else {
            (WinHandle::invalid(), 0)
        };"""),
        ("""        for ref shmem in shared_memory_regions {
            // shmem.handle, shmem.length
            let mut remote_handle = dup_handle_to_process(&shmem.handle, &server_h)?;
            oob.shmem_handles
                .push((remote_handle.take_raw().0 as _, shmem.length as u64));
        }""",
         """        for shmem in shared_memory_regions {
            // shmem.handle, shmem.length
            let length = shmem.length;
            let local_handle = shmem.handle.as_raw().0 as _;
            let remote_handle = if server_h.is_valid() {
                let mut remote_handle = dup_handle_to_process(&shmem.handle, &server_h)?;
                remote_handle.take_raw().0 as _
            } else {
                // Walden (PoC AppContainer): keep only the section handle
                // alive until the receiver recovers it. The view is unmapped
                // now (the receiver maps its own); dropping the region would
                // also close the handle the receiver still needs.
                unsafe { UnmapViewOfFile(shmem.view_handle) };
                let mut region = shmem;
                region.view_handle.Value = core::ptr::null_mut();
                std::mem::forget(region);
                local_handle
            };
            oob.shmem_handles.push((remote_handle, length as u64));
        }"""),
        ("""                OsIpcChannel::Sender(s) => {
                    let mut raw_remote_handle = move_handle_to_process(s.handle, &server_h)?;
                    oob.channel_handles
                        .push(raw_remote_handle.take_raw().0 as _);
                },""",
         """                OsIpcChannel::Sender(s) => {
                    // Walden (PoC AppContainer): without a server handle,
                    // send the local value and keep the sender alive until
                    // the receiver recovers it (leaks one handle until exit).
                    let local_handle = s.handle.as_raw().0 as _;
                    let raw_remote_handle = if server_h.is_valid() {
                        let mut raw_remote_handle = move_handle_to_process(s.handle, &server_h)?;
                        raw_remote_handle.take_raw().0 as _
                    } else {
                        std::mem::forget(s);
                        local_handle
                    };
                    oob.channel_handles.push(raw_remote_handle);
                },"""),
        ("""                    let handle = r.reader.into_inner().handle.take();
                    let mut raw_remote_handle = move_handle_to_process(handle, &server_h)?;
                    oob.channel_handles
                        .push(raw_remote_handle.take_raw().0 as _);""",
         """                    let handle = r.reader.into_inner().handle.take();
                    // Walden (PoC AppContainer): same local-value fallback as
                    // above; the handle leaks until the receiver recovers it.
                    let local_handle = handle.as_raw().0 as _;
                    let raw_remote_handle = if server_h.is_valid() {
                        let mut raw_remote_handle = move_handle_to_process(handle, &server_h)?;
                        raw_remote_handle.take_raw().0 as _
                    } else {
                        std::mem::forget(handle);
                        local_handle
                    };
                    oob.channel_handles.push(raw_remote_handle);"""),
        ("""                let (server_h, server_pid) = if server_h.is_valid() {
                    (server_h, server_pid)
                } else {
                    self.get_pipe_server_process_handle_and_pid()?
                };

                // Put the receiver in the OOB data
                let handle = receiver.reader.into_inner().handle.take();
                let mut raw_receiver_handle = move_handle_to_process(handle, &server_h)?;
                oob.big_data_receiver_handle =
                    Some((raw_receiver_handle.take_raw().0 as _, data.len() as u64));
                oob.target_process_id = server_pid;""",
         """                let (server_h, server_pid) = if server_h.is_valid() {
                    (server_h, server_pid)
                } else {
                    // Walden (PoC AppContainer): fall back to receiver-side
                    // recovery like the sends above.
                    match self.get_pipe_server_process_handle_and_pid() {
                        Ok(result) => result,
                        Err(_) => (WinHandle::invalid(), *CURRENT_PROCESS_ID),
                    }
                };

                // Put the receiver in the OOB data
                let handle = receiver.reader.into_inner().handle.take();
                // Walden (PoC AppContainer): same local-value fallback.
                let local_handle = handle.as_raw().0 as _;
                let raw_receiver_handle = if server_h.is_valid() {
                    let mut raw_receiver_handle = move_handle_to_process(handle, &server_h)?;
                    raw_receiver_handle.take_raw().0 as _
                } else {
                    std::mem::forget(handle);
                    local_handle
                };
                oob.big_data_receiver_handle = Some((raw_receiver_handle, data.len() as u64));
                oob.target_process_id = server_pid;"""),
        # Walden (AppContainer): a pipe created inside an AppContainer must
        # live in the session-local namespace, so the content process names
        # its own channels under \\.\pipe\LOCAL\ (reproduced on Windows 11:
        # without it, creating a channel inside the container returns
        # 0x80070005). Names rebuilt from a bootstrap id (OsIpcSender::connect)
        # keep the plain form.
        (r"""pub fn channel() -> Result<(OsIpcSender, OsIpcReceiver), WinError> {
    let pipe_id = make_pipe_id();
    let pipe_name = make_pipe_name(&pipe_id);""",
         r"""pub fn channel() -> Result<(OsIpcSender, OsIpcReceiver), WinError> {
    let pipe_id = make_pipe_id();
    // Walden (AppContainer): a named pipe created inside an AppContainer
    // must live in the session-local namespace, so the content process
    // names its own channels under \\.\pipe\LOCAL\. Names rebuilt from a
    // bootstrap id (OsIpcSender::connect) keep the plain form.
    let pipe_name = make_pipe_name(&pipe_id, in_appcontainer());"""),
        (r"""    let receiver = OsIpcReceiver::new_named(&pipe_name)?;
    let sender = OsIpcSender::connect_named(&pipe_name)?;""",
         r"""    let receiver = OsIpcReceiver::new_named(&pipe_name, None)?;
    let sender = OsIpcSender::connect_named(&pipe_name)?;"""),
        # Walden (AppContainer): only the IpcOneShotServer bootstrap pipe
        # carries a security descriptor that includes the content container
        # (D:(A;;GA;;;SY)(A;;GA;;;<user sid>)(A;;GRGW;;;<container sid>),
        # published by the UI process as WALDEN_IPC_SERVER_SDDL); without it
        # the content process is denied (0x80070005) and the UI waits in
        # accept() forever. Every other pipe keeps the default descriptor.
        (r"""    pub fn new() -> Result<(OsIpcOneShotServer, String), WinError> {
        let pipe_id = make_pipe_id();
        let pipe_name = make_pipe_name(&pipe_id);
        let receiver = OsIpcReceiver::new_named(&pipe_name)?;
        Ok((OsIpcOneShotServer { receiver }, pipe_id.to_string()))
    }""",
         r"""    pub fn new() -> Result<(OsIpcOneShotServer, String), WinError> {
        let pipe_id = make_pipe_id();
        let pipe_name = make_pipe_name(&pipe_id, false);
        // Walden (AppContainer): only this bootstrap pipe carries a security
        // descriptor that includes the content AppContainer, and only when
        // the UI process publishes one (WALDEN_IPC_SERVER_SDDL):
        // D:(A;;GA;;;SY)(A;;GA;;;<user sid>)(A;;GRGW;;;<container sid>).
        let security_attributes = walden_server_security_attributes()?;
        let receiver = OsIpcReceiver::new_named(&pipe_name, security_attributes)?;
        Ok((OsIpcOneShotServer { receiver }, pipe_id.to_string()))
    }"""),
        # Walden: make_pipe_name gained the local_namespace flag; names
        # rebuilt from a bootstrap id (OsIpcSender::connect) keep the plain
        # form (the call site must pass the new argument, E0061).
        (r"""        let pipe_name = make_pipe_name(&Uuid::parse_str(&name).unwrap());""",
         r"""        let pipe_name = make_pipe_name(&Uuid::parse_str(&name).unwrap(), false);"""),
        (r"""    fn new_named(pipe_name: &CString) -> Result<OsIpcReceiver, WinError> {
        unsafe {
            // create the pipe server
            let handle = create_duplex(pipe_name)?;""",
         r"""    fn new_named(
        pipe_name: &CString,
        security_attributes: Option<windows::Win32::Security::SECURITY_ATTRIBUTES>,
    ) -> Result<OsIpcReceiver, WinError> {
        unsafe {
            // create the pipe server
            let handle = create_duplex(pipe_name, security_attributes)?;"""),
        (r"""    fn connect_named(pipe_name: &CString) -> Result<OsIpcSender, WinError> {
        unsafe {
            let handle = create_duplex(pipe_name)?;""",
         r"""    fn connect_named(pipe_name: &CString) -> Result<OsIpcSender, WinError> {
        unsafe {
            let handle = create_duplex(pipe_name, None)?;"""),
        (r"""unsafe fn create_duplex(pipe_name: &CString) -> Result<HANDLE, WinError> {
    CreateFileA(
        PCSTR::from_raw(pipe_name.as_ptr() as *const u8),
        FILE_GENERIC_WRITE.0 | FILE_GENERIC_READ.0,
        FILE_SHARE_MODE(0),
        None, // lpSecurityAttributes
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        None,
    )
    .or_else(|_| {
        CreateNamedPipeA(
            PCSTR::from_raw(pipe_name.as_ptr() as *const u8),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
            // 1 max instance of this pipe
            1,
            // out/in buffer sizes
            0,
            PIPE_BUFFER_SIZE as u32,
            0, // default timeout for WaitNamedPipe (0 == 50ms as default)
            None,
        )
    })
}""",
         r"""unsafe fn create_duplex(
    pipe_name: &CString,
    security_attributes: Option<windows::Win32::Security::SECURITY_ATTRIBUTES>,
) -> Result<HANDLE, WinError> {
    CreateFileA(
        PCSTR::from_raw(pipe_name.as_ptr() as *const u8),
        FILE_GENERIC_WRITE.0 | FILE_GENERIC_READ.0,
        FILE_SHARE_MODE(0),
        None, // lpSecurityAttributes
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        None,
    )
    .or_else(|_| {
        // Walden (AppContainer): the IpcOneShotServer bootstrap pipe is
        // created with the security descriptor published by the UI process
        // (WALDEN_IPC_SERVER_SDDL) so the content AppContainer can open it.
        // Every other pipe keeps the default descriptor.
        CreateNamedPipeA(
            PCSTR::from_raw(pipe_name.as_ptr() as *const u8),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
            // 1 max instance of this pipe
            1,
            // out/in buffer sizes
            0,
            PIPE_BUFFER_SIZE as u32,
            0, // default timeout for WaitNamedPipe (0 == 50ms as default)
            security_attributes
                .as_ref()
                .map(|sa| sa as *const windows::Win32::Security::SECURITY_ATTRIBUTES),
        )
    })
}"""),
        (r"""fn make_pipe_name(pipe_id: &Uuid) -> CString {
    CString::new(format!("\\\\.\\pipe\\rust-ipc-{}", pipe_id)).unwrap()
}""",
         r"""fn make_pipe_name(pipe_id: &Uuid, local_namespace: bool) -> CString {
    let prefix = if local_namespace {
        "\\\\.\\pipe\\LOCAL\\rust-ipc-"
    } else {
        "\\\\.\\pipe\\rust-ipc-"
    };
    CString::new(format!("{}{}", prefix, pipe_id)).unwrap()
}

// Walden (AppContainer): does this process run inside an AppContainer? The
// content process checks its own token (TokenIsAppContainer) instead of an
// environment flag, so the choice cannot be spoiled by inherited state.
// Bindings are hand-rolled (advapi32/kernel32): no new dependency and no new
// windows-crate feature.
fn in_appcontainer() -> bool {
    // Walden (AppContainer): the answer never changes during the process,
    // so query the token once and cache it (channel() calls this on every
    // channel creation).
    static IN_CONTAINER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IN_CONTAINER.get_or_init(|| {
        type RawHandle = *mut core::ffi::c_void;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_IS_APPCONTAINER: i32 = 29;
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
        fn GetTokenInformation(
            token: RawHandle,
            class: i32,
            info: *mut u8,
            length: u32,
            returned: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: RawHandle) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> RawHandle;
    }
    unsafe {
        let mut token: RawHandle = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut value: u32 = 0;
        let mut returned: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_IS_APPCONTAINER,
            (&raw mut value).cast(),
            std::mem::size_of::<u32>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        ok != 0 && value != 0
        }
    })
}

// Walden (AppContainer): the IpcOneShotServer bootstrap pipe is the only pipe
// that must be openable by the content AppContainer, and the default ACL
// denies it (0x80070005). When the UI process publishes an SDDL string
// (WALDEN_IPC_SERVER_SDDL), build it into SECURITY_ATTRIBUTES so the pipe
// grants full access to SYSTEM and to the running user and read/write to the
// content container: D:(A;;GA;;;SY)(A;;GA;;;<user sid>)(A;;GRGW;;;<container
// sid>). Every other pipe (channel(), connect paths) keeps the default
// descriptor. The conversion binding is hand-rolled:
// Win32_Security_Authorization is not in this crate's windows features.
fn walden_server_security_attributes(
) -> Result<Option<windows::Win32::Security::SECURITY_ATTRIBUTES>, WinError> {
    type RawHandle = *mut core::ffi::c_void;
    const SDDL_REVISION_1: u32 = 1;
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            stringsecuritydescriptor: *const u16,
            sdrevision: u32,
            securitydescriptor: *mut RawHandle,
            descriptorsize: *mut u32,
        ) -> i32;
    }
    let Some(sddl) = std::env::var("WALDEN_IPC_SERVER_SDDL")
        .ok()
        .filter(|sddl| !sddl.is_empty() && sddl.len() <= 4096)
    else {
        return Ok(None);
    };
    let wide: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
    let mut descriptor: RawHandle = std::ptr::null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(WinError::from_thread());
        }
    }
    Ok(Some(windows::Win32::Security::SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<windows::Win32::Security::SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        // Walden: the descriptor memory is intentionally left alive — the
        // bootstrap server is created once per process and the kernel copies
        // the descriptor during CreateNamedPipeA (no double free).
        bInheritHandle: false.into(),
    }))
}"""),
    ],
}

# Walden (Frente A, Entrega 2): the content process is launched inside an
# AppContainer by default. servo-constellation has no spawn hook for the
# token, so the Windows spawn gains one, plus a self-contained launch module
# with hand-rolled bindings (no new dependency, no manifest or lockfile
# change for this crate).
CONSTELLATION = "servo-constellation-0.9.0"
CONSTELLATION_HASH = "6adad68f2692691a0e4ac3db314c3b9128aa7db3d9720974bb192d7582589323"

SPAWN_OLD = """    #[allow(clippy::zombie_processes)]
    let child = child_process
        .spawn()
        .expect("Failed to start unsandboxed child process!");

    let (_receiver, sender) = server.accept().expect("Server failed to accept.");
    sender.send(content)?;

    Ok(crate::process_manager::Process::Unsandboxed(child))
}"""

SPAWN_NEW = """    // Walden: the content process is born inside its AppContainer by
    // default (Frente A, Entrega 2); see the walden_appcontainer module at
    // the end of this file. There is no environment gate anymore: a failed
    // container launch fails the whole process.
    #[allow(clippy::zombie_processes)]
    let process = crate::process_manager::Process::Sandboxed(
        crate::sandboxing::walden_appcontainer::spawn_in_appcontainer(
            std::path::Path::new(child_process.get_program()),
            &token,
        )
        .expect("Failed to start the AppContainer content process!"),
    );

    let (_receiver, sender) = {
        // Walden: the content process may fail to reach the bootstrap channel
        // (for example when the install-folder grant could not be applied and
        // the AppContainer cannot read the binary). Bound the wait and surface
        // the failure through the spawn result instead of hanging the UI in
        // accept() forever.
        let (accepted_tx, accepted_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = accepted_tx.send(server.accept());
        });
        match accepted_rx
            .recv_timeout(std::time::Duration::from_secs(30))
        {
            Ok(Ok(accepted)) => accepted,
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                return Err(ipc_channel::IpcError::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "conteúdo não se conectou ao canal da interface (tempo limite)",
                )))
            },
        }
    };
    sender.send(content)?;

    Ok(process)
}"""

# The module below type-checks against windows-sys 0.61 for the MSVC target
# with layout and constant assertions (Frente A validation record).
WALDEN_APPCONTAINER = r'''// Walden: the content process is born inside its AppContainer by default
// (Frente A, Entrega 2). Compiled only on Windows; bindings are hand-rolled
// so servo-constellation gains no new dependency; layouts and constants
// mirror windows-sys 0.61 (checked by the Frente A validation).
#[cfg(target_os = "windows")]
pub mod walden_appcontainer {
    #![allow(non_camel_case_types, non_snake_case, unsafe_code)]

    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    type BOOL = i32;
    type DWORD = u32;
    type HANDLE = *mut core::ffi::c_void;
    type HRESULT = i32;
    type HMODULE = *mut core::ffi::c_void;
    type LPCVOID = *const core::ffi::c_void;
    type LPCWSTR = *const u16;
    type LPPROC_THREAD_ATTRIBUTE_LIST = *mut core::ffi::c_void;
    type LPVOID = *mut core::ffi::c_void;
    type LPWSTR = *mut u16;
    type PSID = *mut core::ffi::c_void;
    type SIZE_T = usize;

    const EXTENDED_STARTUPINFO_PRESENT: DWORD = 0x00080000;
    const PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES: usize = 0x00020009;

    /// AppContainer profile for content processes. Alphanumeric plus
    /// periods, at most 64 characters. Must match the profile used by
    /// the content process (src/isolation.rs) and the validation script.
    const PROFILE_NAME: &str = "Walden.Conteudo";
    /// Named capabilities granted to the content process. Kept minimal:
    /// outbound network for the fetch and image cache threads. System DLLs,
    /// fonts and the D3D11/DXGI GPU path need no named capability — they
    /// carry default ALL APPLICATION PACKAGES ACEs. The install and
    /// GStreamer plugin folders are granted read/execute (never write) by
    /// scripts/validar_appcontainer.ps1; IPC travels through inherited
    /// handles and the ipc-channel recovery path. LPAC is not adopted: the
    /// lpac* grant set cannot be mapped without the Windows validation,
    /// and LPAC denies exactly the ALL APPLICATION PACKAGES ACEs that
    /// Servo 0.9.0 rendering relies on.
    const CAPABILITY_NAMES: [&str; 1] = ["internetClient"];

    #[repr(C)]
    struct SID_AND_ATTRIBUTES {
        Sid: PSID,
        Attributes: DWORD,
    }

    #[repr(C)]
    struct SECURITY_CAPABILITIES {
        AppContainerSid: PSID,
        Capabilities: *mut SID_AND_ATTRIBUTES,
        CapabilityCount: DWORD,
        Reserved: DWORD,
    }

    #[repr(C)]
    struct STARTUPINFOW {
        cb: DWORD,
        lpReserved: LPWSTR,
        lpDesktop: LPWSTR,
        lpTitle: LPWSTR,
        dwX: DWORD,
        dwY: DWORD,
        dwXSize: DWORD,
        dwYSize: DWORD,
        dwXCountChars: DWORD,
        dwYCountChars: DWORD,
        dwFillAttribute: DWORD,
        dwFlags: DWORD,
        wShowWindow: u16,
        cbReserved2: u16,
        lpReserved2: *mut u8,
        hStdInput: HANDLE,
        hStdOutput: HANDLE,
        hStdError: HANDLE,
    }

    #[repr(C)]
    struct STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW,
        lpAttributeList: LPPROC_THREAD_ATTRIBUTE_LIST,
    }

    #[repr(C)]
    struct PROCESS_INFORMATION {
        hProcess: HANDLE,
        hThread: HANDLE,
        dwProcessId: DWORD,
        dwThreadId: DWORD,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateProcessW(
            lpapplicationname: LPCWSTR,
            lpcommandline: LPWSTR,
            lpprocessattributes: LPCVOID,
            lpthreadattributes: LPCVOID,
            binherithandles: BOOL,
            dwcreationflags: DWORD,
            lpenvironment: LPCVOID,
            lpcurrentdirectory: LPCWSTR,
            lpstartupinfo: *const STARTUPINFOW,
            lpprocessinformation: *mut PROCESS_INFORMATION,
        ) -> BOOL;
        fn InitializeProcThreadAttributeList(
            lpattributelist: LPPROC_THREAD_ATTRIBUTE_LIST,
            dwattributecount: DWORD,
            dwflags: DWORD,
            lpsize: *mut SIZE_T,
        ) -> BOOL;
        fn UpdateProcThreadAttribute(
            lpattributelist: LPPROC_THREAD_ATTRIBUTE_LIST,
            dwflags: DWORD,
            attribute: usize,
            lpvalue: LPVOID,
            cbsize: SIZE_T,
            lppreviousvalue: LPVOID,
            lpreturnsize: *mut SIZE_T,
        ) -> BOOL;
        fn DeleteProcThreadAttributeList(lpattributelist: LPPROC_THREAD_ATTRIBUTE_LIST);
        fn CloseHandle(hobject: HANDLE) -> BOOL;
        fn GetLastError() -> DWORD;
        fn LoadLibraryW(lplibfilename: LPCWSTR) -> HMODULE;
        fn GetProcAddress(
            hmodule: HMODULE,
            lpprocname: *const u8,
        ) -> Option<unsafe extern "system" fn() -> isize>;
    }

    type DeriveCapabilitySidsFromNameFn = unsafe extern "system" fn(
        LPCWSTR,
        *mut *mut SID_AND_ATTRIBUTES,
        *mut DWORD,
        *mut *mut SID_AND_ATTRIBUTES,
        *mut DWORD,
    ) -> BOOL;

    type DeriveAppContainerSidFromAppContainerNameFn = unsafe extern "system" fn(
        LPCWSTR,
        *mut PSID,
    ) -> HRESULT;

    type CreateAppContainerProfileFn = unsafe extern "system" fn(
        LPCWSTR,
        LPCWSTR,
        LPCWSTR,
        *const SID_AND_ATTRIBUTES,
        DWORD,
        *mut PSID,
    ) -> HRESULT;

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Resolves a Win32 function from a DLL at run time. Keeps the pinned
    /// crate free of import-library requirements for the two security APIs.
    unsafe fn load_function(library: &str, name: &[u8]) -> Result<*mut core::ffi::c_void, String> {
        let module = LoadLibraryW(wide(library).as_ptr());
        if module.is_null() {
            return Err(format!(
                "LoadLibraryW({library}) failed (GetLastError={})",
                GetLastError()
            ));
        }
        match GetProcAddress(module, name.as_ptr()) {
            Some(function) => Ok(function as *mut core::ffi::c_void),
            None => Err(format!(
                "GetProcAddress({library}, {}) failed",
                String::from_utf8_lossy(&name[..name.len() - 1])
            )),
        }
    }

    /// Derives the SIDs of the named capabilities. The API also allocates
    /// group SIDs that the launch never uses; both allocations outlive the
    /// process on purpose (a few hundred bytes per content-process spawn)
    /// because the launch must not risk a double free.
    fn derive_capability_sids(names: &[&str]) -> Result<Vec<SID_AND_ATTRIBUTES>, String> {
        let derive: DeriveCapabilitySidsFromNameFn = unsafe {
            load_function(
                "api-ms-win-security-base-l1-2-2.dll",
                b"DeriveCapabilitySidsFromName\0",
            )
        }
        .map(|function| unsafe { core::mem::transmute(function) })?;
        let mut derived = Vec::new();
        for name in names {
            let mut groups: *mut SID_AND_ATTRIBUTES = core::ptr::null_mut();
            let mut group_count: DWORD = 0;
            let mut sids: *mut SID_AND_ATTRIBUTES = core::ptr::null_mut();
            let mut sid_count: DWORD = 0;
            let status = unsafe {
                derive(
                    wide(name).as_ptr(),
                    &mut groups,
                    &mut group_count,
                    &mut sids,
                    &mut sid_count,
                )
            };
            // A API devolve BOOL, não HRESULT: sucesso é valor diferente de
            // zero (confirmado em Windows 11 — uma chamada bem-sucedida lê
            // hr=0x00000001 no teste isolado do mantenedor).
            if status == 0 {
                return Err(format!(
                    "DeriveCapabilitySidsFromName({name}) failed (GetLastError={})",
                    unsafe { GetLastError() }
                ));
            }
            if sids.is_null() || sid_count == 0 {
                return Err(format!(
                    "DeriveCapabilitySidsFromName({name}) returned no SID"
                ));
            }
            unsafe {
                derived.extend(
                    core::slice::from_raw_parts(sids, sid_count as usize)
                        .iter()
                        .map(|sid| SID_AND_ATTRIBUTES {
                            Sid: sid.Sid,
                            Attributes: 0,
                        }),
                );
            }
        }
        Ok(derived)
    }

    /// Derives the AppContainer SID (S-1-15-2-…) from the profile name.
    /// DeriveCapabilitySidsFromName yields capability SIDs (S-1-15-3-…)
    /// and cannot stand in for the container SID — CreateProcessW rejects
    /// the wrong SID with error 4250 (confirmed on Windows 11). The API
    /// lives in KernelBase, with Userenv as the fallback; the returned SID
    /// is allocated by the API and, like the capability SIDs, outlives the
    /// process on purpose (the launch must not risk a double free).
    fn derive_container_sid(name: &str) -> Result<PSID, String> {
        let mut loaded = Err(String::from(
            "DeriveAppContainerSidFromAppContainerName not available",
        ));
        for library in ["KernelBase.dll", "Userenv.dll"] {
            match unsafe { load_function(library, b"DeriveAppContainerSidFromAppContainerName\0") }
            {
                Ok(function) => {
                    loaded = Ok(function);
                    break;
                }
                Err(error) => loaded = Err(error),
            }
        }
        let derive: DeriveAppContainerSidFromAppContainerNameFn =
            loaded.map(|function| unsafe { core::mem::transmute(function) })?;
        let mut sid: PSID = core::ptr::null_mut();
        let status = unsafe { derive(wide(name).as_ptr(), &mut sid) };
        if status != 0 || sid.is_null() {
            return Err(format!(
                "DeriveAppContainerSidFromAppContainerName({name}) failed (hr=0x{status:08x})"
            ));
        }
        Ok(sid)
    }

    /// Creates the container profile that provides the AppContainer storage
    /// folders. An existing profile returns an error and is ignored: the SID
    /// below is derived from the name either way, and the child probes report
    /// the effective container state on the validation machine.
    fn create_profile(capabilities: &[SID_AND_ATTRIBUTES]) {
        let create: CreateAppContainerProfileFn =
            match unsafe { load_function("userenv.dll", b"CreateAppContainerProfile\0") } {
                Ok(function) => unsafe { core::mem::transmute(function) },
                Err(_) => return,
            };
        let mut sid: PSID = core::ptr::null_mut();
        let status = unsafe {
            create(
                wide(PROFILE_NAME).as_ptr(),
                wide(PROFILE_NAME).as_ptr(),
                wide("Walden: processo de conteudo isolado").as_ptr(),
                capabilities.as_ptr(),
                capabilities.len() as DWORD,
                &mut sid,
            )
        };
        let _ = status;
    }

    /// Launches this same executable as a content process inside an
    /// AppContainer and returns the child process id. Like the sandboxed
    /// platforms, the caller keeps no child process handle.
    pub fn spawn_in_appcontainer(exe: &Path, token: &str) -> Result<u32, String> {
        let mut capabilities = derive_capability_sids(&CAPABILITY_NAMES)?;
        create_profile(&capabilities);
        let container_sid = derive_container_sid(PROFILE_NAME)?;

        let security_capabilities = SECURITY_CAPABILITIES {
            AppContainerSid: container_sid,
            Capabilities: capabilities.as_mut_ptr(),
            CapabilityCount: capabilities.len() as DWORD,
            Reserved: 0,
        };

        // SAFETY: the attribute list, the security capabilities and the
        // command line all outlive the call, and no handle is inherited.
        unsafe { create_process_in_container(exe, token, &security_capabilities) }
    }

    unsafe fn create_process_in_container(
        exe: &Path,
        token: &str,
        security_capabilities: &SECURITY_CAPABILITIES,
    ) -> Result<u32, String> {
        // Two-call pattern: the first call only reports the required size.
        let mut size: SIZE_T = 0;
        InitializeProcThreadAttributeList(core::ptr::null_mut(), 2, 0, &mut size);
        let mut list_buffer = vec![0u64; size.div_ceil(8)];
        let attribute_list = list_buffer.as_mut_ptr().cast::<core::ffi::c_void>();
        if InitializeProcThreadAttributeList(attribute_list, 2, 0, &mut size) == 0 {
            return Err(format!(
                "InitializeProcThreadAttributeList failed (GetLastError={})",
                GetLastError()
            ));
        }
        if UpdateProcThreadAttribute(
            attribute_list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            (security_capabilities as *const SECURITY_CAPABILITIES)
                .cast_mut()
                .cast::<core::ffi::c_void>(),
            core::mem::size_of::<SECURITY_CAPABILITIES>(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        ) == 0
        {
            DeleteProcThreadAttributeList(attribute_list);
            return Err(format!(
                "UpdateProcThreadAttribute failed (GetLastError={})",
                GetLastError()
            ));
        }

        let startup_info = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: core::mem::size_of::<STARTUPINFOEXW>() as DWORD,
                ..core::mem::zeroed()
            },
            lpAttributeList: attribute_list,
        };
        let mut process_info: PROCESS_INFORMATION = core::mem::zeroed();
        let mut command_line = wide(&format!(
            "\"{}\" --content-process {}",
            exe.display(),
            token
        ));
        let ok = CreateProcessW(
            core::ptr::null(),
            command_line.as_mut_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT,
            core::ptr::null(),
            core::ptr::null(),
            &startup_info as *const STARTUPINFOEXW as *const STARTUPINFOW,
            &mut process_info,
        );
        DeleteProcThreadAttributeList(attribute_list);
        if ok == 0 {
            return Err(format!(
                "CreateProcessW failed (GetLastError={})",
                GetLastError()
            ));
        }
        CloseHandle(process_info.hThread);
        CloseHandle(process_info.hProcess);
        Ok(process_info.dwProcessId)
    }
}
'''

CONSTELLATION_PATCH = {
    "sandboxing.rs": [
        (SPAWN_OLD, SPAWN_NEW),
        (
            """    let path_to_self = env::current_exe().expect("Failed to get current executor.");
    let mut child_process = process::Command::new(path_to_self);
    setup_common(&mut child_process, token);""",
            """    let path_to_self = env::current_exe().expect("Failed to get current executor.");
    let mut child_process = process::Command::new(path_to_self);
    // Walden: the AppContainer launch below borrows the original token,
    // so the command receives a copy (otherwise the value moved here is
    // borrowed again by spawn_in_appcontainer: E0382).
    setup_common(&mut child_process, token.clone());""",
        ),
        (
            "impl CommandMethods for process::Command {",
            WALDEN_APPCONTAINER + "\nimpl CommandMethods for process::Command {",
        ),
    ],
    # Walden: a falha de início do processo de conteúdo chega como SendError
    # de get_or_create_event_loop_for_new_pipeline (o timeout de 30 s), não de
    # Pipeline::spawn. handle_send_error a ignora (pipeline ainda não
    # registrado) e a aba fica em branco; avise o embedder direto, como um
    # panic faria.
    "constellation.rs": [
        (
            """        let event_loop = match self.get_or_create_event_loop_for_new_pipeline(
            webview_id,
            parent_pipeline_id,
            &load_data,
            is_private,
        ) {
            Ok(event_loop) => event_loop,
            Err(error) => return self.handle_send_error(new_pipeline_id, error),
        };""",
            """        let event_loop = match self.get_or_create_event_loop_for_new_pipeline(
            webview_id,
            parent_pipeline_id,
            &load_data,
            is_private,
        ) {
            Ok(event_loop) => event_loop,
            Err(error) => {
                // Walden: the pipeline is not registered yet, so
                // handle_send_error would ignore this error and the tab
                // would stay blank. Notify the embedder directly instead.
                self.constellation_to_embedder_proxy
                    .send(ConstellationToEmbedderMsg::Panic(
                        webview_id,
                        format!("Content process did not start ({error})"),
                        None,
                    ));
                return;
            },
        };""",
        ),
    ],
}

# Servo 0.9 already sends SetThrottled when WebView.hide/show is called, even
# to a pending load. Feed that same state to the Document visibility algorithm.
# Retain Servo's original timing entries, deduplication and trusted DOM events.
VISIBILITY = """    pub(crate) fn sync_page_visibility(&self, cx: &mut JSContext) {
        let visibility = if self.window.throttled() || !self.is_fully_active() {
            DocumentVisibilityState::Hidden
        } else {
            DocumentVisibilityState::Visible
        };
        self.update_visibility_state(cx, visibility);
    }

"""
ANCHOR = "    /// <https://html.spec.whatwg.org/multipage/#visibility-state>\n    fn update_visibility_state("
PATCH = {
    # Each XHR controller owns a separate IPC sender on Windows. Forget the
    # completed operation and drop its sender before dispatching any events
    # that can reopen the same XHR. Keep response data and generation checks.
    "dom/xmlhttprequest/xmlhttprequest.rs": [
        ("self.controller.safe_borrow_mut(cx.no_gc()).ignore();\n\n                " + tail,
         "std::mem::take(&mut *self.controller.safe_borrow_mut(cx.no_gc())).ignore();\n\n                " + tail)
        for tail in ("// Part of step 11, send()", "self.discard_subsequent_responses();")
    ] + [
        ("self.controller.safe_borrow_mut(no_gc).abort();",
         "std::mem::take(&mut *self.controller.safe_borrow_mut(no_gc)).abort();"),
    ],
    "dom/document/document.rs": [
        ("document.update_visibility_state(cx, DocumentVisibilityState::Visible);",
         "document.sync_page_visibility(cx);"),
        (ANCHOR, VISIBILITY + ANCHOR),
    ],
    "event_loop/script_thread.rs": [
        ("self.handle_set_throttled_msg(pipeline_id, throttled)",
         "self.handle_set_throttled_msg(cx, pipeline_id, throttled)"),
        ("fn handle_set_throttled_msg(&self, pipeline_id: PipelineId, throttled: bool)",
         "fn handle_set_throttled_msg(&self, cx: &mut JSContext, pipeline_id: PipelineId, throttled: bool)"),
        ("window.set_throttled(throttled);",
         "window.set_throttled(throttled);\n                window.Document().sync_page_visibility(cx);"),
        ("window.set_throttled(true);",
         "window.set_throttled(true);\n            document.sync_page_visibility(cx);"),
    ],
}


def archive(crate, checksum):
    filename = crate + ".crate"
    local = MOTOR / filename
    paths = [local, *(CARGO / "registry/cache").glob("*/" + filename)]
    for path in paths:
        if path.is_file() and sha256(path.read_bytes()).hexdigest() == checksum:
            return path
    name = crate.rsplit("-", 1)[0]
    url = f"https://static.crates.io/crates/{name}/{filename}"
    with urlopen(url, timeout=90) as response:
        data = response.read(16 * 1024 * 1024)
    if sha256(data).hexdigest() != checksum:
        raise ValueError(f"SHA-256 incorreto em {filename}")
    local.write_bytes(data)
    return local


def prepare(crate, checksum, changes):
    MOTOR.mkdir(parents=True, exist_ok=True)
    dest = MOTOR / crate
    if dest.is_symlink() or dest.is_junction():
        raise ValueError("Pasta inesperada para o motor")
    with tarfile.open(archive(crate, checksum), "r:gz") as package:
        if not dest.exists():
            with TemporaryDirectory(dir=MOTOR) as temp:
                package.extractall(temp, filter="data")
                (Path(temp) / crate).rename(dest)
        for rel, replacements in changes.items():
            original = package.extractfile(f"{crate}/{rel}").read().decode("utf-8")
            text = original
            for old, new in replacements:
                if text.count(old) != 1:
                    raise ValueError(f"Trecho ausente ou ambiguo em {rel}: {old}")
                text = text.replace(old, new)
            path = dest / rel
            if not path.resolve().is_relative_to(dest):
                raise ValueError(f"Caminho inesperado em {rel}")
            if path.read_bytes() != text.encode("utf-8"):
                path.write_bytes(text.encode("utf-8"))
    print(f"{crate} pronto em {dest}")


if __name__ == "__main__":
    for name, checksum in SQLITE_CONSUMERS.items():
        prepare(name, checksum, NET_PATCH if name == "servo-net-0.9.0" else SQLITE_PATCH)
    prepare(quadros.PAINT_PROTOCOL_CRATE, quadros.PAINT_PROTOCOL_SHA256, quadros.API_PATCH)
    prepare(quadros.PAINT, quadros.PAINT_HASH, quadros.PAINT_PATCH)
    prepare(SCRIPT, HASH, PATCH | quadros.SCRIPT_PATCH)
    prepare(IPC, IPC_HASH, IPC_PATCH)
    prepare(CONSTELLATION, CONSTELLATION_HASH, CONSTELLATION_PATCH)
