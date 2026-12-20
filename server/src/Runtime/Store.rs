
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use super::*;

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

pub(crate) fn json_value_tail<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("\"{key}\"");
    let pos = text.find(&marker)? + marker.len();
    text[pos..].trim_start().strip_prefix(':').map(str::trim_start)
}

fn unescape_json_string(chars: &mut std::str::Chars<'_>) -> Option<String> {
    let mut out = String::new();
    let mut escaped = false;
    for ch in chars.by_ref() {
        if escaped {
            out.push(match ch {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

pub(crate) fn parse_json_string(text: &str, key: &str) -> Option<String> {
    let mut chars = json_value_tail(text, key)?.chars();
    (chars.next()? == '"').then(|| unescape_json_string(&mut chars))?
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
    // A literal must end at a JSON boundary; typos reject whole.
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
    let skip_ws = |chars: &mut std::str::Chars<'_>| {
        while chars.clone().next().is_some_and(char::is_whitespace) {
            chars.next();
        }
    };
    loop {
        skip_ws(&mut chars);
        match chars.next()? {
            ']' => return Some(values),
            '"' => {
                values.push(unescape_json_string(&mut chars)?);
                skip_ws(&mut chars);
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

pub(crate) const MAX_MANUAL_CAPS: usize = 64;

/// "Role:cap" is the role cap; "Role:@tag:cap" caps only that tag.
pub(crate) fn valid_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 32
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'#' | b'.' | b'_' | b'-'))
}

pub(crate) fn parse_manual_role_caps(text: &str) -> BTreeMap<(ProcessRole, Option<String>), u32> {
    parse_json_string_array(text, "manualRoleCaps")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| {
            let (head, raw) = entry.rsplit_once(':')?;
            let cap = raw.parse::<u32>().ok()?;
            if !(MIN_CAP_MB..=MAX_CAP_MB).contains(&cap) { return None; }
            let (role, tag) = match head.split_once(':') {
                Some((role, tag)) if tag.strip_prefix('@').is_some_and(valid_tag) => (role, Some(tag[1..].to_owned())),
                Some(_) => return None,
                None => (head, None),
            };
            ProcessRole::from_label(role).map(|role| ((role, tag), cap))
        })
        .take(MAX_MANUAL_CAPS)
        .collect()
}

pub(crate) fn load_settings(path: &Path) -> Result<Settings, String> {
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let token = parse_json_string(&raw, "token").ok_or("settings.json has no secret")?;
    if token.len() < 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("settings.json secret is invalid".to_string());
    }
    Ok(parse_settings(&raw, token))
}

/// Only an invalid token is replaced.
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
    let hidden_delay_seconds = parse_json_number_f64(raw, "hiddenDelaySeconds")
        .unwrap_or(DEFAULT_HIDDEN_DELAY_SECONDS)
        .clamp(MIN_HIDDEN_DELAY_SECONDS, MAX_HIDDEN_DELAY_SECONDS);
    let refresh_interval_ms = parse_json_number(raw, "refreshIntervalMs")
        .unwrap_or(DEFAULT_REFRESH_INTERVAL_MS)
        .clamp(MIN_REFRESH_INTERVAL_MS, MAX_REFRESH_INTERVAL_MS);
    let optimize_when_background = parse_json_bool(raw, "optimizeWhenBackground").unwrap_or(false);
    let mut optimize_when_minimized = parse_json_bool(raw, "optimizeWhenMinimized").unwrap_or(true);
    let mut optimize_when_hidden = parse_json_bool(raw, "optimizeWhenHidden").unwrap_or(true);
    // At least one trigger stays selected, even in a hand-edited file.
    if !optimize_when_background && !optimize_when_minimized && !optimize_when_hidden {
        optimize_when_minimized = true;
        optimize_when_hidden = true;
    }
    let manual_role_caps = parse_manual_role_caps(raw);
    Settings {
        port,
        token,
        enabled,
        hidden_delay_seconds,
        refresh_interval_ms,
        optimize_when_background,
        optimize_when_minimized,
        optimize_when_hidden,
        manual_role_caps,
        #[cfg(feature = "debug-tools")]
        automatic_caps: BTreeMap::new(),
    }
}

pub(crate) fn write_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension("json.tmp");
    let manual_role_caps = settings
        .manual_role_caps
        .iter()
        .map(|((role, tag), value)| json_quote(&match tag {
            Some(tag) => format!("{}:@{tag}:{value}", role.label()),
            None => format!("{}:{value}", role.label()),
        }))
        .collect::<Vec<_>>()
        .join(", ");
    let contents = format!(
        "{{\n  \"port\": {},\n  \"token\": {},\n  \"enabled\": {},\n  \"hiddenDelaySeconds\": {},\n  \"refreshIntervalMs\": {},\n  \"optimizeWhenBackground\": {},\n  \"optimizeWhenMinimized\": {},\n  \"optimizeWhenHidden\": {},\n  \"manualRoleCaps\": [{}],\n  \"schemaVersion\": {},\n  \"version\": \"{}\"\n}}\n",
        settings.port, json_quote(&settings.token), settings.enabled, settings.hidden_delay_seconds, settings.refresh_interval_ms, settings.optimize_when_background, settings.optimize_when_minimized, settings.optimize_when_hidden, manual_role_caps, CURRENT_SCHEMA_VERSION, VERSION
    );
    let mut file = File::create(&temp).map_err(|e| format!("Could not stage settings: {e}"))?;
    file.write_all(contents.as_bytes())
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    replace_file(&temp, path)?;
    Ok(())
}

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

/// All logs share one rotation cap.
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

pub(crate) fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not delete {}: {error}", path.display())),
    }
}

fn backup_paths(path: &Path) -> [PathBuf; 3] {
    [
        path.to_path_buf(),
        path.with_extension("previous"),
        path.with_extension("tsv.tmp"),
    ]
}

/// Stale recovery must not survive a declared success.
pub(crate) fn remove_backup_files(path: &Path) -> Result<(), String> {
    for candidate in backup_paths(path) {
        remove_if_exists(&candidate)?;
    }
    Ok(())
}

pub(crate) fn load_backup_file(path: &Path) -> BTreeMap<episode::ProcessId, BackupRecord> {
    let candidates = backup_paths(path);
    let mut records = BTreeMap::new();
    for candidate in candidates {
        let Ok(raw) = fs::read_to_string(&candidate) else {
            continue;
        };
        for line in raw.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            // v2 needs no original limits: release restores Windows defaults.
            // Role and applied-at columns in v1/v2 files are ignored.
            let (applied, manual) = match fields.len() {
                6 => (fields[3], fields[5]),
                8.. => (fields[6], fields.get(8).copied().unwrap_or("")),
                _ => continue,
            };
            let (Ok(pid), Ok(creation)) = (fields[0].parse::<u32>(), fields[1].parse::<u64>())
            else {
                continue;
            };
            if pid == 0 || creation == 0 {
                continue;
            }
            records.insert(
                episode::ProcessId { pid, creation_time: creation },
                BackupRecord {
                    applied_maximum_mb: applied.parse::<u32>().ok(),
                    manual: manual == "manual",
                },
            );
        }
    }
    records
}

pub(crate) fn persist_or_log(state: &mut AppState) -> bool {
    let result = (|| -> Result<(), String> {
        if let Some(parent) = state.backup_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if state.active_caps.is_empty() {
            // A file left behind resurrects released records at startup.
            return remove_backup_files(&state.backup_path);
        }
        let temp = state.backup_path.with_extension("tsv.tmp");
        let mut contents = format!("{RECOVERY_HEADER}\n");
        for (id, r) in &state.active_caps {
            // Empty role/time columns keep the v2 shape readable by older builds.
            contents.push_str(&format!(
                "{}\t{}\t\t{}\t\t{}\n",
                id.pid,
                id.creation_time,
                r.applied_maximum_mb
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                if r.manual { "manual" } else { "automatic" }
            ));
        }
        let mut file =
            File::create(&temp).map_err(|e| format!("Could not prepare the recovery file: {e}"))?;
        file.write_all(contents.as_bytes())
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        replace_file(&temp, &state.backup_path)
    })();
    match result {
        Ok(()) => true,
        Err(error) => {
            log_event(state, format!("Could not save the recovery file: {error}"), "error");
            false
        }
    }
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
        fs::write(&path, "{\"port\": 39001, \"token\": \"not-hex\", \"enabled\": false, \"manualRoleCaps\": [\"Audio:36\"]}")
            .expect("settings file");
        let settings = settings_for_setup(&path, || Ok("a".repeat(32))).expect("settings");
        assert_eq!(settings.port, 39001);
        assert_eq!(settings.token, "a".repeat(32));
        assert!(!settings.enabled);
        assert_eq!(settings.manual_role_caps.get(&(ProcessRole::Audio, None)), Some(&36));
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
        let record = &records[&episode::ProcessId { pid: 42, creation_time: 100 }];
        assert_eq!(record.applied_maximum_mb, Some(36));
        assert!(record.manual);

        // v2: the original-limit columns are gone.
        let v2 = dir.join("v2.tsv");
        fs::write(
            &v2,
            "# Memory Sentry recovery records v2\n43\t200\tRenderer\t28\t2026-12-01T00:00:00Z\tautomatic\n",
        )
        .expect("v2 file");
        let records = load_backup_file(&v2);
        assert_eq!(records.len(), 1);
        let record = &records[&episode::ProcessId { pid: 43, creation_time: 200 }];
        assert_eq!(record.applied_maximum_mb, Some(28));
        assert!(!record.manual);

        let _ = fs::remove_dir_all(dir);
    }
}
