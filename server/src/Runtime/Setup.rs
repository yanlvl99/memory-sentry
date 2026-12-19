
use super::*;
use memory_sentry_windows as windows;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

fn load_app_token(index_path: &Path) -> Option<String> {
    let source = fs::read_to_string(index_path).ok()?;
    let marker = "const MSS_TOKEN = '";
    let pos = source.find(marker)? + marker.len();
    let rest = &source[pos..];
    let end = rest.find('\'')?;
    let token = rest[..end].to_string();
    (token.len() >= 32 && token.bytes().all(|b| b.is_ascii_hexdigit())).then_some(token)
}

fn write_configured_app(index_path: &Path, token: &str) -> Result<(), String> {
    let source =
        fs::read_to_string(index_path).map_err(|e| format!("Custom App file is missing: {e}"))?;
    let updated = if source.contains("__MSS_TOKEN__") {
        replace_token_declaration(&source, token)?
    } else if load_app_token(index_path).as_deref() == Some(token) {
        source
    } else {
        return Err("The Custom App has no token placeholder and does not match the saved settings. Reinstall the signed-off package and retry.".to_string());
    };
    let temp = index_path.with_extension("js.tmp");
    fs::write(&temp, updated).map_err(|e| format!("Could not stage the Custom App: {e}"))?;
    replace_file(&temp, index_path)
}

fn replace_token_declaration(source: &str, token: &str) -> Result<String, String> {
    const DECLARATION: &str = "const MSS_TOKEN = '__MSS_TOKEN__'";
    let start = source.find(DECLARATION).ok_or_else(|| {
        "The Custom App holds the placeholder outside the token declaration. Reinstall the signed-off package and retry.".to_string()
    })?;
    let mut updated = String::with_capacity(source.len() + token.len());
    updated.push_str(&source[..start]);
    updated.push_str("const MSS_TOKEN = '");
    updated.push_str(token);
    updated.push('\'');
    updated.push_str(&source[start + DECLARATION.len()..]);
    Ok(updated)
}

fn expand_env_vars(value: &str) -> String {
    let mut expanded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                expanded.push_str(&rest[..start]);
                if let Some(replacement) = std::env::var_os(name) {
                    expanded.push_str(&replacement.to_string_lossy());
                }
                rest = &after[end + 1..];
            }
            _ => break,
        }
    }
    expanded.push_str(rest);
    expanded
}

fn registry_path_folders(hive: &str, key: &str) -> Vec<PathBuf> {
    let output = Command::new("reg")
        .args(["query", &format!("{hive}\\{key}"), "/v", "Path"])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut folders = Vec::new();
    for line in text.lines() {
        // `reg query` prints e.g. `    Path    REG_EXPAND_SZ    C:\...\bin;...`
        let Some(pos) = line.find("REG_") else {
            continue;
        };
        let value = line[pos..]
            .splitn(2, char::is_whitespace)
            .nth(1)
            .unwrap_or("")
            .trim();
        if value.is_empty() {
            continue;
        }
        folders.extend(std::env::split_paths(&expand_env_vars(value)));
    }
    folders
}

/// Checked locations feed the setup error message.
fn find_spicetify() -> (Option<PathBuf>, Vec<PathBuf>) {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // Registry PATH may be newer than this process copy.
    let mut folders: Vec<PathBuf> = std::env::var("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    for folder in registry_path_folders("HKCU", "Environment") {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    for folder in registry_path_folders(
        "HKLM",
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    ) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    for folder in folders {
        candidates.push(folder.join("spicetify.exe"));
        candidates.push(folder.join("spicetify"));
    }

    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let root = PathBuf::from(local);
        candidates.push(root.join("spicetify").join("spicetify.exe"));
        // WinGet exposes portable packages through a Links shim.
        candidates.push(
            root.join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("spicetify.exe"),
        );
        // WinGet package suffixes vary by version; sweep matching folders.
        let packages = root.join("Microsoft").join("WinGet").join("Packages");
        if let Ok(entries) = fs::read_dir(&packages) {
            for entry in entries.flatten() {
                if !entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("Spicetify.Spicetify_")
                {
                    continue;
                }
                let dir = entry.path();
                candidates.push(dir.join("spicetify.exe"));
                if let Ok(nested) = fs::read_dir(&dir) {
                    for sub in nested.flatten() {
                        let sub = sub.path();
                        if sub.is_dir() {
                            candidates.push(sub.join("spicetify.exe"));
                        }
                    }
                }
            }
        }
    }

    if let Some(roaming) = std::env::var_os("APPDATA") {
        candidates.push(
            PathBuf::from(roaming)
                .join("spicetify")
                .join("spicetify.exe"),
        );
    }

    if let Some(home) = std::env::var_os("USERPROFILE") {
        let home = PathBuf::from(home);
        for relative in [
            ".spicetify/spicetify.exe",
            "spicetify-cli/spicetify.exe",
            "scoop/apps/spicetify/current/spicetify.exe",
            "scoop/shims/spicetify.exe",
        ] {
            candidates.push(home.join(relative));
        }
    }

    let mut checked = Vec::new();
    for candidate in candidates {
        checked.push(candidate.clone());
        if candidate.is_file() {
            return (Some(candidate), checked);
        }
    }
    (None, checked)
}

fn configure_spicetify(app_name: &str) -> Result<PathBuf, String> {
    let (cli, checked) = find_spicetify();
    let cli = cli.ok_or_else(|| {
        let locations = checked
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            "Spicetify CLI was not found. Checked: {locations}. Install Spicetify for the same Windows user that runs Spotify, then rerun Memory Sentry Setup."
        )
    })?;
    let current = Command::new(&cli)
        .args(["config", "custom_apps"])
        .output()
        .map_err(|e| {
            format!(
                "Could not read Spicetify configuration using {}: {e}",
                cli.display()
            )
        })?;
    if !current.status.success() {
        return Err(format!(
            "Spicetify could not read its custom_apps configuration: {}",
            String::from_utf8_lossy(&current.stderr).trim()
        ));
    }
    let current_value = String::from_utf8_lossy(&current.stdout);
    let already_listed = current_value
        .split(|ch: char| ch == '|' || ch.is_whitespace() || ch == '=')
        .any(|item| item.eq_ignore_ascii_case(app_name));
    if !already_listed {
        let output = Command::new(&cli)
            .args(["config", "custom_apps", app_name])
            .output()
            .map_err(|e| format!("Could not register the Custom App with Spicetify: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "Spicetify could not register the Custom App: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }
    Ok(cli)
}

fn apply_spicetify(cli: &Path) -> Result<(), String> {
    let applied = Command::new(cli)
        .arg("apply")
        .output()
        .map_err(|e| format!("Could not run spicetify apply using {}: {e}", cli.display()))?;
    if !applied.status.success() {
        return Err(format!(
            "Spicetify apply failed (exit code {:?}): {}",
            applied.status.code(),
            String::from_utf8_lossy(&applied.stderr).trim()
        ));
    }
    Ok(())
}

fn stop_monitor_after_setup_failure(context: &str) -> String {
    match prepare_upgrade() {
        Ok(()) => format!("{context}; the server was stopped and working-set recovery was checked."),
        Err(cleanup_error) => format!("{context}; automatic cleanup could not be fully confirmed: {cleanup_error}. Keep the recovery files and retry Setup."),
    }
}

/// Pre-split app would duplicate the icon.
fn cleanup_legacy_custom_app(cli: &Path) {
    let removal = format!("{LEGACY_APP_NAME}-");
    let _ = Command::new(cli)
        .args(["config", "custom_apps", removal.as_str()])
        .output();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let legacy_dir = PathBuf::from(appdata)
            .join("spicetify")
            .join("CustomApps")
            .join(LEGACY_APP_NAME);
        if legacy_dir.exists() {
            let _ = fs::remove_dir_all(&legacy_dir);
        }
    }
}

pub fn configure_install(app_dir_arg: &str) -> Result<(), String> {
    let (os_name, build) = windows::detect_supported_client_os()?;
    // Reject mismatched-architecture installers.
    let built_arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let native_arch = windows::native_arch()?;
    if built_arch != native_arch {
        return Err(format!(
            "This Memory Sentry installer is built for {built_arch} PCs, but this machine is {native_arch}. Download and run the matching {native_arch} installer instead; nothing was changed."
        ));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let base = exe
        .parent()
        .ok_or("Could not determine installation directory")?
        .to_path_buf();
    let data = data_dir()?;
    let legacy = install_dir()?;
    let settings_path = data.join("settings.json");
    // Tolerate stray quotes/backslashes in caller paths.
    let app_dir = PathBuf::from(app_dir_arg.trim().trim_matches('"').trim_end_matches('\\'));
    let index_path = app_dir.join("index.js");
    if !index_path.is_file() || !app_dir.join("manifest.json").is_file() {
        return Err(
            "The Spicetify Custom App package is incomplete (index.js or manifest.json missing)."
                .to_string(),
        );
    }

    restore_legacy_node(&legacy, true)?;

    // Migrate before reading to keep configuration.
    migrate_legacy_layout()?;

    // One settings parser for setup and the monitor.
    let settings = settings_for_setup(&settings_path, || {
        load_app_token(&index_path).map(Ok).unwrap_or_else(windows::random_token)
    })?;
    write_configured_app(&index_path, &settings.token)?;
    write_settings(&settings_path, &settings)?;
    // API first: no startup race on first render.
    let cli = configure_spicetify(APP_NAME)?;
    cleanup_legacy_custom_app(&cli);
    if let Err(error) = launch_monitor() {
        return Err(stop_monitor_after_setup_failure(&format!(
            "Could not start the server before applying Spicetify: {error}"
        )));
    }
    if let Err(error) = apply_spicetify(&cli) {
        return Err(stop_monitor_after_setup_failure(&error));
    }
    if let Err(error) = register_startup(&exe) {
        return Err(stop_monitor_after_setup_failure(&format!(
            "Spicetify was applied, but current-user startup could not be registered: {error}"
        )));
    }
    cleanup_legacy_startup();
    println!("{APP_NAME} configured for {os_name} build {build}.");
    println!("Server: {}", base.display());
    println!("Dashboard: {}", app_dir.display());
    println!("Current-user startup is registered and the local API passed its health check. No telemetry is uploaded.");
    Ok(())
}

fn find_node() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("PATH") {
        for folder in std::env::split_paths(&path) {
            let candidate = folder.join("node.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn register_startup(exe: &Path) -> Result<(), String> {
    let value = format!("\"{}\" --launch", exe.display());
    let output = Command::new("reg.exe")
        .args([
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "Memory Sentry",
            "/t",
            "REG_SZ",
            "/d",
            &value,
            "/f",
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Could not register current-user startup: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Could not register Memory Sentry startup: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn unregister_startup() -> Result<(), String> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let query = Command::new("reg.exe")
        .args(["query", key, "/v", "Memory Sentry"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not inspect current-user startup registration: {e}"))?;
    if !query.success() {
        return Ok(());
    }
    let removed = Command::new("reg.exe")
        .args(["delete", key, "/v", "Memory Sentry", "/f"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not remove current-user startup registration: {e}"))?;
    if !removed.success() {
        return Err("Could not remove Memory Sentry from current-user startup. Uninstall stopped to avoid a broken startup entry.".to_string());
    }
    Ok(())
}

fn unregister_spicetify() -> Result<(), String> {
    let (Some(cli), _) = find_spicetify() else {
        return Ok(());
    };
    let removal = format!("{APP_NAME}-");
    let output = Command::new(&cli)
        .args(["config", "custom_apps", removal.as_str()])
        .output()
        .map_err(|e| format!("Could not remove the Memory Sentry Custom App registration: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Spicetify could not unregister the Custom App: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let apply = Command::new(&cli)
        .arg("apply")
        .output()
        .map_err(|e| format!("Could not apply the Spicetify configuration: {e}"))?;
    if !apply.status.success() {
        return Err(format!(
            "Could not apply the Spicetify removal: {}",
            String::from_utf8_lossy(&apply.stderr).trim()
        ));
    }
    Ok(())
}

// Legacy Node limits restore through the old helper before this server acts.
fn restore_legacy_node(legacy: &Path, cleanup_idle: bool) -> Result<(), String> {
    let helper = legacy.join("helper.js");
    if !legacy.join("working-set-backup.json").exists() {
        return if cleanup_idle && helper.exists() {
            cleanup_legacy_node_files(legacy)
        } else {
            Ok(())
        };
    }
    if !helper.is_file() {
        return Err("A legacy Node recovery backup exists but helper.js is missing. Restore the old limits before migrating; recovery data was preserved.".to_string());
    }
    stop_legacy_node_helper(legacy)?;
    let node = find_node().ok_or("A legacy Node recovery backup exists. Install Node.js 22+ temporarily so the old helper can restore limits, then rerun setup.")?;
    let result = Command::new(node)
        .arg(&helper)
        .arg("--restore-limits")
        .output()
        .map_err(|e| format!("Could not start legacy working-set recovery: {e}"))?;
    if !result.status.success() {
        return Err("The previous helper could not restore every working-set limit. Stopped and the recovery backup was preserved.".to_string());
    }
    cleanup_legacy_node_files(legacy)
}

pub fn prepare_upgrade() -> Result<(), String> {
    let program = program_dir()?;
    let data = data_dir()?;
    let legacy = install_dir()?;
    // Old layout may still hold settings.
    let settings_path = if data.join("settings.json").is_file() {
        data.join("settings.json")
    } else {
        legacy.join("settings.json")
    };

    restore_legacy_node(&legacy, false)?;

    // Ask a running instance of the server to restore limits and exit.
    if settings_path.is_file() {
        if let Ok(settings) = load_settings(&settings_path) {
            let _ = request_shutdown(settings.port, &settings.token);
        }
        thread::sleep(Duration::from_millis(400));
    }

    // Stop either install layout before replacing files.
    let old_exe = legacy.join("MemorySentry.exe");
    let installed_exe = program.join("MemorySentry.exe");
    windows::force_terminate_installed_process(&old_exe)?;
    windows::force_terminate_installed_process(&installed_exe)?;

    // Stopped instance unlocks the data.
    migrate_legacy_layout()?;

    // Crash records still recover.
    let backup_path = data.join("working-set-backup.tsv");
    let records = load_backup_file(&backup_path);
    let mut failures = Vec::new();
    for id in records.keys() {
        if let Err(error) = release_id(*id) {
            failures.push(error.message);
        }
    }
    if !failures.is_empty() {
        return Err(format!("Upgrade stopped because some working-set limits could not be restored; recovery data was preserved:\n{}", failures.join("\n")));
    }
    let _ = fs::remove_file(&backup_path);
    let _ = fs::remove_file(backup_path.with_extension("previous"));
    let _ = fs::remove_file(backup_path.with_extension("tsv.tmp"));
    Ok(())
}

pub fn swap_server(new_exe_arg: &str) -> Result<(), String> {
    let source = PathBuf::from(new_exe_arg);
    if !source.is_file() {
        return Err(format!(
            "New server executable not found at {}.",
            source.display()
        ));
    }
    let program = program_dir()?;
    let data = data_dir()?;
    let settings_path = data.join("settings.json");
    let installed_exe = program.join("MemorySentry.exe");
    let pid_file = data.join("helper.pid");

    // Stop the running instance first; it restores limits before exiting.
    if settings_path.exists() {
        let settings = load_settings(&settings_path)?;
        let _ = request_shutdown(settings.port, &settings.token);
        thread::sleep(Duration::from_millis(400));
    }
    for _ in 0..50 {
        let active_pid = fs::read_to_string(&pid_file)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        if active_pid
            .map(|pid| memleash::ProcessId::from_pid(pid).and_then(memleash::image_path).is_ok_and(|actual| windows::image_path_matches(&actual, &installed_exe)))
            .unwrap_or(false)
        {
            thread::sleep(Duration::from_millis(100));
        } else {
            break;
        }
    }
    // Ignored shutdown: force-stop.
    windows::force_terminate_installed_process(&installed_exe)?;

    // Swap needs the exe released.
    let same_file = source
        .canonicalize()
        .ok()
        .map(|value| installed_exe.canonicalize().ok() == Some(value))
        .unwrap_or(false);
    if !same_file {
        fs::create_dir_all(&program).map_err(|e| e.to_string())?;
        fs::copy(&source, &installed_exe)
            .map_err(|e| format!("Could not replace {}: {e}", installed_exe.display()))?;
    }

    let launch = Command::new(&installed_exe)
        .arg("--launch")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not relaunch the server: {e}"))?;
    if !launch.success() {
        return Err(
            "The new server did not pass its local API health check. See logs\\startup.log."
                .to_string(),
        );
    }
    println!(
        "Memory Sentry server swapped to the new build at {}.",
        installed_exe.display()
    );
    println!("Spotify was not restarted. The plugin reconnects by itself within a few seconds.");
    Ok(())
}

pub fn pre_uninstall() -> Result<(), String> {
    // Do not make the user close Spotify just to uninstall.
    let base = data_dir()?;
    prepare_upgrade()?;
    unregister_startup()?;
    unregister_spicetify()?;
    cleanup_legacy_startup();
    let _ = fs::remove_file(base.join("helper.pid"));
    println!("Memory Sentry was stopped, recovery was attempted, and startup/app registration was removed. Logs remain in the data folder.");
    Ok(())
}

fn request_shutdown(port: u16, token: &str) -> Result<(), String> {
    let response = loopback_request(
        port,
        token,
        "POST",
        "/api/action",
        Some(r#"{"action":"shutdown"}"#),
        Duration::from_secs(2),
    )?;
    if !response.starts_with("HTTP/1.1 200") {
        return Err(format!(
            "Server did not confirm restoration: {}",
            response.lines().next().unwrap_or("no response")
        ));
    }
    Ok(())
}

pub fn check_supported_os() -> Result<(), String> {
    let (name, build) = windows::detect_supported_client_os()?;
    println!("Supported system detected: {name} build {build}.");
    Ok(())
}

fn cleanup_legacy_startup() {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let startup = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup");
        let _ = fs::remove_file(startup.join("Spicetify Memory Sentry.vbs"));
        let _ = fs::remove_file(startup.join("Spicetify Memory Sentry.lnk"));
    }
}

/// The first non-option token is the script; a later mention is not identity.
fn command_line_runs_helper(command_line: &str, helper: &Path) -> bool {
    let mut token = String::new();
    let mut quoted = false;
    let mut chars = command_line.chars().peekable();
    let mut tokens = Vec::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => quoted = !quoted,
            '\\' if chars.peek() == Some(&'"') => token.push(chars.next().unwrap()),
            ch if ch.is_whitespace() && !quoted => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            ch => token.push(ch),
        }
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    // Node options precede the script; some take the next token as their value.
    let mut tokens = tokens.into_iter().skip(1);
    let script = loop {
        let Some(token) = tokens.next() else {
            return false;
        };
        if token == "--" {
            match tokens.next() {
                Some(script) => break script,
                None => return false,
            }
        }
        if !token.starts_with('-') || token == "-" {
            break token;
        }
        let (name, inline_value) = match token.split_once('=') {
            Some((name, _)) => (name, true),
            None => (token.as_str(), false),
        };
        // Eval/print/check run no script file, whatever follows.
        if matches!(name, "-e" | "--eval" | "-p" | "--print" | "-c" | "--check") {
            return false;
        }
        if !inline_value
            && matches!(
                name,
                "-r" | "--require"
                    | "--import"
                    | "--loader"
                    | "--experimental-loader"
                    | "-C"
                    | "--conditions"
                    | "--env-file"
                    | "--env-file-if-exists"
                    | "--input-type"
                    | "--max-old-space-size"
                    | "--max-semi-space-size"
                    | "--stack-size"
            )
            && tokens.next().is_none()
        {
            return false;
        }
    };
    // Canonicalize both sides: relative, 8.3 and \\?\ spellings name one file.
    // A relative script resolves against the helper directory, its launch cwd.
    let script_path = Path::new(&script);
    let script_path = if script_path.is_absolute() {
        script_path.to_path_buf()
    } else {
        helper.parent().unwrap_or(Path::new("")).join(script_path)
    };
    if let (Ok(script), Ok(helper)) = (fs::canonicalize(&script_path), fs::canonicalize(helper)) {
        return script == helper;
    }
    // Lexical fallback when either side cannot be canonicalized.
    let normalize = |path: &Path| {
        let text = path
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        let text = text
            .strip_prefix(r"\\?\unc\")
            .map(|rest| format!(r"\\{rest}"))
            .unwrap_or_else(|| text.strip_prefix(r"\\?\").unwrap_or(&text).to_string());
        let mut parts: Vec<&str> = Vec::new();
        for part in text.split('\\') {
            match part {
                "" | "." if !parts.is_empty() => {}
                ".." if parts.len() > 1 => {
                    parts.pop();
                }
                part => parts.push(part),
            }
        }
        parts.join("\\")
    };
    normalize(&script_path) == normalize(helper)
}

fn stop_legacy_node_helper(base: &Path) -> Result<(), String> {
    let helper = base.join("helper.js");
    if !helper.exists() {
        return Ok(());
    }
    // Unreadable Node processes block deletion: identity must be confirmed.
    let discovery = memleash::find_by_name("node.exe")
        .map_err(|error| format!("Could not enumerate Node processes; recovery files were preserved: {error}"))?;
    if discovery.skipped > 0 {
        return Err(format!(
            "{} Node process(es) could not be read; recovery files were preserved.",
            discovery.skipped
        ));
    }
    for process in discovery.processes {
        let command_line = match memleash::command_line(process.id) {
            Ok(command_line) => command_line,
            Err(memleash::Error::ProcessGone { .. } | memleash::Error::PidReused { .. }) => continue,
            Err(error) => {
                return Err(format!(
                    "Could not read Node PID {} command line; recovery files were preserved: {error}",
                    process.id.pid
                ));
            }
        };
        if !command_line_runs_helper(&command_line, &helper) {
            continue;
        }
        if !memleash::terminate(process.id, 1, Duration::from_secs(3)).map_err(|error| {
            format!("Could not stop legacy helper PID {}; recovery files were preserved: {error}", process.id.pid)
        })? {
            return Err(format!(
                "Legacy helper PID {} did not exit; recovery files were preserved.",
                process.id.pid
            ));
        }
    }
    Ok(())
}

fn cleanup_legacy_node_files(base: &Path) -> Result<(), String> {
    stop_legacy_node_helper(base)?;
    for path in [base.join("helper.js"), base.join("working-set-backup.json")] {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("Could not delete {}: {error}", path.display()));
            }
        }
    }
    match fs::remove_dir_all(base.join("node_modules")) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not delete legacy node_modules: {error}")),
    }
    cleanup_legacy_startup();
    Ok(())
}

pub fn restore_limits_command() -> Result<(), String> {
    let base = data_dir()?;
    if install_dir().is_ok_and(|dir| dir.join("working-set-backup.json").exists()) {
        return Err("This installation still has the legacy Node recovery format. Use its installed Node helper to restore limits before changing versions.".to_string());
    }
    let backup_path = base.join("working-set-backup.tsv");
    let records = load_backup_file(&backup_path);
    let mut failed = Vec::new();
    for id in records.keys() {
        match release_id(*id) {
            Ok(ReleaseOutcome::Released) => println!("Released PID {}", id.pid),
            Ok(ReleaseOutcome::ProcessGone | ReleaseOutcome::PidReused) => {
                println!("Skipped exited/reused PID {}", id.pid)
            }
            Err(error) => failed.push(error.message),
        }
    }
    if !failed.is_empty() {
        return Err(format!(
            "Some limits could not be restored; recovery data was preserved:\n{}",
            failed.join("\n")
        ));
    }
    let _ = fs::remove_file(&backup_path);
    let _ = fs::remove_file(backup_path.with_extension("previous"));
    let _ = fs::remove_file(backup_path.with_extension("tsv.tmp"));
    println!("Recovery completed. {} record(s) processed.", records.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn replace_token_declaration_rewrites_only_the_declaration() {
        let source = "// placeholder ### guard stays: __MSS_TOKEN__ literal not added\nconst MSS_TOKEN = '__MSS_TOKEN__';\n";
        let updated = replace_token_declaration(source, TOKEN).expect("rewrite");
        assert!(updated.contains("// placeholder ### guard stays: __MSS_TOKEN__ literal not added"));
        let expected = format!("const MSS_TOKEN = '{}';", TOKEN);
        assert!(updated.contains(&expected));
        assert_eq!(updated.matches(TOKEN).count(), 1);
    }

    #[test]
    fn helper_identity_is_the_script_token() {
        let base = std::env::temp_dir().join(format!(
            "mss-legacy-helper-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let install = base.join("SpicetifyMemorySentryLongName");
        fs::create_dir_all(install.join("sub")).expect("install dir");
        let helper = install.join("helper.js");
        fs::write(&helper, "").expect("helper file");
        let absolute = helper.to_string_lossy().into_owned();
        let mut cases: Vec<(String, bool)> = vec![
            (format!(r#""C:\Program Files\nodejs\node.exe" "{absolute}""#), true),
            (format!("node.exe --max-old-space-size=512 {absolute}"), true),
            (format!("node.exe --max-old-space-size 512 -r preload.js {absolute}"), true),
            (format!("node.exe -- {absolute} --eval x"), true),
            ("node.exe helper.js".to_string(), true),
            (r"node.exe .\helper.js".to_string(), true),
            (r"node.exe sub\..\helper.js".to_string(), true),
            (format!(r"node.exe \\?\{absolute}"), true),
            (format!("node.exe {}", absolute.replace('\\', "/")), true),
            (format!("node.exe {}", absolute.to_ascii_uppercase()), true),
            (format!(r#"node.exe --eval "require('{absolute}')""#), false),
            (format!("node.exe -e code {absolute}"), false),
            (format!("node.exe other.js {absolute}"), false),
            (format!("node.exe {absolute}.bak"), false),
            (format!("node.exe --require {absolute} other.js"), false),
            ("node.exe --version".to_string(), false),
            (r"node.exe other\helper.js".to_string(), false),
            (
                format!(
                    "node.exe {}",
                    base.join("Elsewhere").join("helper.js").display()
                ),
                false,
            ),
        ];
        // 8.3 aliases exist only where the volume generates them.
        let short = base.join("SPICET~1").join("helper.js");
        if fs::canonicalize(&short).is_ok() {
            cases.push((format!("node.exe {}", short.display()), true));
            cases.push((r"node.exe ..\SPICET~1\helper.js".to_string(), true));
        }
        for (command_line, expected) in cases {
            assert_eq!(
                command_line_runs_helper(&command_line, &helper),
                expected,
                "{command_line}"
            );
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn replace_token_declaration_fails_closed_on_a_stray_literal() {
        let source = "const OTHER = '__MSS_TOKEN__';";
        let err = replace_token_declaration(source, TOKEN).unwrap_err();
        assert!(err.contains("outside the token declaration"));
    }
}
