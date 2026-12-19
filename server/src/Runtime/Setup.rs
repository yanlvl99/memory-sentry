
use super::*;
use memory_sentry_windows as windows;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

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

/// Run one Spicetify command with a hard timeout, capturing stdout and stderr
/// to a file: a pipe would stall if Spicetify restarts Spotify and the child
/// inherits the handle, and `Command::output` has no timeout at all.
fn kill_tree(child: &mut std::process::Child) {
    // Bounded: a hung taskkill must not defeat the timeout it enforces.
    if let Ok(mut killer) = Command::new("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match killer.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(50))
                }
                Ok(None) => {
                    let _ = killer.kill();
                    let _ = killer.wait();
                    break;
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Spicetify output is terminal output: ANSI colours and a spinner redrawn
/// per frame. Keep the words, drop the terminal control and the repeated
/// spinner frames, so setup.log stays readable.
fn clean_spicetify_output(output: &str) -> String {
    let mut text = String::with_capacity(output.len());
    let mut chars = output.chars();
    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            // A spinner frame can end in CR instead of LF.
            text.push(if ch == '\r' { '\n' } else { ch });
            continue;
        }
        match chars.next() {
            // CSI: parameters/intermediates, then one final byte.
            Some('[') => {
                for next in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&next) {
                        break;
                    }
                }
            }
            // OSC: ends at BEL or ST.
            Some(']') => {
                let mut previous = '\0';
                for next in chars.by_ref() {
                    if next == '\u{7}' || (previous == '\u{1b}' && next == '\\') {
                        break;
                    }
                    previous = next;
                }
            }
            _ => {}
        }
    }
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        // Spinner frames differ only in the leading glyph.
        let line = match line.as_bytes() {
            [b'-' | b'\\' | b'|' | b'/', b' ', ..] => &line[2..],
            _ => line,
        };
        if !line.is_empty() && lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_string()
}

fn run_command(
    cli: &Path,
    args: &[&str],
    timeout: Duration,
    output_path: &Path,
) -> Result<(bool, String, bool), String> {
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create the setup log folder: {e}"))?;
    }
    let output_file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(output_path)
        .map_err(|e| format!("Could not open the Spicetify output log: {e}"))?;
    let stderr_file = output_file
        .try_clone()
        .map_err(|e| format!("Could not duplicate the Spicetify output log: {e}"))?;
    let mut child = Command::new(cli)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(output_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .map_err(|e| format!("Could not run {} {}: {e}", cli.display(), args.join(" ")))?;
    let deadline = Instant::now() + timeout;
    let (success, stopped) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (status.success(), None),
            Ok(None) if Instant::now() < deadline
                && fs::metadata(output_path).map(|m| m.len()).unwrap_or(0) <= 1024 * 1024 =>
            {
                thread::sleep(Duration::from_millis(100))
            }
            Ok(None) => {
                // Kill the tree: a shim (Scoop/WinGet) would otherwise leave
                // the real Spicetify running past the timeout.
                let reason = if Instant::now() >= deadline {
                    format!("did not finish within {} seconds", timeout.as_secs())
                } else {
                    "produced more than 1 MiB of output".to_string()
                };
                kill_tree(&mut child);
                break (false, Some(reason));
            }
            Err(e) => {
                kill_tree(&mut child);
                let _ = fs::remove_file(output_path);
                return Err(format!("Could not wait for Spicetify: {e}"));
            }
        }
    };
    // Cap to the tail: a verbose run must not fill disk, RAM or the log.
    let mut bytes = Vec::new();
    if let Ok(mut file) = fs::File::open(output_path) {
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let _ = file.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)));
        let _ = file.take(64 * 1024).read_to_end(&mut bytes);
    }
    let mut output = clean_spicetify_output(&String::from_utf8_lossy(&bytes));
    let _ = fs::remove_file(output_path);
    if let Some(reason) = &stopped {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&format!("Spicetify {reason} and was stopped."));
    }
    Ok((success, output, stopped.is_some()))
}

fn run_spicetify(
    cli: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<(bool, String, bool), String> {
    let logs = data_dir()?.join("logs");
    let output_path = logs.join(format!("spicetify-{}.tmp", std::process::id()));
    let started = Instant::now();
    let (success, output, timed_out) = match run_command(cli, args, timeout, &output_path) {
        Ok(result) => result,
        Err(error) => {
            let _ = append_log_line(
                &logs.join("setup.log"),
                &format!(
                    "[{}] [SPICETIFY] spicetify {} ({} ms): {error}",
                    iso_now(),
                    args.join(" "),
                    started.elapsed().as_millis()
                ),
            );
            return Err(error);
        }
    };
    let shown = if output.is_empty() {
        "(no output)"
    } else {
        &output
    };
    let _ = append_log_line(
        &logs.join("setup.log"),
        &format!(
            "[{}] [SPICETIFY] spicetify {} ({} ms): {shown}",
            iso_now(),
            args.join(" "),
            started.elapsed().as_millis()
        ),
    );
    Ok((success, output, timed_out))
}

/// One final line per setup command, success or failure, so a later MSI
/// failure cannot be mistaken for a configure failure (or the reverse).
pub fn log_setup_outcome(command: &str, started: Instant, error: Option<&str>) {
    let Ok(data) = data_dir() else { return };
    let outcome = match error {
        None => "succeeded".to_string(),
        Some(error) => format!("failed: {}", clean_spicetify_output(error)),
    };
    let _ = append_log_line(
        &data.join("logs").join("setup.log"),
        &format!(
            "[{}] [SETUP] {command} {outcome} ({} ms)",
            iso_now(),
            started.elapsed().as_millis()
        ),
    );
}

fn spicetify_error(context: &str, output: &str) -> String {
    // Spicetify logs to stdout; the tail is what names the failure.
    let tail: String = output
        .chars()
        .rev()
        .take(2000)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if tail.is_empty() {
        format!("{context}. See logs\\setup.log.")
    } else {
        format!("{context}: {tail}")
    }
}

fn needs_backup(output: &str) -> bool {
    output.contains("You haven't backed up")
}

/// Returns the CLI and whether the legacy pre-split app is still registered,
/// read from the same config listing so cleanup needs no extra CLI call.
fn configure_spicetify(app_name: &str) -> Result<(PathBuf, bool), String> {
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
    let (read_ok, current_value, _) =
        run_spicetify(&cli, &["config", "custom_apps"], Duration::from_secs(30))?;
    if !read_ok {
        return Err(spicetify_error(
            "Spicetify could not read its custom_apps configuration",
            &current_value,
        ));
    }
    let listed = |name: &str| {
        current_value
            .split(|ch: char| ch == '|' || ch.is_whitespace() || ch == '=')
            .any(|item| item.eq_ignore_ascii_case(name))
    };
    let already_listed = listed(app_name);
    let legacy_listed = listed(LEGACY_APP_NAME);
    if !already_listed {
        let (registered, output, _) = run_spicetify(
            &cli,
            &["config", "custom_apps", app_name],
            Duration::from_secs(30),
        )?;
        if !registered {
            return Err(spicetify_error(
                "Spicetify could not register the Custom App",
                &output,
            ));
        }
    }
    Ok((cli, legacy_listed))
}

fn apply_spicetify(cli: &Path) -> Result<(), String> {
    let (applied, output, timed_out) = run_spicetify(cli, &["apply"], Duration::from_secs(120))?;
    if applied {
        return Ok(());
    }
    // Only when Spicetify itself says the backup is missing: recreate it and
    // apply in one step. Never `restore`, which would undo the user's setup.
    if needs_backup(&output) && !timed_out {
        let (backed_up, backup_output, _) =
            run_spicetify(cli, &["backup", "apply"], Duration::from_secs(180))?;
        if backed_up {
            return Ok(());
        }
        return Err(spicetify_error(
            "Spicetify backup apply failed after apply reported no backup",
            &backup_output,
        ));
    }
    Err(spicetify_error("Spicetify apply failed", &output))
}

fn stop_monitor_after_setup_failure(context: &str) -> String {
    match prepare_upgrade() {
        Ok(()) => format!("{context}; the server was stopped and working-set recovery was checked."),
        Err(cleanup_error) => format!("{context}; automatic cleanup could not be fully confirmed: {cleanup_error}. Keep the recovery files and retry Setup."),
    }
}

/// Pre-split app would duplicate the icon.
fn cleanup_legacy_custom_app(cli: &Path, legacy_listed: bool) {
    // Every install used to pay a Spicetify CLI launch here even when the
    // legacy app was never registered; only deregister when it is listed.
    if legacy_listed {
        let removal = format!("{LEGACY_APP_NAME}-");
        let _ = run_spicetify(
            cli,
            &["config", "custom_apps", removal.as_str()],
            Duration::from_secs(30),
        );
    }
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
    // Children must not inherit the installer's pipes and hold it open.
    windows::detach_stdio_from_children();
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
    let (cli, legacy_listed) = configure_spicetify(APP_NAME)?;
    cleanup_legacy_custom_app(&cli, legacy_listed);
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
    let (removed, output, _) = run_spicetify(
        &cli,
        &["config", "custom_apps", removal.as_str()],
        Duration::from_secs(30),
    )?;
    if !removed {
        return Err(spicetify_error(
            "Spicetify could not unregister the Custom App",
            &output,
        ));
    }
    apply_spicetify(&cli).map_err(|error| format!("Could not apply the Spicetify removal: {error}"))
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
    remove_backup_files(&backup_path)?;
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
    windows::detach_stdio_from_children();
    // Do not make the user close Spotify just to uninstall.
    let base = data_dir()?;
    prepare_upgrade()?;
    unregister_startup()?;
    unregister_spicetify()?;
    cleanup_legacy_startup();
    let _ = fs::remove_file(base.join("helper.pid"));
    // The access token never survives uninstall: preferences and logs may stay for a
    // reinstall, but whoever read the old settings must not keep API access. Setup
    // already replaces an invalid token while preserving the other settings.
    wipe_token(&base.join("settings.json"))?;
    wipe_token(&install_dir()?.join("settings.json"))?;
    println!("Memory Sentry was stopped, recovery was attempted, and startup/app registration was removed. Logs remain in the data folder; the access token was erased.");
    Ok(())
}

/// Erase the token from a settings file, keeping the other preferences. A file that
/// cannot be parsed may still hold a token, so it is deleted instead of kept.
fn wipe_token(settings_path: &Path) -> Result<(), String> {
    // Every copy that can hold the token goes, including the settings.previous that
    // write_settings itself leaves behind; a copy that cannot be deleted fails the
    // uninstall instead of silently keeping the secret.
    let remove_copy =
        |extension: &str| match fs::remove_file(settings_path.with_extension(extension)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Could not erase a settings copy: {e}")),
        };
    for stale in ["json.bad", "json.tmp", "previous"] {
        remove_copy(stale)?;
    }
    if !settings_path.is_file() {
        return Ok(());
    }
    // Already wiped (uninstall retry): keep the preferences.
    if let Ok(raw) = fs::read_to_string(settings_path) {
        if parse_json_string(&raw, "token").as_deref() == Some("") {
            return Ok(());
        }
    }
    match load_settings(settings_path) {
        Ok(mut settings) => {
            settings.token.clear();
            write_settings(settings_path, &settings)?;
            // write_settings renames the old file (with the token) to
            // settings.previous and deletes it best-effort; make sure it is gone.
            remove_copy("previous")
        }
        Err(_) => fs::remove_file(settings_path).map_err(|e| e.to_string()),
    }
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HelperIdentity {
    Confirmed,
    Ambiguous,
    NotHelper,
}

/// Only an absolute script path right after the executable confirms identity;
/// anything that could be the helper blocks deletion instead of being killed.
fn command_line_runs_helper(command_line: &str, helper: &Path) -> HelperIdentity {
    let mut token = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = command_line.chars().peekable();
    let mut tokens = Vec::new();
    while let Some(ch) = chars.next() {
        match ch {
            // A quoted empty argument is still an argument: dropping it
            // would shift the helper into the script position.
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if chars.peek() == Some(&'"') => {
                token.push(chars.next().unwrap());
                started = true;
            }
            ch if ch.is_whitespace() && !quoted => {
                if started {
                    tokens.push(std::mem::take(&mut token));
                    started = false;
                }
            }
            ch => {
                token.push(ch);
                started = true;
            }
        }
    }
    if started {
        tokens.push(token);
    }
    // No executable token means the command line could not be read.
    if tokens.first().is_none_or(|exe| exe.is_empty()) {
        return HelperIdentity::Ambiguous;
    }
    let Ok(helper) = fs::canonicalize(helper) else {
        return HelperIdentity::Ambiguous;
    };
    let is_helper = |token: &str| {
        Path::new(token).is_absolute()
            && fs::canonicalize(token).is_ok_and(|path| path == helper)
    };
    let script = match tokens.get(1).map(String::as_str) {
        Some("--") => tokens.get(2),
        _ => tokens.get(1),
    };
    if script.is_some_and(|token| is_helper(token)) {
        return HelperIdentity::Confirmed;
    }
    // A helper path or bare helper.js anywhere else may be the script behind
    // Node options we do not parse, or a relative launch: never guess.
    let mentions = tokens.iter().skip(1).any(|token| {
        is_helper(token)
            || (!Path::new(token).is_absolute()
                && Path::new(token)
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("helper.js")))
    });
    if mentions {
        HelperIdentity::Ambiguous
    } else {
        HelperIdentity::NotHelper
    }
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
        match command_line_runs_helper(&command_line, &helper) {
            HelperIdentity::Confirmed => {}
            HelperIdentity::NotHelper => continue,
            HelperIdentity::Ambiguous => {
                return Err(format!(
                    "Node PID {} may run the legacy helper; identity could not be confirmed and recovery files were preserved.",
                    process.id.pid
                ));
            }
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
        remove_if_exists(&path)?;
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
    remove_backup_files(&backup_path)?;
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
        let mut cases: Vec<(String, HelperIdentity)> = vec![
            (format!(r#""C:\Program Files\nodejs\node.exe" "{absolute}""#), HelperIdentity::Confirmed),
            (format!("node.exe --max-old-space-size=512 {absolute}"), HelperIdentity::Ambiguous),
            (format!("node.exe --title foo {absolute}"), HelperIdentity::Ambiguous),
            (format!("node.exe -- {absolute} --eval x"), HelperIdentity::Confirmed),
            ("node.exe helper.js".to_string(), HelperIdentity::Ambiguous),
            (r"node.exe .\helper.js".to_string(), HelperIdentity::Ambiguous),
            (r"node.exe sub\..\helper.js".to_string(), HelperIdentity::Ambiguous),
            (format!(r"node.exe \\?\{absolute}"), HelperIdentity::Confirmed),
            (format!("node.exe {}", absolute.replace('\\', "/")), HelperIdentity::Confirmed),
            (format!("node.exe {}", absolute.to_ascii_uppercase()), HelperIdentity::Confirmed),
            (format!(r#"node.exe --eval "require('{absolute}')""#), HelperIdentity::NotHelper),
            (format!("node.exe -e code {absolute}"), HelperIdentity::Ambiguous),
            (format!("node.exe other.js {absolute}"), HelperIdentity::Ambiguous),
            (format!("node.exe {absolute}.bak"), HelperIdentity::NotHelper),
            (format!("node.exe --require {absolute} other.js"), HelperIdentity::Ambiguous),
            ("node.exe --version".to_string(), HelperIdentity::NotHelper),
            (format!(r#"node.exe "" "{absolute}""#), HelperIdentity::Ambiguous),
            (format!(r#""" "{absolute}""#), HelperIdentity::Ambiguous),
            (String::new(), HelperIdentity::Ambiguous),
            ("   ".to_string(), HelperIdentity::Ambiguous),
            (r"node.exe other\helper.js".to_string(), HelperIdentity::Ambiguous),
            (
                format!(
                    "node.exe {}",
                    base.join("Elsewhere").join("helper.js").display()
                ),
                HelperIdentity::NotHelper,
            ),
        ];
        // 8.3 aliases exist only where the volume generates them.
        let short = base.join("SPICET~1").join("helper.js");
        if fs::canonicalize(&short).is_ok() {
            cases.push((format!("node.exe {}", short.display()), HelperIdentity::Confirmed));
            cases.push((r"node.exe ..\SPICET~1\helper.js".to_string(), HelperIdentity::Ambiguous));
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
    fn wipe_token_erases_the_secret_and_keeps_preferences() {
        let base = std::env::temp_dir().join(format!("mss-wipe-{}-{}", std::process::id(), now_ms()));
        fs::create_dir_all(&base).expect("temp dir");
        let path = base.join("settings.json");
        fs::write(&path, format!(r#"{{"port": 39001, "token": "{TOKEN}", "enabled": false}}"#))
            .expect("settings");
        fs::write(base.join("settings.json.bad"), TOKEN).expect("bad copy");
        fs::write(base.join("settings.previous"), TOKEN).expect("previous copy");
        fs::write(base.join("settings.json.tmp"), TOKEN).expect("tmp copy");
        wipe_token(&path).expect("wipe");
        let raw = fs::read_to_string(&path).expect("settings kept");
        assert!(!raw.contains(TOKEN));
        assert!(raw.contains("39001"));
        assert!(raw.contains("\"enabled\": false"), "{raw}");
        assert!(!base.join("settings.json.bad").exists());
        assert!(!base.join("settings.previous").exists());
        assert!(!base.join("settings.json.tmp").exists());
        // Retry after a successful wipe keeps the preferences.
        wipe_token(&path).expect("wipe retry");
        assert!(fs::read_to_string(&path).expect("kept").contains("39001"));
        // Unparseable settings may still hold a token: deleted, not kept.
        fs::write(&path, format!("garbage {TOKEN}")).expect("garbage");
        wipe_token(&path).expect("wipe garbage");
        assert!(!path.exists());
        // Missing file is fine.
        wipe_token(&path).expect("wipe missing");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn spicetify_output_loses_ansi_and_spinner_frames() {
        let raw = "\u{1b}[1mspicetify v2.46.7\u{1b}[0m\r\n\
                   \u{1b}[96m-\u{1b}[0m \u{1b}[97mRefreshing custom apps\u{1b}[0m\n\
                   \u{1b}[96m\\\u{1b}[0m \u{1b}[97mRefreshing custom apps\u{1b}[0m\n\
                   \u{1b}[96m|\u{1b}[0m \u{1b}[97mRefreshing custom apps\u{1b}[0m\r\
                   \u{1b}[32m success \u{1b}[0m Refreshed custom apps\n";
        assert_eq!(
            clean_spicetify_output(raw),
            "spicetify v2.46.7\nRefreshing custom apps\n success  Refreshed custom apps"
        );
        assert_eq!(clean_spicetify_output(""), "");
        assert_eq!(
            clean_spicetify_output("error You haven't backed up."),
            "error You haven't backed up."
        );
    }

    #[test]
    fn backup_fallback_only_when_spicetify_asks_for_it() {
        assert!(needs_backup(
            "error You haven't backed up. Run \"spicetify backup apply\"."
        ));
        assert!(!needs_backup("error Spotify path not found"));
        assert!(!needs_backup("run spicetify backup apply"));
        assert!(!needs_backup(""));
    }

    #[test]
    fn spicetify_commands_time_out_and_capture_output() {
        let base =
            std::env::temp_dir().join(format!("mss-spicetify-{}-{}", std::process::id(), now_ms()));
        let output_path = base.join("out.tmp");
        let powershell = Path::new("powershell.exe");
        let (ok, output, _) = run_command(
            powershell,
            &[
                "-NoProfile",
                "-Command",
                "Write-Output hello; [Console]::Error.WriteLine('oops')",
            ],
            Duration::from_secs(30),
            &output_path,
        )
        .expect("run");
        assert!(ok, "{output}");
        assert!(
            output.contains("hello") && output.contains("oops"),
            "{output}"
        );
        let started = Instant::now();
        let (ok, output, _) = run_command(
            powershell,
            &["-NoProfile", "-Command", "Start-Sleep -Seconds 30"],
            Duration::from_millis(500),
            &output_path,
        )
        .expect("timeout run");
        assert!(!ok);
        assert!(output.contains("did not finish"), "{output}");
        assert!(started.elapsed() < Duration::from_secs(10));
        // A verbose child is stopped at the disk cap, output stays bounded.
        let started = Instant::now();
        let (ok, output, stopped) = run_command(
            powershell,
            &[
                "-NoProfile",
                "-Command",
                "1..200000 | ForEach-Object { Write-Output '0123456789' }",
            ],
            Duration::from_secs(60),
            &output_path,
        )
        .expect("cap run");
        assert!(!ok && stopped, "{output}");
        assert!(output.contains("more than 1 MiB"), "{output}");
        assert!(started.elapsed() < Duration::from_secs(30));
        assert!(output.len() <= 64 * 1024 + 128, "{}", output.len());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn replace_token_declaration_fails_closed_on_a_stray_literal() {
        let source = "const OTHER = '__MSS_TOKEN__';";
        let err = replace_token_declaration(source, TOKEN).unwrap_err();
        assert!(err.contains("outside the token declaration"));
    }
}
