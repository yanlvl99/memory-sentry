//! Win32 primitives the server still owns: setup helpers (arch and OS
//! checks, single-instance lock, token generation). Discovery (including
//! the installer's process enumeration, image-path match and forced stop),
//! command lines, memory counters, working-set mutation, window
//! enumeration and classification, foreground and audio detection live in
//! the MemLeash library; nothing here changes another process's limits.

// The entire crate is Windows-only (raw kernel32/psapi/user32 FFI plus std::os::windows). Off
// Windows it compiles to an empty crate, mirroring the previous `#[cfg(windows)] mod platform`.
#![cfg(windows)]

use std::ffi::c_void;
use std::path::Path;
use std::time::Duration;

type Handle = *mut c_void;

#[repr(C)]
struct RtlOsVersionInfoExW {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform_id: u32,
    service_pack: [u16; 128],
    service_pack_major: u16,
    service_pack_minor: u16,
    suite_mask: u16,
    product_type: u8,
    reserved: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemInfo {
    processor_architecture: u16,
    reserved0: u16,
    page_size: u32,
    minimum_application_address: usize,
    maximum_application_address: usize,
    active_processor_mask: usize,
    number_of_processors: u32,
    processor_type: u32,
    allocation_granularity: u32,
    processor_level: u16,
    processor_revision: u16,
}

// GetNativeSystemInfo fills wProcessorArchitecture with the PROCESSOR_ARCHITECTURE_* values
// (not the IMAGE_FILE_MACHINE_* PE-header constants): AMD64 is 9 and ARM64 is 12.
const PROCESSOR_ARCHITECTURE_AMD64: u16 = 9;
const PROCESSOR_ARCHITECTURE_ARM64: u16 = 12;

#[link(name = "kernel32")]
extern "system" {
    fn CloseHandle(handle: Handle) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CreateMutexW(attributes: *mut c_void, initial_owner: i32, name: *const u16) -> Handle;
    fn ReleaseMutex(handle: Handle) -> i32;
    fn GetStdHandle(which: i32) -> Handle;
    fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> i32;
    fn GetNativeSystemInfo(info: *mut SystemInfo);
}

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptGenRandom(algorithm: Handle, buffer: *mut u8, length: u32, flags: u32) -> i32;
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(info: *mut RtlOsVersionInfoExW) -> i32;
}

#[derive(Clone, Debug)]
pub struct ProcessRow {
    pub pid: u32,
    pub ppid: u32,
    pub cmd: String,
    pub role: String,
    pub identity: String,
    pub sub_label: Option<String>,
    pub creation: u64,
    pub cpu_time_ms: f64,
    pub cpu_percent: Option<f64>,
    pub working_set_mb: Option<f64>,
    pub private_working_set_mb: Option<f64>,
    pub private_mb: Option<f64>,
    pub page_fault_count: Option<u64>,
    pub page_faults_delta: Option<u64>,
    // Faults per second for the exact window this row's delta was taken over, stamped by whichever
    // sampler advanced the baseline. Keeping the rate next to the delta stops a later consumer from
    // dividing it by a different (wider) window.
    pub page_faults_per_sec: Option<f64>,
    pub error_code: i32,
    /// Live audio session on this process at scan time. The episode policy
    /// never trims or caps it; role alone does not say this, since the
    /// audio-service tokens classify Audio without a session.
    pub audio_active: bool,
    /// Principal process (command line without a `--type` switch) at scan
    /// time; its window decides the window state. An unreadable command
    /// line is not principal.
    pub is_main: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub processes: Vec<ProcessRow>,
    // Wall-clock ms when the producer captured these counters. CPU percentages must divide by the age
    // of the instant the values were OBSERVED, not the moment the main loop drained the channel, so the
    // capture thread stamps this once per snapshot before sending it.
    pub captured_at_ms: u64,
}

fn last_error() -> u32 {
    unsafe { GetLastError() }
}

/// Clear the inherit flag on our stdout/stderr so a detached child we spawn (the monitor) does not
/// inherit the installer custom action's output pipe. Without this, the child keeps the pipe's write
/// end open after the parent exits, so the waiting custom action never sees EOF and the setup hangs.
pub fn detach_stdio_from_children() {
    const STD_OUTPUT_HANDLE: i32 = -11;
    const STD_ERROR_HANDLE: i32 = -12;
    const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;
    unsafe {
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(which);
            if !handle.is_null() && handle as isize != -1 {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

pub fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    let status = unsafe {
        BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, 0x0000_0002)
    };
    if status != 0 {
        return Err(format!("BCryptGenRandom failed with NTSTATUS 0x{:08X}", status as u32));
    }
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Returns the machine's native CPU architecture as "x64" or "arm64" (or a labeled unsupported
/// value). GetNativeSystemInfo reports the real hardware architecture even for an emulated process,
/// so this is the correct basis for rejecting a mismatched installer.
pub fn native_arch() -> Result<String, String> {
    let mut info = SystemInfo::default();
    unsafe { GetNativeSystemInfo(&mut info) };
    Ok(match info.processor_architecture {
        PROCESSOR_ARCHITECTURE_AMD64 => "x64".to_string(),
        PROCESSOR_ARCHITECTURE_ARM64 => "arm64".to_string(),
        other => format!("unsupported (0x{other:04X})"),
    })
}

pub fn detect_supported_client_os() -> Result<(&'static str, u32), String> {
    let mut info = RtlOsVersionInfoExW {
        size: std::mem::size_of::<RtlOsVersionInfoExW>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform_id: 0,
        service_pack: [0; 128],
        service_pack_major: 0,
        service_pack_minor: 0,
        suite_mask: 0,
        product_type: 0,
        reserved: 0,
    };
    let status = unsafe { RtlGetVersion(&mut info) };
    if status != 0 {
        return Err(format!("RtlGetVersion returned NTSTATUS 0x{:08X}", status as u32));
    }
    if info.product_type != 1 {
        return Err("Windows Server editions are not supported".to_string());
    }
    if info.major != 10 || info.minor != 0 || info.build < 10_240 {
        return Err("unsupported Windows version".to_string());
    }
    if info.build >= 22_000 {
        Ok(("Windows 11", info.build))
    } else {
        Ok(("Windows 10", info.build))
    }
}

fn image_path_matches(actual: &Path, expected_path: &Path) -> bool {
    let expected = expected_path
        .canonicalize()
        .unwrap_or_else(|_| expected_path.to_path_buf());
    let normalize = |value: &str| {
        value
            .replace('/', "\\")
            .trim_start_matches(r"\\?\")
            .to_ascii_lowercase()
    };
    normalize(&actual.to_string_lossy()) == normalize(&expected.to_string_lossy())
}

pub fn process_matches_executable(pid: u32, expected_path: &Path) -> bool {
    memleash::ProcessId::from_pid(pid)
        .and_then(memleash::image_path)
        .is_ok_and(|actual| image_path_matches(&actual, expected_path))
}

/// Running processes whose image path matches `installed_exe`, excluding this process.
/// Fail-closed: an unreadable same-name process or image path (other than exited/reused)
/// is an error, never "nothing to stop" while it may hold the executable and mutex.
fn installed_processes(installed_exe: &Path) -> Result<Vec<memleash::ProcessId>, String> {
    let exe_name = installed_exe
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} has no executable file name", installed_exe.display()))?;
    let discovery = memleash::find_by_name(exe_name).map_err(|error| error.to_string())?;
    if discovery.skipped > 0 {
        return Err(format!(
            "{} {exe_name} process(es) could not be read during installer discovery",
            discovery.skipped
        ));
    }
    let mut installed = Vec::new();
    for process in discovery.processes {
        let id = process.id;
        if id.pid == std::process::id() {
            continue;
        }
        match memleash::image_path(id) {
            Ok(actual) if image_path_matches(&actual, installed_exe) => installed.push(id),
            Ok(_) => {}
            Err(memleash::Error::ProcessGone { .. } | memleash::Error::PidReused { .. }) => {}
            Err(error) => {
                return Err(format!(
                    "Could not read the image path of {exe_name} PID {} during installer discovery: {error}",
                    id.pid
                ));
            }
        }
    }
    Ok(installed)
}

/// Terminate every running instance of the installed server, identity revalidated by
/// MemLeash on the terminating handle; a survivor is an error so callers refuse to
/// replace a locked executable. Never touches this process.
pub fn force_terminate_installed_process(installed_exe: &Path) -> Result<(), String> {
    for id in installed_processes(installed_exe)? {
        memleash::terminate(id, 1, Duration::from_secs(3))
            .map_err(|error| format!("Could not terminate PID {}: {error}", id.pid))?;
    }
    let survivors = installed_processes(installed_exe)?;
    if survivors.is_empty() {
        Ok(())
    } else {
        let pids: Vec<u32> = survivors.iter().map(|id| id.pid).collect();
        Err(format!("Memory Sentry process(es) {pids:?} survived forced termination."))
    }
}

pub struct SingleInstanceGuard {
    handle: Handle,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.handle);
            CloseHandle(self.handle);
        }
    }
}

pub fn acquire_single_instance() -> Result<SingleInstanceGuard, String> {
    // The mutex name is a stable cross-version identifier. Do not rename it: an older
    // build that is still running must keep new instances from starting a second monitor.
    let name: Vec<u16> = "Local\\MemorySentry-Companion".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { SetLastError(0); }
    let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr()) };
    if handle.is_null() {
        return Err(format!("Could not create single-instance mutex (Win32 error {}).", last_error()));
    }
    if last_error() == 183 {
        unsafe { CloseHandle(handle); }
        return Err("Memory Sentry is already running for this Windows session.".to_string());
    }
    Ok(SingleInstanceGuard { handle })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_arch_resolves_to_a_supported_64_bit_family() {
        // Guards the GetNativeSystemInfo mapping: comparing wProcessorArchitecture against the
        // wrong constant family (IMAGE_FILE_MACHINE_* instead of PROCESSOR_ARCHITECTURE_*) would
        // make every real machine look "unsupported" and wrongly block valid installs.
        let arch = native_arch().expect("native architecture is readable");
        assert!(
            arch == "x64" || arch == "arm64",
            "unexpected native architecture: {arch}"
        );
    }

    #[test]
    fn image_path_match_normalizes_case_slashes_and_verbatim_prefix() {
        let installed = Path::new(r"C:\Program Files\MemorySentry\MemorySentry.exe");
        for actual in [
            r"C:\Program Files\MemorySentry\MemorySentry.exe",
            r"c:\program files\memorysentry\memorysentry.exe",
            "C:/Program Files/MemorySentry/MemorySentry.exe",
            r"\\?\C:\Program Files\MemorySentry\MemorySentry.exe",
        ] {
            assert!(image_path_matches(Path::new(actual), installed), "{actual}");
        }
        assert!(!image_path_matches(
            Path::new(r"C:\Program Files\MemorySentry\Other.exe"),
            installed
        ));
        assert!(!image_path_matches(
            Path::new(r"D:\Program Files\MemorySentry\MemorySentry.exe"),
            installed
        ));
    }

}
