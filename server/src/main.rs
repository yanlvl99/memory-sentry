//! Command-line entry point for the Memory Sentry server.
//!
//! Windows 10 and Windows 11 desktop editions only. The platform-independent
//! policy remains testable cross-platform, but Win32 operations fail closed off Windows.

#[cfg(windows)]
mod Runtime;

use memory_sentry_core::episode;
use memory_sentry_core::{faults_since, MemoryPressure, ProcessRole};

#[cfg(windows)]
fn log_setup_failure(error: &str) {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return; };
    let log_path = std::path::PathBuf::from(local)
        .join("MemorySentryForSpicetify")
        .join("logs")
        .join("setup.log");
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let _ = Runtime::append_log_line(&log_path, &format!("[{timestamp}] [SETUP] {error}"));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.first().map(String::as_str) == Some("--version") {
        println!("Memory Sentry server {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.first().map(String::as_str) == Some("--self-test") {
        match run_self_test() {
            Ok(()) => println!("Memory Sentry core self-test passed. This command does not change process memory."),
            Err(error) => {
                eprintln!("Memory Sentry core self-test failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }

    #[cfg(not(windows))]
    {
        let _ = args;
        eprintln!("Memory Sentry supports Windows 10 and Windows 11 desktop editions only.");
        std::process::exit(2);
    }

    #[cfg(windows)]
    {
        let result = match args.as_slice() {
            [command] if command == "--check-os" => Runtime::check_supported_os(),
            [] => Runtime::run_monitor(),
            [command] if command == "--monitor" => Runtime::run_monitor(),
            [command] if command == "--launch" => Runtime::launch_monitor(),
            [command] if command == "--pre-uninstall" => Runtime::pre_uninstall(),
            [command] if command == "--restore-limits" => Runtime::restore_limits_command(),
            [command, app_dir] if command == "--configure" => Runtime::configure_install(app_dir),
            [command, new_exe] if command == "--swap" => Runtime::swap_server(new_exe),
            _ => Err("Unknown arguments. Supported commands: --version, --self-test, --check-os, --monitor, --launch, --swap <new-server-exe>, --configure <custom-app-folder>, --pre-uninstall, --restore-limits.".to_string()),
        };
        if let Err(error) = result {
            let first = args.first().map(String::as_str);
            if first == Some("--configure") {
                log_setup_failure(&error);
            }
            eprintln!("Memory Sentry: {error}");
            std::process::exit(1);
        }
    }
}

fn run_self_test() -> Result<(), String> {
    // Fault counter delta, including 32-bit wraparound.
    if faults_since(100, 150) != 50 {
        return Err("faults_since normal delta wrong".to_string());
    }
    if faults_since(u32::MAX as u64 - 100, 100) != 201 {
        return Err("faults_since wraparound delta wrong".to_string());
    }

    // Episode policy: minimized under normal pressure trims and caps once;
    // foreground releases; active audio is never touched.
    let renderer = episode::Process {
        id: episode::ProcessId { pid: 2, creation_time: 7 },
        role: ProcessRole::Renderer,
        audio_active: false,
    };
    let mut policy = episode::Policy::new(episode::Config::default());
    let observe = |policy: &mut episode::Policy, now_ms, window, processes: &[episode::Process]| {
        policy.observe(episode::Observation {
            now_ms,
            window,
            pressure: MemoryPressure::Normal,
            processes,
        })
    };
    if !observe(&mut policy, 0, episode::WindowState::Minimized, &[renderer]).is_empty() {
        return Err("episode acted before the background delay".to_string());
    }
    let actions = observe(&mut policy, 10_000, episode::WindowState::Minimized, &[renderer]);
    if !matches!(actions.as_slice(), [episode::Action::TrimAndCap { .. }]) {
        return Err(format!("episode minimized action wrong: {actions:?}"));
    }
    let actions = observe(&mut policy, 11_000, episode::WindowState::Foreground, &[renderer]);
    if actions != [episode::Action::ReleaseAll] {
        return Err(format!("episode foreground release wrong: {actions:?}"));
    }
    let audio = episode::Process { audio_active: true, ..renderer };
    if !observe(&mut policy, 20_000, episode::WindowState::Minimized, &[audio]).is_empty()
        || !observe(&mut policy, 30_000, episode::WindowState::Minimized, &[audio]).is_empty()
    {
        return Err("episode touched active audio".to_string());
    }
    Ok(())
}
