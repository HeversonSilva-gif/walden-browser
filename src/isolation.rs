//! Additional Windows process mitigations for Servo's script and layout workers.
//! These flags deliberately leave JIT enabled. They cannot restrict filesystem
//! or network access like a full AppContainer sandbox.
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessMitigationPolicy, ProcessChildProcessPolicy,
    ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, SetProcessMitigationPolicy,
};

pub fn configure_libraries() -> std::io::Result<()> {
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    let exe = std::env::current_exe()?;
    if exe.file_name().is_some_and(|n| n == "WaldenApp.exe") {
        // SAFETY: this process is starting, before any of Servo's worker threads.
        if unsafe {
            SetDefaultDllDirectories(
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        // Only the packaged media plugins may be discovered here. The developer
        // executable still uses the SDK configured by ambiente.ps1.
        for name in [
            "GST_PLUGIN_PATH",
            "GST_PLUGIN_PATH_1_0",
            "GST_PLUGIN_SYSTEM_PATH",
            "GST_PLUGIN_SYSTEM_PATH_1_0",
        ] {
            // SAFETY: on Windows before starting the event loop or worker threads.
            unsafe {
                std::env::set_var(name, "");
            }
        }
    }
    Ok(())
}

pub fn restrict_content() -> std::io::Result<()> {
    // The three structures in the SDK each contain a single 32-bit Flags union.
    // Preserve stronger inherited restrictions, then read the effective policy.
    for (policy, required) in [
        (ProcessChildProcessPolicy, 1u32),       // NoChildProcessCreation
        (ProcessExtensionPointDisablePolicy, 1), // DisableExtensionPoints
        (ProcessImageLoadPolicy, 3),             // NoRemoteImages | NoLowMandatoryLabelImages
    ] {
        let get = || {
            let mut flags = 0u32;
            // SAFETY: own process, exact DWORD size and a writable backing value.
            let ok = unsafe {
                GetProcessMitigationPolicy(
                    GetCurrentProcess(),
                    policy,
                    (&raw mut flags).cast(),
                    size_of::<u32>(),
                )
            };
            if ok == 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(flags)
            }
        };
        let flags = get()? | required;
        // SAFETY: flags and policy refer to matching Win32 structures above.
        if unsafe {
            SetProcessMitigationPolicy(policy, (&raw const flags).cast(), size_of::<u32>())
        } == 0
            || get()? & required != required
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}
