
#![cfg(windows)]

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetHandleInformation, SetLastError, ERROR_ALREADY_EXISTS,
    HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::SystemInformation::{
    GetNativeSystemInfo, OSVERSIONINFOEXW, PROCESSOR_ARCHITECTURE_AMD64,
    PROCESSOR_ARCHITECTURE_ARM64, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex};

/// Detached children must not inherit installer pipes.
pub fn detach_stdio_from_children() {
    unsafe {
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(which);
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

pub fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    let status = unsafe {
        BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
    };
    if status != 0 {
        return Err(format!("BCryptGenRandom failed with NTSTATUS 0x{:08X}", status as u32));
    }
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn native_arch() -> Result<String, String> {
    let mut info = SYSTEM_INFO::default();
    unsafe { GetNativeSystemInfo(&mut info) };
    Ok(match unsafe { info.Anonymous.Anonymous.wProcessorArchitecture } {
        PROCESSOR_ARCHITECTURE_AMD64 => "x64".to_string(),
        PROCESSOR_ARCHITECTURE_ARM64 => "arm64".to_string(),
        other => format!("unsupported (0x{other:04X})"),
    })
}

pub fn detect_supported_client_os() -> Result<(&'static str, u32), String> {
    let mut info = OSVERSIONINFOEXW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOEXW>() as u32,
        ..Default::default()
    };
    let status = unsafe { RtlGetVersion((&mut info as *mut OSVERSIONINFOEXW).cast()) };
    if status != 0 {
        return Err(format!("RtlGetVersion returned NTSTATUS 0x{:08X}", status as u32));
    }
    // Only debug builds accept Windows Server; shipped builds reject it.
    // This is not Server support.
    #[cfg(not(feature = "debug-tools"))]
    if info.wProductType != 1 {
        return Err("Windows Server editions are not supported".to_string());
    }
    if info.dwMajorVersion != 10 || info.dwMinorVersion != 0 || info.dwBuildNumber < 10_240 {
        return Err("unsupported Windows version".to_string());
    }
    #[cfg(feature = "debug-tools")]
    if info.wProductType != 1 {
        return Ok(("Windows Server (debug build)", info.dwBuildNumber));
    }
    if info.dwBuildNumber >= 22_000 {
        Ok(("Windows 11", info.dwBuildNumber))
    } else {
        Ok(("Windows 10", info.dwBuildNumber))
    }
}

fn file_version(path: &Path) -> Option<String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut()) };
    if size == 0 || size > 1024 * 1024 { return None; }
    let mut data = vec![0u8; size as usize];
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 { return None; }
    let root: Vec<u16> = "\\".encode_utf16().chain(std::iter::once(0)).collect();
    let mut info: *mut c_void = std::ptr::null_mut();
    let mut length = 0u32;
    if unsafe { VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut length) } == 0 || info.is_null() || length < 24 { return None; }
    // VS_FIXEDFILEINFO: signature, then file version MS/LS at offsets 8/12.
    let read = |offset: usize| unsafe { info.cast::<u8>().add(offset).cast::<u32>().read_unaligned() };
    if read(0) != 0xFEEF_04BD { return None; }
    let (ms, ls) = (read(8), read(12));
    let version = format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff);
    (version != "0.0.0.0").then_some(version)
}

/// Spotify version from the running client's executable, for issue reports
/// when the host object carries none. Only the version leaves this module:
/// no path, no PID. Cached by process identity, so a hit costs no syscall
/// and the version is the one actually running.
pub fn spotify_version(processes: &[memleash::ScannedProcess]) -> Option<String> {
    static CACHE: Mutex<Option<(memleash::ProcessId, String)>> = Mutex::new(None);
    if let Ok(cache) = CACHE.lock() {
        if let Some((id, version)) = &*cache {
            if processes.iter().any(|process| process.info.id == *id) { return Some(version.clone()); }
        }
    }
    for process in processes {
        let Ok(path) = memleash::image_path(process.info.id) else { continue };
        if !path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Spotify.exe")) { continue; }
        let Some(version) = file_version(&path) else { continue };
        if let Ok(mut cache) = CACHE.lock() { *cache = Some((process.info.id, version.clone())); }
        return Some(version);
    }
    None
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
    handle: HANDLE,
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
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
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
    fn file_version_reads_real_executable() {
        let version = file_version(Path::new(r"C:\Windows\explorer.exe")).expect("explorer.exe carries a file version");
        assert_eq!(version.split('.').count(), 4, "{version}");
        assert!(version.split('.').all(|part| part.parse::<u32>().is_ok()), "{version}");
        assert_eq!(file_version(Path::new(r"C:\Windows\no-such-file.exe")), None);
        assert_eq!(spotify_version(&[]), None);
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
