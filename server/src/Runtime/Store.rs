//! Persistence and event-log layer: on-disk settings, the legacy-layout migration, the JSON/TOML-ish
//! parsers, the recovery-backup file, and the rolling event log. These operations read and write
//! the data directory and reuse the shared state, types and constants from the parent module.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use super::*;

/// Copy the current rc single-directory data into the split data directory. Removal of the old
/// folder is owned by the MSI's RemoveLegacyFolder custom action (which also clears the stale
/// Inno uninstall registry entry), so this only moves data and never deletes. Already-migrated
/// installs and unsupported 0.* Node recovery are skipped.
pub(crate) fn migrate_legacy_layout() -> Result<(), String> {
    let old = install_dir()?;
    let data = data_dir()?;
    if old == data || !old.is_dir() || data.join("settings.json").is_file() {
        return Ok(());
    }
    fs::create_dir_all(&data).map_err(|e| format!("Could not create the data directory: {e}"))?;
    for name in ["settings.json", "working-set-backup.tsv", "helper.pid"] {
        let from = old.join(name);
        if from.is_file() {
            fs::copy(&from, data.join(name)).map_err(|e| format!("Could not migrate {name}: {e}"))?;
        }
    }
    let old_logs = old.join("logs");
    if old_logs.is_dir() {
        let new_logs = data.join("logs");
        fs::create_dir_all(&new_logs).map_err(|e| e.to_string())?;
        if let Ok(entries) = fs::read_dir(&old_logs) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(name) = path.file_name() {
                        let _ = fs::copy(&path, new_logs.join(name));
                    }
                }
            }
        }
    }
    Ok(())
}

/// The raw value text after `"key":`, shared by every flat JSON reader below.
fn json_value_tail<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("\"{key}\"");
    let pos = text.find(&marker)? + marker.len();
    text[pos..].trim_start().strip_prefix(':').map(str::trim_start)
}

pub(crate) fn parse_json_string(text: &str, key: &str) -> Option<String> {
    let tail = json_value_tail(text, key)?;
    let mut chars = tail.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in chars {
        if escaped {
            match ch {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            escaped = false;
        } else {
            match ch {
                '\\' => escaped = true,
                '"' => return Some(out),
                other => out.push(other),
            }
        }
    }
    None
}

pub(crate) fn parse_json_number(text: &str, key: &str) -> Option<u64> {
    let tail = json_value_tail(text, key)?;
    let end = tail
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(tail.len());
    if end == 0
        || tail[end..]
            .chars()
            .next()
            .map(|ch| !ch.is_ascii_whitespace() && !matches!(ch, ',' | '}' | ']'))
            .unwrap_or(false)
    {
        return None;
    }
    tail[..end].parse().ok()
}

pub(crate) fn parse_json_number_f64(text: &str, key: &str) -> Option<f64> {
    let tail = json_value_tail(text, key)?;
    let end = tail
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(tail.len());
    if end == 0 {
        return None;
    }
    tail[..end].parse().ok()
}

pub(crate) fn parse_json_bool(text: &str, key: &str) -> Option<bool> {
    let tail = json_value_tail(text, key)?;
    let (literal, value) = if tail.starts_with("true") {
        ("true", true)
    } else if tail.starts_with("false") {
        ("false", false)
    } else {
        return None;
    };
    // End the literal at a JSON boundary so a hand typo (tru x, truex) is rejected instead of
    // partially parsed; quoted values were always a parse miss, as with the number helper.
    match tail.as_bytes().get(literal.len()) {
        None | Some(b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']') => Some(value),
        Some(_) => None,
    }
}

pub(crate) fn parse_json_string_array(text: &str, key: &str) -> Option<Vec<String>> {
    let mut chars = json_value_tail(text, key)?.chars();
    if chars.next()? != '[' {
        return None;
    }
    let mut values = Vec::new();
    loop {
        while chars
            .clone()
            .next()
            .map(char::is_whitespace)
            .unwrap_or(false)
        {
            chars.next();
        }
        match chars.next()? {
            ']' => return Some(values),
            '"' => {
                let mut value = String::new();
                let mut escaped = false;
                loop {
                    let ch = chars.next()?;
                    if escaped {
                        value.push(match ch {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            other => other,
                        });
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        values.push(value);
                        break;
                    } else {
                        value.push(ch);
                    }
                }
                while chars
                    .clone()
                    .next()
                    .map(char::is_whitespace)
                    .unwrap_or(false)
                {
                    chars.next();
                }
                match chars.next()? {
                    ',' => {}
                    ']' => return Some(values),
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
}

/// Shared collector for the flat "identity:value" settings arrays. Each entry is split at the
/// LAST ':' (identities may contain ':'), and the value survives only when the identity's role
/// prefix is known and `accept` passes. Hand-edited files therefore cannot poison the map;
/// anything else is dropped.
fn collect_cap_map(
    entries: Vec<String>,
    accept: impl Fn(u32) -> bool,
) -> BTreeMap<String, u32> {
    entries
        .into_iter()
        .filter_map(|entry| {
            let (identity, raw) = entry.rsplit_once(':')?;
            let value = raw.parse::<u32>().ok()?;
            if !identity_role_prefix_ok(identity) || !accept(value) {
                return None;
            }
            Some((identity.to_string(), value))
        })
        .collect()
}

pub(crate) fn parse_manual_role_caps(text: &str) -> BTreeMap<String, u32> {
    collect_cap_map(
        parse_json_string_array(text, "manualRoleCaps").unwrap_or_default(),
        |cap| (MIN_MANUAL_CAP_MB..=MAX_MANUAL_CAP_MB).contains(&cap),
    )
}

pub(crate) fn parse_auto_role_caps(text: &str) -> BTreeMap<String, u32> {
    collect_cap_map(
        parse_json_string_array(text, "autoRoleCaps").unwrap_or_default(),
        |cap| (MIN_CAP_MB..=MAX_CAP_MB).contains(&cap),
    )
}

/// Cross-session usage telemetry: a per-identity busy-fraction score (0..=100).
pub(crate) fn parse_usage_scores(text: &str) -> BTreeMap<String, u32> {
    collect_cap_map(
        parse_json_string_array(text, "usageScores").unwrap_or_default(),
        |score| score <= 100,
    )
}

/// Learned safe edge per identity: the lowest ceiling that did not make the process thrash.
/// Values outside the automatic cap range are dropped.
pub(crate) fn parse_safe_floors(text: &str) -> BTreeMap<String, u32> {
    collect_cap_map(
        parse_json_string_array(text, "safeFloors").unwrap_or_default(),
        |cap| (MIN_CAP_MB..=MAX_CAP_MB).contains(&cap),
    )
}

pub(crate) fn load_settings(path: &Path) -> Result<Settings, String> {
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let token = parse_json_string(&raw, "token").ok_or("settings.json has no token")?;
    if token.len() < 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("settings.json token is invalid".to_string());
    }
    Ok(parse_settings(&raw, token))
}

/// Setup's settings: a readable file keeps every field that parses; only an
/// invalid or missing token is replaced. Defaults are for a file that cannot
/// be read at all.
pub(crate) fn settings_for_setup(
    path: &Path,
    replacement_token: impl FnOnce() -> Result<String, String>,
) -> Result<Settings, String> {
    match load_settings(path) {
        Ok(settings) => Ok(settings),
        Err(_) => {
            let token = replacement_token()?;
            Ok(match fs::read_to_string(path) {
                Ok(raw) => parse_settings(&raw, token),
                Err(_) => Settings { token, ..default_settings() },
            })
        }
    }
}

fn parse_settings(raw: &str, token: String) -> Settings {
    let port = parse_json_number(raw, "port")
        .unwrap_or(DEFAULT_PORT as u64)
        .clamp(1, 65535) as u16;
    let enabled = parse_json_bool(raw, "enabled").unwrap_or(true);
    let auto_optimize = parse_json_bool(raw, "autoOptimize").unwrap_or(true);
    let custom_mode = parse_json_bool(raw, "customMode").unwrap_or(false);
    // Custom is now the only active mode: whenever the plugin is enabled, run the adaptive engine
    // with per-process identity pins available. Coerce legacy Automatic/Manual settings on load.
    let (auto_optimize, custom_mode) = if enabled { (true, true) } else { (auto_optimize, custom_mode) };
    let hidden_delay_seconds = parse_json_number_f64(raw, "hiddenDelaySeconds")
        .unwrap_or(DEFAULT_HIDDEN_DELAY_SECONDS)
        .clamp(0.5, 60.0);
    let refresh_interval_ms = parse_json_number(raw, "refreshIntervalMs")
        .unwrap_or(DEFAULT_REFRESH_INTERVAL_MS)
        .clamp(250, 10_000);
    let trim_to_cap = parse_json_bool(raw, "trimToCap").unwrap_or(true);
    let optimize_when_background = parse_json_bool(raw, "optimizeWhenBackground").unwrap_or(true);
    let optimize_when_minimized = parse_json_bool(raw, "optimizeWhenMinimized").unwrap_or(true);
    let optimize_when_hidden = parse_json_bool(raw, "optimizeWhenHidden").unwrap_or(true);
    let manual_role_caps = parse_manual_role_caps(raw);
    let auto_role_caps = parse_auto_role_caps(raw);
    let usage_scores = parse_usage_scores(raw);
    let safe_floors = parse_safe_floors(raw);
    Settings {
        port,
        token,
        enabled,
        auto_optimize,
        custom_mode,
        hidden_delay_seconds,
        refresh_interval_ms,
        trim_to_cap,
        optimize_when_background,
        optimize_when_minimized,
        optimize_when_hidden,
        manual_role_caps,
        auto_role_caps,
        usage_scores,
        safe_floors,
    }
}

fn join_identity_map(map: &BTreeMap<String, u32>) -> String {
    map.iter()
        .map(|(identity, value)| json_quote(&format!("{identity}:{value}")))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn write_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension("json.tmp");
    let manual_role_caps = join_identity_map(&settings.manual_role_caps);
    let auto_role_caps = join_identity_map(&settings.auto_role_caps);
    let usage_scores = join_identity_map(&settings.usage_scores);
    let safe_floors = join_identity_map(&settings.safe_floors);
    let contents = format!(
        "{{\n  \"port\": {},\n  \"token\": {},\n  \"enabled\": {},\n  \"autoOptimize\": {},\n  \"customMode\": {},\n  \"hiddenDelaySeconds\": {},\n  \"refreshIntervalMs\": {},\n  \"trimToCap\": {},\n  \"optimizeWhenBackground\": {},\n  \"optimizeWhenMinimized\": {},\n  \"optimizeWhenHidden\": {},\n  \"manualRoleCaps\": [{}],\n  \"autoRoleCaps\": [{}],\n  \"usageScores\": [{}],\n  \"safeFloors\": [{}],\n  \"schemaVersion\": {},\n  \"version\": \"{}\"\n}}\n",
        settings.port, json_quote(&settings.token), settings.enabled, settings.auto_optimize, settings.custom_mode, settings.hidden_delay_seconds, settings.refresh_interval_ms, settings.trim_to_cap, settings.optimize_when_background, settings.optimize_when_minimized, settings.optimize_when_hidden, manual_role_caps, auto_role_caps, usage_scores, safe_floors, CURRENT_SCHEMA_VERSION, VERSION
    );
    let mut file = File::create(&temp).map_err(|e| format!("Could not stage settings: {e}"))?;
    file.write_all(contents.as_bytes())
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    replace_file(&temp, path)?;
    Ok(())
}

/// Replace an unusable settings file with fresh defaults so boot can continue. The bad
/// file is preserved as `settings.json.bad`; the only fatal failure is the OS RNG itself.
pub(crate) fn bootstrap_default_settings(path: &Path) -> Result<Settings, String> {
    if path.exists() {
        let bad = path.with_extension("json.bad");
        let _ = fs::remove_file(&bad);
        let _ = fs::rename(path, &bad);
    }
    let settings = Settings { token: windows::random_token()?, ..default_settings() };
    write_settings(path, &settings)?;
    Ok(settings)
}

pub(crate) fn replace_file(temp: &Path, target: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if target.exists() {
            let previous = target.with_extension("previous");
            let _ = fs::remove_file(&previous);
            fs::rename(target, &previous)
                .map_err(|e| format!("Could not preserve previous file: {e}"))?;
            match fs::rename(temp, target) {
                Ok(()) => {
                    let _ = fs::remove_file(previous);
                    Ok(())
                }
                Err(error) => {
                    let _ = fs::rename(previous, target);
                    Err(format!("Could not replace file: {error}"))
                }
            }
        } else {
            fs::rename(temp, target).map_err(|e| format!("Could not install staged file: {e}"))
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(temp, target).map_err(|e| format!("Could not replace file: {e}"))
    }
}

pub(crate) fn log_event(state: &mut AppState, message: impl Into<String>, level: &str) {
    let message = message.into();
    let event = Event {
        time: iso_now(),
        level: level.to_string(),
        message: message.clone(),
    };
    state.recent_events.push_back(event);
    while state.recent_events.len() > 14 {
        state.recent_events.pop_front();
    }
    if level.eq_ignore_ascii_case("error") {
        state.last_error = message.clone();
    }
    let line = format!("[{}] [{}] {}", iso_now(), level.to_ascii_uppercase(), message);
    let _ = append_log_line(&state.log_path, &line);
}

/// Append one line to a log file, creating its directory and rotating first. The one append
/// path every log uses; callers that cannot fail on logging ignore the result.
pub(crate) fn append_log_line(path: &Path, line: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create log directory {}: {error}", parent.display()))?;
    }
    rotate_log_if_large(path);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("Could not open log {}: {error}", path.display()))?;
    writeln!(file, "{line}")
        .map_err(|error| format!("Could not write log {}: {error}", path.display()))
}

/// Every app log grows one line at a time and never gets read back for correctness, so all logs
/// share the same cap as helper.log: when a file passes 512 KB it is renamed beside itself as
/// `<stem>-<ms>.previous.log` and the next append starts a fresh file. Best effort: rotation
/// failures are ignored because logging must never break the engine.
pub(crate) fn rotate_log_if_large(path: &Path) {
    let limit = 512 * 1024;
    if fs::metadata(path)
        .map(|m| m.len() > limit)
        .unwrap_or(false)
    {
        if let (Some(parent), Some(stem)) = (path.parent(), path.file_stem()) {
            let shifted = parent.join(format!(
                "{}-{}.previous.log",
                stem.to_string_lossy(),
                now_ms()
            ));
            let _ = fs::rename(path, &shifted);
        }
    }
}

pub(crate) fn load_backup_file(path: &Path) -> Vec<BackupRecord> {
    let candidates = [
        path.to_path_buf(),
        path.with_extension("previous"),
        path.with_extension("tsv.tmp"),
    ];
    let mut records = BTreeMap::<(u32, u64), BackupRecord>::new();
    for candidate in candidates {
        let Ok(raw) = fs::read_to_string(&candidate) else {
            continue;
        };
        for line in raw.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            // v2 records carry no original limits: releasing a cap returns the process to the
            // Windows default soft limits, so identity plus the applied cap is all recovery
            // needs. v1 files written by older builds have three extra columns (the captured
            // original minimum/maximum/flags) between the role and the applied cap; skip them.
            let (applied, applied_at, manual) = match fields.len() {
                6 => (fields[3], fields[4], fields[5]),
                8.. => (fields[6], fields[7], fields.get(8).copied().unwrap_or("")),
                _ => continue,
            };
            let (Ok(pid), Ok(creation)) = (fields[0].parse::<u32>(), fields[1].parse::<u64>())
            else {
                continue;
            };
            if pid == 0 || creation == 0 {
                continue;
            }
            let record = BackupRecord {
                pid,
                creation,
                role: fields[2].to_string(),
                applied_maximum_mb: applied.parse::<u32>().ok(),
                applied_at: applied_at.to_string(),
                manual: manual == "manual",
            };
            records.insert((pid, creation), record);
        }
    }
    records.into_values().collect()
}

pub(crate) fn persist_backups(state: &AppState) -> Result<(), String> {
    if let Some(parent) = state.backup_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if state.active_caps.is_empty() {
        let _ = fs::remove_file(&state.backup_path);
        let _ = fs::remove_file(state.backup_path.with_extension("previous"));
        let _ = fs::remove_file(state.backup_path.with_extension("tsv.tmp"));
        return Ok(());
    }
    let temp = state.backup_path.with_extension("tsv.tmp");
    let mut contents = format!("{RECOVERY_HEADER}\n");
    for r in state.active_caps.values() {
        contents.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            r.pid,
            r.creation,
            r.role,
            r.applied_maximum_mb
                .map(|v| v.to_string())
                .unwrap_or_default(),
            r.applied_at
                .replace(['\t', '\r', '\n'], " "),
            if r.manual { "manual" } else { "automatic" }
        ));
    }
    let mut file =
        File::create(&temp).map_err(|e| format!("Could not stage recovery data: {e}"))?;
    file.write_all(contents.as_bytes())
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    replace_file(&temp, &state.backup_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("mss-rotate-{}-{}-{}", name, std::process::id(), now_ms()));
        fs::create_dir_all(&dir).expect("test dir");
        dir
    }

    #[test]
    fn large_logs_rotate_beside_themselves_and_small_ones_stay() {
        let dir = unique_dir(&format!("test-{}", now_ms()));
        let big = dir.join("mss-rotate-big.log");
        fs::write(&big, "x".repeat(600 * 1024)).expect("test log");
        rotate_log_if_large(&big);
        let shifted = fs::read_dir(&dir)
            .expect("dir")
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().starts_with("mss-rotate-big-")
                && e.file_name().to_string_lossy().ends_with(".previous.log"));
        assert!(shifted, "a rotated previous log must exist");
        assert!(fs::metadata(&big).is_err(), "original must be renamed away");

        let small = dir.join("mss-rotate-small.log");
        fs::write(&small, "small").expect("test log");
        rotate_log_if_large(&small);
        assert!(fs::metadata(&small).is_ok(), "small files keep their name");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn setup_settings_keep_everything_but_an_invalid_token() {
        let dir = unique_dir("setup-settings");
        let path = dir.join("settings.json");
        fs::write(&path, "{\"port\": 39001, \"token\": \"not-hex\", \"enabled\": false, \"trimToCap\": false, \"manualRoleCaps\": [\"Audio:36\"], \"usageScores\": [\"Renderer:#1:40\"], \"safeFloors\": [\"Main:20\"]}")
            .expect("settings file");
        let settings = settings_for_setup(&path, || Ok("a".repeat(32))).expect("settings");
        assert_eq!(settings.port, 39001);
        assert_eq!(settings.token, "a".repeat(32));
        assert!(!settings.enabled);
        assert!(!settings.trim_to_cap);
        assert_eq!(settings.manual_role_caps.get("Audio"), Some(&36));
        assert_eq!(settings.usage_scores.get("Renderer:#1"), Some(&40));
        assert_eq!(settings.safe_floors.get("Main"), Some(&20));
        // Unreadable file: defaults carrying the replacement token.
        let missing = settings_for_setup(&dir.join("missing.json"), || Ok("b".repeat(32)))
            .expect("defaults");
        assert_eq!(missing.port, DEFAULT_PORT);
        assert_eq!(missing.token, "b".repeat(32));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recovery_records_load_from_both_file_formats() {
        let dir = unique_dir("recovery-formats");
        // v1: pid, creation, role, original minimum, maximum, flags, applied cap, time, kind.
        let v1 = dir.join("v1.tsv");
        fs::write(
            &v1,
            "# Memory Sentry recovery records v1\n42\t100\tMain\t204800\t1413120\t0\t36\t2026-12-01T00:00:00Z\tmanual\n",
        )
        .expect("v1 file");
        let records = load_backup_file(&v1);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].pid, 42);
        assert_eq!(records[0].applied_maximum_mb, Some(36));
        assert!(records[0].manual);

        // v2: the original-limit columns are gone.
        let v2 = dir.join("v2.tsv");
        fs::write(
            &v2,
            "# Memory Sentry recovery records v2\n43\t200\tRenderer\t28\t2026-12-01T00:00:00Z\tautomatic\n",
        )
        .expect("v2 file");
        let records = load_backup_file(&v2);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].pid, 43);
        assert_eq!(records[0].applied_maximum_mb, Some(28));
        assert!(!records[0].manual);

        let _ = fs::remove_dir_all(dir);
    }
}
