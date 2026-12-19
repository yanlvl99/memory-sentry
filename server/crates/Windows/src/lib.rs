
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

// PROCESSOR_ARCHITECTURE_* values, not IMAGE_FILE_MACHINE_* constants.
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

/// Detached children must not inherit installer pipes.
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

/// Grandchildren (a restarted Spotify) must not inherit this handle, or the
/// output file stays locked and undeletable after setup exits.
pub fn make_non_inheritable(handle: *mut c_void) {
    const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;
    if !handle.is_null() && handle as isize != -1 {
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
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

pub fn image_path_matches(actual: &Path, expected_path: &Path) -> bool {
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

/// Terminate installed instances; any survivor is an error.
pub fn force_terminate_installed_process(installed_exe: &Path) -> Result<(), String> {
    for id in installed_processes(installed_exe)? {
        if !memleash::terminate(id, 1, Duration::from_secs(3))
            .map_err(|error| format!("Could not terminate PID {}: {error}", id.pid))?
        {
            return Err(format!("Memory Sentry PID {} did not exit after forced termination.", id.pid));
        }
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
    // The mutex name is a stable cross-version identifier.
    let name: Vec<u16> = "Local\\MemorySentry-Companion".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { SetLastError(0); }
    let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr()) };
    if handle.is_null() {
        return Err(format!("Could not create single-instance mutex (Win32 error {}).", unsafe { GetLastError() }));
    }
    if unsafe { GetLastError() } == 183 {
        unsafe { CloseHandle(handle); }
        return Err("Memory Sentry is already running for this Windows session.".to_string());
    }
    Ok(SingleInstanceGuard { handle })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_arch_supported() {
        // Wrong constant family would misreport the architecture.
        let arch = native_arch().expect("native architecture is readable");
        assert!(
            arch == "x64" || arch == "arm64",
            "unexpected native architecture: {arch}"
        );
    }

    #[test]
    fn installer_discovery_direct() {
        let own = std::env::current_exe().expect("current exe");
        let found = installed_processes(&own).expect("own discovery");
        assert!(found.iter().all(|id| id.pid != std::process::id()));
        assert!(force_terminate_installed_process(Path::new(r"C:\MemorySentryTest\no-such-server.exe")).is_ok());
        assert!(installed_processes(Path::new("..")).is_err());
        // Unreadable System: fail closed.
        assert!(installed_processes(Path::new(r"C:\Windows\System32\System")).is_err());
    }

    #[test]
    fn installer_spares_namesake() {
        if std::env::var_os("MSS_INSTALLER_CHILD").is_some() {
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        let base = std::env::temp_dir().join(format!("mss-installer-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let spawn = |dir: &str| {
            let dir = base.join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("MemorySentry.exe");
            std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
            let child = std::process::Command::new(&exe).args(["installer_spares_namesake", "--exact"]).env("MSS_INSTALLER_CHILD", "1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
            (exe, child)
        };
        let (installed, mut installed_child) = spawn("installed");
        let (_, mut namesake) = spawn("elsewhere");
        let result = force_terminate_installed_process(&installed);
        let installed_gone = installed_child.try_wait().unwrap().is_some();
        let namesake_alive = namesake.try_wait().unwrap().is_none();
        let _ = namesake.kill();
        let _ = namesake.wait();
        let _ = installed_child.kill();
        let _ = installed_child.wait();
        let _ = std::fs::remove_dir_all(&base);
        result.expect("installed copy terminates, no survivor");
        assert!(installed_gone && namesake_alive, "gone={installed_gone} namesake={namesake_alive}");
    }

    #[test]
    fn image_path_match_normalizes() {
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
