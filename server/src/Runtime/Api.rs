
use std::fmt::Write as FmtWrite;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use super::*;

pub(crate) const CONTRACT_VERSION: u32 = 1;

pub(crate) fn error_payload(code: &str, message: &str) -> String {
    format!(
        "{{\"ok\":false,\"contractVersion\":{},\"error\":{},\"errorCode\":{}}}",
        CONTRACT_VERSION,
        json_quote(message),
        json_quote(code)
    )
}

pub(crate) fn public_config(settings: &Settings) -> String {
    format!(
        "{{\"enabled\":{},\"hiddenDelaySeconds\":{},\"refreshIntervalMs\":{},\"optimizeWhenBackground\":{},\"optimizeWhenMinimized\":{},\"optimizeWhenHidden\":{},\"policy\":{{\"minMB\":{},\"maxMB\":{}}}}}",
        settings.enabled, settings.hidden_delay_seconds, settings.refresh_interval_ms, settings.optimize_when_background, settings.optimize_when_minimized, settings.optimize_when_hidden, MIN_CAP_MB, MAX_CAP_MB
    )
}

pub(crate) fn status_payload(state: &AppState) -> String {
    let targets = descendants(state);
    let private_working_set_available = !state.processes.is_empty()
        && state
            .processes
            .iter()
            .all(|p| p.metrics.and_then(|m| m.private_working_set_mb).is_some());
    // One buffer avoids a String per process.
    let mut targets_buf = String::new();
    for (p, role) in targets.iter() {
        let record = state.active_caps.get(&episode_id(p.info.id));
        let capped = record.is_some();
        let current_cap = record.and_then(|r| r.applied_maximum_mb);
        let role_manual_cap = state.settings.manual_role_caps.get(&(*role, None)).copied();
        let tag_manual_cap = p.sub_label.as_ref().and_then(|tag| {
            state.settings.manual_role_caps.get(&(*role, Some(tag.clone()))).copied()
        });
        // manualCapMB below is role-only: legacy apps edit it as the role cap.
        let role_cap_text = role_manual_cap.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string());
        let sample = state
            .samples
            .get(&episode_id(p.info.id))
            .copied()
            .unwrap_or_default();
        if !targets_buf.is_empty() {
            targets_buf.push(',');
        }
        let _ = write!(
            targets_buf,
            "{{\"pid\":{},\"creation\":{},\"role\":{},\"subLabel\":{},\"workingSetMB\":{},\"privateWorkingSetMB\":{},\"cpuPercent\":{},\"pageFaultsDelta\":{},\"pageFaultsPerSec\":{},\"capped\":{},\"manual\":{},\"limitMB\":{},\"manualCapMB\":{},\"roleManualCapMB\":{},\"tagManualCapMB\":{},\"defaultCapMB\":{}}}",
            p.info.id.pid, json_quote(&p.info.id.creation_time.to_string()), json_quote(role.label()),
            json_optional_string(p.sub_label.as_deref()),
            json_optional_number(p.metrics.map(|m| m.working_set_mb)),
            json_optional_number(p.metrics.and_then(|m| m.private_working_set_mb)),
            json_optional_number(sample.cpu_percent),
            json_optional_u64(sample.page_faults_delta),
            json_optional_number(sample.page_faults_per_sec),
            capped,
            record.map(|r| r.manual).unwrap_or(false),
            current_cap.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string()),
            role_cap_text,
            role_cap_text,
            tag_manual_cap.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string()),
            episode::provisional_floor_mb(*role),
        );
    }

    let mut events_buf = String::new();
    for e in state.recent_events.iter().rev() {
        if !events_buf.is_empty() {
            events_buf.push(',');
        }
        let _ = write!(
            events_buf,
            "{{\"time\":{},\"level\":{},\"message\":{}}}",
            json_quote(&e.time),
            json_quote(&e.level),
            json_quote(&e.message)
        );
    }

    let last_action = state
        .last_action
        .as_ref()
        .map(|action| {
            let mut failures_buf = String::new();
            for failure in action.failures.iter() {
                if !failures_buf.is_empty() {
                    failures_buf.push(',');
                }
                let _ = write!(failures_buf, "{}", json_quote(failure));
            }
            format!(
                "{{\"time\":{},\"applied\":{},\"failures\":[{}]}}",
                json_quote(&action.time),
                action.applied,
                failures_buf
            )
        })
        .unwrap_or_else(|| "null".to_string());

    let hidden_seconds = if state.hidden_since_ms > 0 {
        now_ms().saturating_sub(state.hidden_since_ms) / 1000
    } else {
        0
    };
    // Beacon age, for Debug verification.
    let client_state_age_seconds = if state.client_state_at_ms > 0 {
        Some(now_ms().saturating_sub(state.client_state_at_ms) / 1000)
    } else {
        None
    };
    let system = memleash::system_memory().unwrap_or(memleash::SystemMemory {
        total_mb: 0,
        available_mb: 0,
        load_percent: 0,
    });
let (sys_total_mb, sys_avail_mb) = (system.total_mb, system.available_mb);
    // Named by availability so it cannot read backwards.
    let pressure_str = match state.current_pressure {
        MemoryPressure::Low => "scarce",
        MemoryPressure::Normal => "normal",
        MemoryPressure::High => "plentiful",
    };
    let memory = format!(
        "{{\"privateWorkingSet\":{},\"systemTotalMB\":{},\"systemAvailableMB\":{},\"pressureLevel\":{},\"targets\":[{}]}}",
        private_working_set_available, json_num(sys_total_mb as f64), json_num(sys_avail_mb as f64), json_quote(&pressure_str), targets_buf
    );
    let telemetry = format!(
        "{{\"lastRestoreDurationMs\":{},\"lastRestoreAt\":{},\"lastRestoreRestored\":{},\"lastRestoreFailures\":{},\"pageFaultDelta\":{},\"pageFaultsPerSecond\":{},\"sampleIntervalMs\":{}}}",
        json_optional_number(state.telemetry.last_restore_duration_ms),
        json_optional_string(state.telemetry.last_restore_at.as_deref()),
        state.telemetry.last_restore_restored,
        state.telemetry.last_restore_failures,
        json_optional_u64(state.telemetry.page_fault_delta),
        json_optional_number(state.telemetry.page_faults_per_second),
        json_optional_u64(state.telemetry.sample_interval_ms)
    );

    format!(
        "{{\"ok\":true,\"contractVersion\":1,\"helper\":{{\"version\":{},\"startedAt\":{},\"architecture\":{}}},\"spotify\":{{\"rootPid\":{},\"windowState\":{},\"windowStateReason\":{},\"hiddenSeconds\":{},\"clientForeground\":{},\"clientStateAgeSeconds\":{}}},\"config\":{},\"memory\":{},\"lastAction\":{},\"telemetry\":{},\"lastError\":{},\"recentEvents\":[{}]}}",
        json_quote(VERSION),
        json_quote(&state.started_at),
        json_quote(&windows::native_arch().unwrap_or_else(|_| "unknown".to_string())),
        state.root_pid.map(|p| p.pid.to_string()).unwrap_or_else(|| "null".to_string()),
        json_quote(window_state_label(state)),
        json_quote(&state.window_state_reason),
        hidden_seconds,
        state.client_foreground,
        json_optional_number(client_state_age_seconds.map(|v| v as f64)),
        public_config(&state.settings),
        memory,
        last_action,
        telemetry,
        json_quote(&state.last_error),
        events_buf
    )
}

pub(crate) fn json_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

pub(crate) fn json_num(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.3}")
    } else {
        "0".to_string()
    }
}
pub(crate) fn json_optional_number(value: Option<f64>) -> String {
    value
        .filter(|v| v.is_finite())
        .map(json_num)
        .unwrap_or_else(|| "null".to_string())
}
pub(crate) fn json_optional_u64(value: Option<u64>) -> String {
    value
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string())
}
pub(crate) fn json_optional_string(value: Option<&str>) -> String {
    value.map(json_quote).unwrap_or_else(|| "null".to_string())
}

pub(crate) struct HttpRequest {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

pub(crate) fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let mut buffer = Vec::<u8>::new();
    let mut header_end = None;
    let mut content_length = 0usize;
    let mut chunk = [0u8; 4096];
    loop {
        if buffer.len() > MAX_HTTP_HEADER_BYTES + MAX_HTTP_BODY_BYTES {
            return Err("HTTP request exceeds the maximum size.".to_string());
        }
        let n = stream
            .read(&mut chunk)
            .map_err(|e| format!("HTTP read failed: {e}"))?;
        if n == 0 {
            if buffer.is_empty() {
                return Err("Empty request.".to_string());
            }
            break;
        }
        buffer.extend_from_slice(&chunk[..n]);
        if header_end.is_none() {
            if let Some(pos) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                if pos > MAX_HTTP_HEADER_BYTES {
                    return Err("HTTP headers are too large.".to_string());
                }
                let header_text = String::from_utf8_lossy(&buffer[..pos]);
                for line in header_text.lines().skip(1) {
                    if let Some((name, value)) = line.split_once(':') {
                        if name.trim().eq_ignore_ascii_case("content-length") {
                            content_length = value
                                .trim()
                                .parse::<usize>()
                                .map_err(|_| "Invalid Content-Length")?;
                        }
                        if name.trim().eq_ignore_ascii_case("transfer-encoding") {
                            return Err("Chunked request bodies are not supported.".to_string());
                        }
                    }
                }
                if content_length > MAX_HTTP_BODY_BYTES {
                    return Err("Request body is too large.".to_string());
                }
            }
        }
        if let Some(pos) = header_end {
            if buffer.len() >= pos + content_length {
                break;
            }
        }
    }
    let pos = header_end.ok_or("HTTP header terminator was not found.")?;
    let header_text = String::from_utf8_lossy(&buffer[..pos - 4]);
    let mut lines = header_text.lines();
    let request_line = lines.next().ok_or("Request line is missing.")?;
    let mut request_parts = request_line.split_whitespace();
    let method = request_parts.next().unwrap_or("").to_ascii_uppercase();
    let path = request_parts.next().unwrap_or("").to_string();
    if method.is_empty() || path.is_empty() {
        return Err("Invalid request line.".to_string());
    }
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let body_bytes = buffer.get(pos..pos + content_length).unwrap_or(&[]);
    let body = String::from_utf8_lossy(body_bytes).into_owned();
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

pub(crate) fn trusted_origin(origin: &str) -> bool {
    let origin = origin.trim();
    let Some(rest) = origin.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
    !authority.is_empty()
        && !authority.contains('@')
        && (authority == "spotify.com" || authority.ends_with(".spotify.com"))
        && !authority.contains(':')
}

pub(crate) fn constant_time_equals(left: &str, right: &str) -> bool {
    let a = left.as_bytes();
    let b = right.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for index in 0..a.len() {
        diff |= a[index] ^ b[index];
    }
    diff == 0
}

pub(crate) fn parse_bearer(value: &str) -> Option<&str> {
    let (scheme, token) = value.trim().split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then_some(token.trim())
}

pub(crate) fn write_http_response(
    mut stream: TcpStream,
    status: u16,
    reason: &str,
    body: &str,
    origin: Option<&str>,
) {
    let cors = origin.filter(|value| trusted_origin(value)).map(|value| format!(
        "Access-Control-Allow-Origin: {value}\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Allow-Private-Network: true\r\nAccess-Control-Max-Age: 300\r\nVary: Origin\r\n"
    )).unwrap_or_default();
    // Two writes avoid copying the rebuilt payload.
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\nContent-Length: {}\r\n{}\r\n",
        body.len(), cors
    );
    let _ = stream.write_all(head.as_bytes());
    if !body.is_empty() {
        let _ = stream.write_all(body.as_bytes());
    }
    let _ = stream.flush();
}

/// Substring parsing reads the first key; duplicates, escapes and the legacy
/// alias would make scope ambiguous, so every action rejects them.
fn ambiguous_body(body: &str) -> bool {
    let flat = body.trim();
    !flat.starts_with('{')
        || !flat.ends_with('}')
        || flat.matches('{').count() != 1
        || flat.matches('}').count() != 1
        || body.contains('\\')
        || ["action", "role", "identity", "tag", "capMB", "pid", "creation", "enabled", "optimizeWhenBackground", "optimizeWhenMinimized", "optimizeWhenHidden", "hiddenDelaySeconds", "refreshIntervalMs", "focused", "visible"]
            .iter()
            .any(|key| body.matches(&format!("\"{key}\"")).count() > 1)
        || (body.contains("\"role\"") && body.contains("\"identity\""))
}

fn manual_cap_key(
    state: &AppState,
    body: &str,
    action: &str,
) -> Result<(ProcessRole, Option<String>), String> {
    if !state.settings.enabled {
        return Err(format!(
            "Enable Memory Sentry before {action} a manual limit."
        ));
    }
    let role = parse_json_string(body, "role")
        .or_else(|| parse_json_string(body, "identity"))
        .and_then(|value| ProcessRole::from_label(&value))
        .ok_or_else(|| "A valid process role is required.".to_string())?;
    let tag = parse_json_string(body, "tag");
    if tag.is_none() && body.contains("\"tag\"") {
        return Err("A valid process tag is required.".to_string());
    }
    if let Some(tag) = &tag {
        if !valid_tag(tag) {
            return Err("A valid process tag is required.".to_string());
        }
    }
    Ok((role, tag))
}

pub(crate) fn set_manual_cap(state: &mut AppState, body: &str) -> Result<(), String> {
    let key = manual_cap_key(state, body, "setting")?;
    let cap_mb = parse_json_number(body, "capMB")
        .and_then(|value| u32::try_from(value).ok())
        .ok_or("A whole-number limit is required.")?;
    if !(MIN_CAP_MB..=MAX_CAP_MB).contains(&cap_mb) {
        return Err(format!(
            "Manual limits must be between {MIN_CAP_MB} and {MAX_CAP_MB} MB."
        ));
    }
    if !state.settings.manual_role_caps.contains_key(&key)
        && state.settings.manual_role_caps.len() >= MAX_MANUAL_CAPS
    {
        return Err("Too many manual limits.".to_string());
    }
    let previous = state.settings.manual_role_caps.insert(key.clone(), cap_mb);
    save_manual_cap(state, key, previous)
}

fn save_manual_cap(
    state: &mut AppState,
    key: (ProcessRole, Option<String>),
    previous: Option<u32>,
) -> Result<(), String> {
    if let Err(error) = write_settings(&state.settings_path, &state.settings) {
        rollback(&mut state.settings.manual_role_caps, key, previous);
        return Err(error);
    }
    maybe_episode_optimize(state, now_ms(), memory_pressure());
    Ok(())
}

pub(crate) fn clear_manual_cap(state: &mut AppState, body: &str) -> Result<(), String> {
    let key = manual_cap_key(state, body, "clearing")?;
    let previous = state.settings.manual_role_caps.remove(&key);
    if previous.is_none() {
        return Ok(());
    }
    save_manual_cap(state, key, previous)
}

pub(crate) fn update_config(state: &mut AppState, body: &str) -> Result<(), String> {
    let mut next = state.settings.clone();
    if let Some(value) = parse_json_bool(body, "enabled") {
        next.enabled = value;
    }
    if let Some(value) = parse_json_bool(body, "optimizeWhenBackground") {
        next.optimize_when_background = value;
    }
    if let Some(value) = parse_json_bool(body, "optimizeWhenMinimized") {
        next.optimize_when_minimized = value;
    }
    if let Some(value) = parse_json_bool(body, "optimizeWhenHidden") {
        next.optimize_when_hidden = value;
    }
    if !next.optimize_when_background && !next.optimize_when_minimized && !next.optimize_when_hidden {
        next.optimize_when_background = true;
    }
    next.hidden_delay_seconds = parse_json_number_f64(body, "hiddenDelaySeconds")
        .unwrap_or(next.hidden_delay_seconds)
        .clamp(MIN_HIDDEN_DELAY_SECONDS, MAX_HIDDEN_DELAY_SECONDS);
    next.refresh_interval_ms = parse_json_number(body, "refreshIntervalMs")
        .unwrap_or(next.refresh_interval_ms)
        .clamp(MIN_REFRESH_INTERVAL_MS, MAX_REFRESH_INTERVAL_MS);

    let disabling = state.settings.enabled && !next.enabled;
    // Failed write leaves settings live.
    write_settings(&state.settings_path, &next)?;
    state.settings = next;
    log_event(
        state,
        format!(
            "Settings updated: enabled={}, hiddenDelaySeconds={}, optimizeWhen(bg/min/hidden)={}/{}/{}",
            state.settings.enabled,
            state.settings.hidden_delay_seconds,
            state.settings.optimize_when_background,
            state.settings.optimize_when_minimized,
            state.settings.optimize_when_hidden
        ),
        "info",
    );
    if disabling {
        // Release now; failures keep retrying while disabled.
        let (_, failed) = restore_all(state, "plugin disabled");
        if failed > 0 {
            // Disabled observe misses orphan records; queue explicitly.
            queue_retry(state, episode::Action::ReleaseAll, now_ms());
            log_event(
                state,
                format!(
                    "Memory Sentry is disabled; retrying restoration of {failed} remaining process limit(s)."
                ),
                "warn",
            );
        }
    }
    maybe_episode_optimize(state, now_ms(), memory_pressure());
    Ok(())
}

pub(crate) fn api_action(state: &mut AppState, body: &str) -> (u16, &'static str, String) {
    if ambiguous_body(body) {
        return (400, "Bad Request", error_payload("bad_request", "Invalid request."));
    }
    let action = parse_json_string(body, "action").unwrap_or_default();
    let foreign: &[&str] = match action.as_str() {
        "setManualCap" => &["pid", "creation"],
        "clearManualCap" => &["pid", "creation", "capMB"],
        "trimProcess" => &["role", "identity", "tag", "capMB"],
        "trimRole" => &["identity", "tag", "capMB", "pid", "creation"],
        "shutdown" => &["role", "identity", "tag", "capMB", "pid", "creation"],
        _ => &[],
    };
    if foreign.iter().any(|key| body.contains(&format!("\"{key}\""))) {
        return (400, "Bad Request", error_payload("bad_request", "Invalid request."));
    }
    let result = match action.as_str() {
        "setManualCap" => set_manual_cap(state, body),
        "clearManualCap" => clear_manual_cap(state, body),
        "trimProcess" => {
            let pid = parse_json_number(body, "pid").and_then(|v| u32::try_from(v).ok());
            let creation = parse_json_string(body, "creation").and_then(|v| v.parse::<u64>().ok());
            match (pid, creation) {
                (Some(pid), Some(creation_time)) => {
                    trim_manual(state, TrimTarget::Process(episode::ProcessId { pid, creation_time }))
                }
                _ => Err("A process identity is required.".to_string()),
            }
        }
        "trimRole" => match parse_json_string(body, "role")
            .and_then(|value| ProcessRole::from_label(&value))
        {
            Some(role) => trim_manual(state, TrimTarget::Role(role)),
            None => Err("A valid process role is required.".to_string()),
        },
        "shutdown" => {
            // Only partial shutdown forgets caps; full shutdown exits.
            let result = restore_all(state, "installer shutdown request");
            if result.1 > 0 {
                state.policy.forget_caps();
                queue_retry(state, episode::Action::ReleaseAll, now_ms());
                return (409, "Conflict", error_payload("restore_incomplete", "Some process limits could not be released yet."));
            }
            state.shutdown_requested = true;
            return (200, "OK", "{\"ok\":true,\"contractVersion\":1}".to_string());
        }
        _ => return (400, "Bad Request", error_payload("unknown_action", "Unknown action.")),
    };
    match result {
        Ok(()) => (200, "OK", format!("{{\"ok\":true,\"contractVersion\":1,\"status\":{}}}", status_payload(state))),
        Err(error) => (400, "Bad Request", error_payload("bad_request", &error)),
    }
}

pub(crate) fn apply_window_state(state: &mut AppState, body: &str, now: u64) {
    let focused = parse_json_bool(body, "focused").unwrap_or(false);
    let visible = parse_json_bool(body, "visible").unwrap_or(false);
    state.client_foreground = focused && visible;
    state.client_state_at_ms = now;
    // Focus return lifts now.
    maybe_episode_optimize(state, now, memory_pressure());
}

pub(crate) fn handle_http_request(stream: TcpStream, shared: SharedState) {
    let mut stream = stream;
    let request = match read_http_request(&mut stream) {
        Ok(request) => request,
        Err(error) => {
            write_http_response(
                stream,
                400,
                "Bad Request",
                &error_payload("bad_request", &error),
                None,
            );
            return;
        }
    };
    let origin = request
        .headers
        .get("origin")
        .map(String::as_str)
        .unwrap_or("");
    let host = request
        .headers
        .get("host")
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    let port = shared
        .lock()
        .ok()
        .map(|state| state.settings.port)
        .unwrap_or(DEFAULT_PORT);
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        write_http_response(
            stream,
            403,
            "Forbidden",
            &error_payload("host_not_allowed", "Host is not allowed."),
            None,
        );
        return;
    }
    if !trusted_origin(origin) {
        write_http_response(
            stream,
            403,
            "Forbidden",
            &error_payload("origin_not_allowed", "Origin is not allowed."),
            None,
        );
        return;
    }
    if request.method == "OPTIONS" {
        write_http_response(stream, 204, "No Content", "", Some(origin));
        return;
    }

    let mut state = match shared.lock() {
        Ok(state) => state,
        Err(_) => {
            write_http_response(
                stream,
                500,
                "Internal Server Error",
                &error_payload("state_unavailable", "State unavailable."),
                Some(origin),
            );
            return;
        }
    };
    let auth = request
        .headers
        .get("authorization")
        .and_then(|value| parse_bearer(value));
    if !auth
        .map(|value| constant_time_equals(value, &state.settings.token))
        .unwrap_or(false)
    {
        write_http_response(
            stream,
            403,
            "Forbidden",
            &error_payload("invalid_token", "Invalid local token."),
            Some(origin),
        );
        return;
    }

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/api/status") => {
            state.last_status_request_ms = now_ms();
            let payload = status_payload(&state);
            write_http_response(stream, 200, "OK", &payload, Some(origin));
        }
        ("POST", path) if path != "/api/action" && ambiguous_body(&request.body) => {
            let payload = error_payload("bad_request", "Invalid request.");
            write_http_response(stream, 400, "Bad Request", &payload, Some(origin));
        }
        ("POST", "/api/window-state") => {
            apply_window_state(&mut state, &request.body, now_ms());
            write_http_response(stream, 200, "OK", r#"{"ok":true,"contractVersion":1}"#, Some(origin));
        }
        ("POST", "/api/config") => match update_config(&mut state, &request.body) {
            Ok(()) => {
                let payload = format!(
                    "{{\"ok\":true,\"contractVersion\":1,\"config\":{}}}",
                    public_config(&state.settings)
                );
                write_http_response(stream, 200, "OK", &payload, Some(origin));
            }
            Err(error) => {
                let payload = error_payload("bad_request", &error);
                write_http_response(stream, 400, "Bad Request", &payload, Some(origin));
            }
        },
        ("POST", "/api/action") => {
            let (status, reason, payload) = api_action(&mut state, &request.body);
            write_http_response(stream, status, reason, &payload, Some(origin));
        }
        _ => write_http_response(
            stream,
            404,
            "Not Found",
            &error_payload("not_found", "Endpoint not found."),
            Some(origin),
        ),
    }
}

pub(crate) fn start_api(shared: SharedState) -> Result<(), String> {
    let port = shared
        .lock()
        .map_err(|_| "State lock poisoned")?
        .settings
        .port;
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|error| format!("Could not bind local API on 127.0.0.1:{port}: {error}"))?;
    // Blocking accept avoids waking 50 times a second.
    thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let clone = Arc::clone(&shared);
                    // Shallow handler, heap payloads: small explicit stack.
                    let _ = thread::Builder::new()
                        .stack_size(512 * 1024)
                        .spawn(move || handle_http_request(stream, clone));
                }
                // No busy-spin on accept failure.
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        }
    });
    Ok(())
}

/// Shared by health check and shutdown.
pub(crate) fn loopback_request(
    port: u16,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
    timeout: Duration,
) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("Could not connect to the local API on port {port}: {e}"))?;
    stream.set_read_timeout(Some(timeout)).ok();
    stream.set_write_timeout(Some(timeout)).ok();
    let body = body.unwrap_or("");
    let content = if body.is_empty() {
        String::new()
    } else {
        format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len())
    };
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://xpui.app.spotify.com\r\nAuthorization: Bearer {token}\r\n{content}Connection: close\r\n\r\n{body}"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("Could not send the local API request: {e}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|e| format!("Could not read the local API response: {e}"))?;
    Ok(response)
}

pub(crate) fn request_status(port: u16, token: &str) -> Result<(), String> {
    let response = loopback_request(
        port,
        token,
        "GET",
        "/api/status",
        None,
        Duration::from_millis(700),
    )?;
    if response.starts_with("HTTP/1.1 200") {
        return Ok(());
    }
    let status = response.lines().next().unwrap_or("No HTTP response");
    let detail = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.trim())
        .unwrap_or("");
    Err(if detail.is_empty() {
        format!("Local API health check returned {status}")
    } else {
        format!("Local API health check returned {status}: {detail}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // shortcut: framing limits need live runs; tests cover pure helpers.

    #[test]
    fn json_quote_escapes_every_response_breaking_character() {
        let window_title = "Spotify \"Premium\" \\e\n\r\t\x01 ok";
        assert_eq!(
            json_quote(window_title),
            r#""Spotify \"Premium\" \\e\n\r\t\u0001 ok""#
        );
        let quoted = json_quote("a\"b\\c d");
        assert_eq!(quoted, r#""a\"b\\c d""#);
    }

    #[test]
    fn trusted_origin_accepts_only_the_origin_allowlist() {
        assert!(trusted_origin("https://xpui.app.spotify.com"));
        assert!(trusted_origin("https://open.spotify.com/"));
        assert!(trusted_origin("  https://spotify.com  "));
        assert!(!trusted_origin("https://evil-spotify.com"));
        assert!(!trusted_origin("https://spotify.com.evil.io"));
        assert!(!trusted_origin("http://spotify.com"));
        assert!(!trusted_origin("https://spotify.com:38472"));
        assert!(!trusted_origin("https://user@spotify.com"));
        assert!(!trusted_origin(""));
    }

    #[test]
    fn bearer_tokens_only_parse_from_the_bearer_scheme() {
        assert_eq!(parse_bearer("Bearer abc"), Some("abc"));
        assert_eq!(parse_bearer(" bearer  token "), Some("token"));
        assert_eq!(parse_bearer("Basic abc"), None);
        assert_eq!(parse_bearer("Bearer"), None);
        assert_eq!(parse_bearer(""), None);
    }

    #[test]
    fn constant_time_compare_agrees_with_equality() {
        let token = "a".repeat(64);
        assert!(constant_time_equals(&token, &token));
        assert!(!constant_time_equals(&token, "b".repeat(64).as_str()));
        assert!(!constant_time_equals(&token, &token[..63]));
        assert!(constant_time_equals("", ""));
    }

    #[test]
    fn contract_v1_fixtures_match_the_wire_shape() {
        // Shared with the TypeScript decoder tests; both sides read the same files.
        let status = include_str!("../../../contract/fixtures/status.json");
        let config = include_str!("../../../contract/fixtures/config.json");
        let error = include_str!("../../../contract/fixtures/error.json");
        for fixture in [status, config, error] {
            assert!(fixture.contains("\"contractVersion\": 1"), "{fixture}");
        }
        for key in [
            "helper", "architecture", "spotify", "windowState", "config", "policy", "memory",
            "targets", "defaultCapMB", "roleManualCapMB", "tagManualCapMB", "telemetry", "lastError", "recentEvents",
        ] {
            assert!(status.contains(&format!("\"{key}\"")), "fixture key {key}");
        }
        for key in ["enabled", "hiddenDelaySeconds", "refreshIntervalMs", "policy", "minMB", "maxMB"] {
            assert!(config.contains(&format!("\"{key}\"")), "config fixture key {key}");
        }
        assert!(error.contains("\"errorCode\": \"bad_request\""));
        assert_eq!(
            error_payload("bad_request", "Nope."),
            r#"{"ok":false,"contractVersion":1,"error":"Nope.","errorCode":"bad_request"}"#
        );
    }

    #[test]
    fn non_finite_numbers_serialize_as_zero_or_null() {
        assert_eq!(json_num(f64::NAN), "0");
        assert_eq!(json_num(f64::INFINITY), "0");
        assert_eq!(json_optional_number(Some(f64::NAN)), "null");
        assert_eq!(json_optional_number(Some(12.5)), "12.500");
        assert_eq!(json_optional_string(None), "null");
    }
}
