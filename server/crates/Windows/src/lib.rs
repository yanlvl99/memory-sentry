//! Win32 primitives the server still owns: window-state classification, the installer's
//! process enumeration, and setup helpers. Discovery, command lines, memory counters,
//! working-set mutation, window enumeration, foreground and audio detection live in the
//! MemLeash library; nothing here changes another process's limits.

// The entire crate is Windows-only (raw kernel32/psapi/user32 FFI plus std::os::windows). Off
// Windows it compiles to an empty crate, mirroring the previous `#[cfg(windows)] mod platform`.
#![cfg(windows)]

use std::ffi::c_void;
use std::path::Path;

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_TERMINATE: u32 = 0x0001;
const ERROR_NO_MORE_FILES: u32 = 18;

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
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CreateMutexW(attributes: *mut c_void, initial_owner: i32, name: *const u16) -> Handle;
    fn ReleaseMutex(handle: Handle) -> i32;
    fn QueryFullProcessImageNameW(process: Handle, flags: u32, exe_name: *mut u16, size: *mut u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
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

#[repr(C)]
#[derive(Clone, Copy)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: i32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

// PROCESSENTRY32W is 568 bytes on 64-bit Windows. Process32First rejects a mismatched dwSize,
// so an incorrect layout silently enumerates zero processes and the forced stop becomes a no-op.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<ProcessEntry32W>() == 568);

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

fn open_process(pid: u32, access: u32) -> Result<Handle, String> {
    let handle = unsafe { OpenProcess(access, 0, pid) };
    if handle.is_null() {
        return Err(format!("OpenProcess({pid}) failed with Win32 error {}", last_error()));
    }
    Ok(handle)
}

/// The window that best represents the process: the largest one the user can see,
/// then the largest minimized one, then the largest hidden one.
fn largest_window(list: &[memleash::WindowCandidate]) -> Option<&memleash::WindowCandidate> {
    list.iter()
        .filter(|window| window.on_screen && !window.iconic)
        .max_by_key(|window| window.area)
        .or_else(|| {
            list.iter()
                .filter(|window| window.iconic)
                .max_by_key(|window| window.area)
        })
        .or_else(|| list.iter().max_by_key(|window| window.area))
}

/// Window state plus the window that represents it. A minimized window is still
/// visible and carries IsIconic, a tray-hidden window is neither visible nor cloaked
/// but still has a size. "Foreground" additionally requires something of Spotify to be
/// on screen: after a tray hide the shell can hand focus to a leftover window of the
/// same process, and trusting the process id alone would keep reporting foreground.
pub fn classify_windows(
    candidates: &[memleash::WindowCandidate],
    is_foreground: bool,
) -> (&'static str, Option<&memleash::WindowCandidate>) {
    if candidates.is_empty() {
        return ("window-not-found", None);
    }
    if is_foreground && candidates.iter().any(|window| window.on_screen) {
        return ("foreground", largest_window(candidates));
    }
    if candidates.iter().any(|window| window.on_screen && !window.iconic) {
        return ("background-visible", largest_window(candidates));
    }
    if candidates.iter().any(|window| window.iconic) {
        return ("minimized", largest_window(candidates));
    }
    ("hidden", largest_window(candidates))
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

/// Collects every process entry in one Toolhelp snapshot. Both walk paths (the discovery and the
/// forced-stop one) enumerate the same list, so the snapshot open/first/next loop lives here once.
/// A failed snapshot or enumeration step is an Err; an empty process list is an empty Vec.
fn process_entries() -> Result<Vec<ProcessEntry32W>, String> {
    let toolhelp = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if toolhelp.is_null() || toolhelp as isize == -1 {
        return Err(format!(
            "Could not snapshot the process list (Win32 error {}).",
            last_error()
        ));
    }
    let mut entry = ProcessEntry32W {
        dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
        cnt_usage: 0,
        th32_process_id: 0,
        th32_default_heap_id: 0,
        th32_module_id: 0,
        cnt_threads: 0,
        th32_parent_process_id: 0,
        pc_pri_class_base: 0,
        dw_flags: 0,
        sz_exe_file: [0; 260],
    };
    if unsafe { Process32FirstW(toolhelp, &mut entry) } == 0 {
        let error = last_error();
        unsafe { CloseHandle(toolhelp); }
        if error == ERROR_NO_MORE_FILES {
            return Ok(Vec::new());
        }
        return Err(format!("Could not enumerate processes (Win32 error {error})."));
    }
    let mut entries = Vec::new();
    loop {
        entries.push(entry);
        if unsafe { Process32NextW(toolhelp, &mut entry) } == 0 {
            break;
        }
    }
    unsafe { CloseHandle(toolhelp); }
    Ok(entries)
}

pub fn process_matches_executable(pid: u32, expected_path: &Path) -> bool {
    let Ok(handle) = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return false; };
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    let queried = unsafe {
        QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length)
    } != 0;
    unsafe { CloseHandle(handle); }
    if !queried || length == 0 || length as usize > buffer.len() { return false; }

    let actual = String::from_utf16_lossy(&buffer[..length as usize]);
    let expected = expected_path.canonicalize().unwrap_or_else(|_| expected_path.to_path_buf());
    let normalize = |value: &str| value.replace('/', "\\").trim_start_matches(r"\\?\").to_ascii_lowercase();
    normalize(&actual) == normalize(&expected.to_string_lossy())
}

/// PIDs of running processes whose image path matches `installed_exe`, excluding this process.
/// A failed snapshot or enumeration is reported as `Err` so it can never masquerade as "nothing
/// to stop".
pub fn installed_process_pids(installed_exe: &Path) -> Result<Vec<u32>, String> {
    let mut pids = Vec::new();
    let self_pid = std::process::id();
    for entry in process_entries()? {
        let pid = entry.th32_process_id;
        if pid != self_pid && process_matches_executable(pid, installed_exe) {
            pids.push(pid);
        }
    }
    Ok(pids)
}

/// Terminate every running instance of the installed server executable, waiting briefly for
/// each to exit. Never touches this process. Returns Err if enumeration fails or a process still
/// survives, so callers can refuse to replace a locked executable.
pub fn force_terminate_installed_process(installed_exe: &Path) -> Result<(), String> {
    for pid in installed_process_pids(installed_exe)? {
        let handle = open_process(pid, PROCESS_TERMINATE)?;
        if unsafe { TerminateProcess(handle, 1) } == 0 {
            let error = last_error();
            unsafe { CloseHandle(handle); }
            return Err(format!("TerminateProcess({pid}) failed with Win32 error {error}"));
        }
        unsafe { WaitForSingleObject(handle, 3000); }
        unsafe { CloseHandle(handle); }
    }
    let survivors = installed_process_pids(installed_exe)?;
    if survivors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Memory Sentry process(es) {:?} survived forced termination.",
            survivors
        ))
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
    fn classify_windows_separates_tray_hidden_from_minimized_and_visible() {
        let window = |on_screen: bool, iconic: bool, area: i64| memleash::WindowCandidate {
            pid: 10,
            hwnd: 1,
            title: "Spotify".to_string(),
            on_screen,
            iconic,
            area,
        };
        assert_eq!(
            classify_windows(&[window(false, false, 1_920_000)], false).0,
            "hidden"
        );
        assert_eq!(
            classify_windows(&[window(true, true, 1_920_000)], false).0,
            "minimized"
        );
        assert_eq!(
            classify_windows(&[window(true, false, 1_920_000)], false).0,
            "background-visible"
        );
        assert_eq!(
            classify_windows(&[window(true, false, 1_920_000)], true).0,
            "foreground"
        );
        assert_eq!(classify_windows(&[], false).0, "window-not-found");
        // A leftover window of the same process holding focus must not pretend the
        // app is still in the foreground when nothing of it is on screen.
        assert_eq!(
            classify_windows(&[window(false, false, 1_920_000)], true).0,
            "hidden"
        );
        // Any window that is really on screen wins over a hidden main window.
        assert_eq!(
            classify_windows(
                &[window(false, false, 1_920_000), window(true, false, 100)],
                false
            )
            .0,
            "background-visible"
        );
        assert_eq!(
            classify_windows(&[window(false, false, 100), window(false, false, 9_000)], false)
                .1
                .map(|found| found.area),
            Some(9_000)
        );
    }

}
