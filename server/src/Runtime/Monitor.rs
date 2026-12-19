//! The Spotify process monitor. This module owns the polling loop and everything derived from it:
//! discovering processes through MemLeash's scan, feeding observations to the Core episode
//! policy, executing its actions through MemLeash, and tracking the foreground/background
//! window state. The shared types, constants and path/time helpers live in the parent module
//! and reach this one through `use super::*;`.

use memory_sentry_core::episode;
use memory_sentry_core::{
    estimate_cpu_percent, estimate_faults_per_second, faults_since, MemoryPressure, ProcessRole,
    MAX_CAP_MB, MIN_CAP_MB,
};
use memory_sentry_windows as windows;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;
use super::*;

// The Spotify profile is MemLeash's Chromium preset, classification only: role limits live in
// the Core policy, so the preset's RoleConfigs are dropped instead of placeholdered locally.
pub(crate) fn spotify_profile() -> &'static memleash::AppProfile {
    static PROFILE: std::sync::OnceLock<memleash::AppProfile> = std::sync::OnceLock::new();
    PROFILE.get_or_init(|| memleash::AppProfile::chromium("Spotify.exe").classification_only())
}

pub(crate) fn role_from_label(label: &str) -> ProcessRole {
    match label {
        "Main" => ProcessRole::Main,
        "GPU" => ProcessRole::Gpu,
        "Renderer" => ProcessRole::Renderer,
        "Utility" => ProcessRole::Utility,
        "Crashpad" => ProcessRole::Crashpad,
        "Audio" => ProcessRole::Audio,
        _ => ProcessRole::Helper,
    }
}

/// One scanned process as a dashboard/monitor row. Role, identity, sub-label and the
/// principal marker come from the scan's classification.
pub(crate) fn row_from_scanned(process: memleash::ScannedProcess) -> windows::ProcessRow {
    let metrics = process.metrics;
    windows::ProcessRow {
        pid: process.info.id.pid,
        ppid: process.info.parent_pid,
        cmd: process.command_line.unwrap_or_default(),
        role: process.role,
        identity: process.identity,
        sub_label: process.sub_label,
        creation: process.info.id.creation_time,
        cpu_time_ms: metrics.map(|m| m.cpu_time_ms).unwrap_or(0.0),
        cpu_percent: None,
        working_set_mb: metrics.map(|m| m.working_set_mb),
        private_working_set_mb: metrics.and_then(|m| m.private_working_set_mb),
        private_mb: metrics.and_then(|m| m.private_mb),
        page_fault_count: metrics.map(|m| m.page_fault_count),
        page_faults_delta: None,
        page_faults_per_sec: None,
        error_code: if metrics.is_none() { -1 } else { 0 },
        audio_active: process.is_audio,
        is_main: process.is_main,
    }
}

/// Discovery through MemLeash's scan, fail-closed: a partial or broad failure is a discovery
/// error, never an accepted snapshot. Any skipped process means the tree may be missing its
/// root or a capped child, and accepting it would release or mis-attribute caps; a process
/// that merely exited mid-scan costs one rejected pass. Unreadable audio sessions would strip
/// the audio process of its protection, and every command line unreadable is the broad failure
/// the old PowerShell fallback covered: identities would collapse to bare roles.
fn scan_snapshot() -> Result<windows::Snapshot, String> {
    let scan = memleash::scan(spotify_profile()).map_err(|error| error.to_string())?;
    adapt_scan(scan)
}

pub(crate) fn adapt_scan(scan: memleash::AppSnapshot) -> Result<windows::Snapshot, String> {
    if !scan.audio_available {
        return Err("audio sessions could not be read during discovery".to_string());
    }
    if scan.skipped_processes > 0 {
        return Err(format!(
            "{} Spotify process(es) could not be read during discovery",
            scan.skipped_processes
        ));
    }
    if !scan.processes.is_empty()
        && scan.processes.iter().all(|p| p.command_line.is_none())
    {
        return Err("no Spotify command line could be read during discovery".to_string());
    }
    Ok(windows::Snapshot {
        processes: scan.processes.into_iter().map(row_from_scanned).collect(),
        captured_at_ms: 0,
    })
}

pub(crate) fn build_state(base: PathBuf, settings: Settings) -> AppState {
    let policy = episode::Policy::new(episode_config(&settings));
    AppState {
        settings_path: base.join("settings.json"),
        backup_path: base.join("working-set-backup.tsv"),
        log_path: base.join("logs").join("helper.log"),
        settings,
        started_at: iso_now(),
        snapshot: windows::Snapshot::default(),
        snapshot_ok: false,
        root_pid: None,
        window_title: String::new(),
        window_state: episode::WindowState::Unknown,
        window_state_label: "not-detected",
        window_state_reason: "startup".to_string(),
        hidden_since_ms: 0,
        client_foreground: false,
        client_state_at_ms: 0,
        last_memory_sample_at_ms: 0,
        last_status_request_ms: 0,
        active_caps: BTreeMap::new(),
        policy,
        pending_actions: Vec::new(),
        page_fault_baselines: BTreeMap::new(),
        cpu_baselines: BTreeMap::new(),
        telemetry: Telemetry::default(),
        recent_events: VecDeque::new(),
        last_error: String::new(),
        last_action: None,
        shutdown_requested: false,
        current_pressure: memory_pressure(),
    }
}

pub fn run_monitor() -> Result<(), String> {
    windows::detect_supported_client_os()?;
    migrate_legacy_layout()?;
    let base = data_dir()?;
    fs::create_dir_all(base.join("logs")).map_err(|e| e.to_string())?;
    let settings_path = base.join("settings.json");
    let settings = match load_settings(&settings_path) {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!(
                "Recovering unusable settings at {}: {error}",
                settings_path.display()
            );
            bootstrap_default_settings(&settings_path)?
        }
    };
    let _instance = windows::acquire_single_instance()?;
    let mut state = build_state(base.clone(), settings);
    for record in load_backup_file(&state.backup_path) {
        state.active_caps.insert(record.pid, record);
    }
    startup_recovery_with(&mut state, now_ms(), |state| {
        restore_all(state, "recovery at startup")
    });
    let pid_file = base.join("helper.pid");
    let _ = fs::write(&pid_file, std::process::id().to_string());

    let shared = Arc::new(Mutex::new(state));
    if let Err(error) = start_api(Arc::clone(&shared)) {
        let _ = fs::remove_file(&pid_file);
        return Err(error);
    }
    let (tx, rx) = mpsc::channel::<Result<windows::Snapshot, String>>();
    let snapshot_shared = Arc::clone(&shared);
    thread::spawn(move || loop {
        let result = scan_snapshot();
        // Stamp the observation instant before handing the snapshot over: the main loop drains the
        // channel up to a poll interval later, and CPU windows measured from that acceptance time
        // would be too short, inflating the next percentage.
        let result = result.map(|mut snapshot| {
            snapshot.captured_at_ms = now_ms();
            snapshot
        });
        if tx.send(result).is_err() {
            break;
        }
        // Refresh the process list sooner while the dashboard is watching; otherwise keep the economical
        // background interval. Discovery is in-process, so neither cadence spawns a subprocess.
        let watched = snapshot_shared
            .lock()
            .map(|s| now_ms().saturating_sub(s.last_status_request_ms) < WATCH_STALE_MS)
            .unwrap_or(false);
        let interval = if watched { WATCH_SNAPSHOT_MS } else { SNAPSHOT_INTERVAL_MS };
        thread::sleep(Duration::from_millis(interval));
    });

    {
        let mut s = shared.lock().map_err(|_| "State lock poisoned")?;
        log_event(&mut s, format!("Memory Sentry {VERSION} started. Supported OS: Windows 10/11. Episode policy, manual limits {MIN_CAP_MB}-{MAX_CAP_MB} MB. No external telemetry."), "info");
    }

    loop {
        while let Ok(snapshot_result) = rx.try_recv() {
            let mut s = match shared.lock() {
                Ok(s) => s,
                Err(_) => return Err("State lock poisoned".to_string()),
            };
            apply_snapshot_result(&mut s, snapshot_result);
        }

        let should_shutdown = {
            let mut s = match shared.lock() {
                Ok(s) => s,
                Err(_) => return Err("State lock poisoned".to_string()),
            };
            monitor_pass_with(
                &mut s,
                now_ms(),
                memleash::foreground_pid,
                observe_window_state,
                refresh_memory,
                maybe_episode_optimize,
            )
        };
        if should_shutdown {
            break;
        }
        thread::sleep(Duration::from_millis(FOCUS_POLL_INTERVAL_MS));
    }

    let mut s = shared.lock().map_err(|_| "State lock poisoned")?;
    shutdown_recovery_with(&mut s, |state| restore_all(state, "server shutdown"));
    let _ = fs::remove_file(&pid_file);
    Ok(())
}

/// Startup recovery over the restore seam: records a previous run left
/// are released before the API starts, and a failure is queued for the
/// retry queue — the policy has no bookkeeping for those records, so it
/// would never emit this release itself. The selective retry releases
/// only records no episode desires.
pub(crate) fn startup_recovery_with(
    state: &mut AppState,
    now: u64,
    restore: impl FnOnce(&mut AppState) -> (usize, usize),
) {
    if state.active_caps.is_empty() {
        return;
    }
    let result = restore(state);
    if result.1 > 0 {
        queue_retry(state, episode::Action::ReleaseAll, now);
    }
    log_event(
        state,
        format!(
            "Startup recovery: {} restored/gone, {} pending.",
            result.0, result.1
        ),
        if result.1 > 0 { "warn" } else { "info" },
    );
}

/// Final restore after the monitor loop exits, over the same seam.
pub(crate) fn shutdown_recovery_with(
    state: &mut AppState,
    restore: impl FnOnce(&mut AppState) -> (usize, usize),
) {
    let result = restore(state);
    log_event(
        state,
        format!(
            "Shutdown recovery: {} restored/gone, {} pending.",
            result.0, result.1
        ),
        if result.1 > 0 { "error" } else { "info" },
    );
}

/// One discovery result into the state: a failed scan marks the snapshot
/// not-ok (so no pass trusts the stale tree) and logs once per error.
pub(crate) fn apply_snapshot_result(
    state: &mut AppState,
    snapshot_result: Result<windows::Snapshot, String>,
) {
    match snapshot_result {
        Ok(snapshot) => accept_snapshot(state, snapshot),
        Err(error) => {
            state.snapshot_ok = false;
            let message = format!("Process discovery failed: {error}");
            if state.last_error != message {
                log_event(state, message, "error");
            }
        }
    }
}

/// One monitor-loop pass over its seams: observe the window, record any
/// transition before the episode pass reads it, refresh memory on its
/// cadence, run the episode pass, and report whether shutdown was
/// requested. The seams keep the wiring itself testable; production
/// passes the live foreground/window/memory/episode functions.
pub(crate) fn monitor_pass_with(
    state: &mut AppState,
    now: u64,
    foreground_pid: impl FnOnce() -> Option<u32>,
    observe: impl FnOnce(&mut AppState, bool) -> (episode::WindowState, &'static str, String),
    refresh: impl FnOnce(&mut AppState, u64),
    optimize: impl FnOnce(&mut AppState, u64),
) -> bool {
    let is_foreground = spotify_process_is_foreground(
        foreground_pid(),
        state.snapshot.processes.iter().map(|process| process.pid),
    );
    let (current_window_state, label, reason) = observe(state, is_foreground);
    if current_window_state != state.window_state || label != state.window_state_label {
        let message = format!("Spotify window state: {label} ({reason})");
        state.window_state = current_window_state;
        state.window_state_label = label;
        state.window_state_reason = reason;
        log_event(state, message, "info");
    }
    let watched = now.saturating_sub(state.last_status_request_ms) < WATCH_STALE_MS;
    // The watched memory cadence is now a user-tunable setting (the dashboard refresh rate),
    // already clamped on load; the idle cadence stays the economical fixed interval.
    let memory_interval = if watched {
        state.settings.refresh_interval_ms
    } else {
        MEMORY_SAMPLE_INTERVAL_MS
    };
    if now.saturating_sub(state.last_memory_sample_at_ms) >= memory_interval {
        refresh(state, now);
    }
    optimize(state, now);
    state.shutdown_requested
}

pub(crate) fn accept_snapshot(state: &mut AppState, mut snapshot: windows::Snapshot) {
    let sampled_at = now_ms();
    // Baselines pair with the moment the counters were captured, not with this acceptance time: the
    // channel can hold a snapshot for up to a full poll interval, and stamping it late would shrink
    // the window the next writer divides against and inflate its percentage.
    let observed_at = if snapshot.captured_at_ms > 0 { snapshot.captured_at_ms } else { sampled_at };
    for process in &mut snapshot.processes {
        let key = target_key(process.pid, process.creation);
        // The percentage divides by the exact age of the shared cpu baseline, never by the nominal
        // snapshot window. refresh_memory advances that baseline on its own (faster) cadence, so
        // reusing the previous snapshot's accumulated cpu_time over this wider window would dilute
        // every reading. Both writers store (cpu ms, observed at) so each delta pairs with its own
        // elapsed time.
        process.cpu_percent = state
            .cpu_baselines
            .get(&key)
            .copied()
            .and_then(|(previous_cpu, previous_at)| {
                estimate_cpu_percent(
                    previous_cpu,
                    process.cpu_time_ms as u64,
                    observed_at.saturating_sub(previous_at),
                )
            })
            .map(|value| (value * 10.0).round() / 10.0);
        state
            .cpu_baselines
            .insert(key, (process.cpu_time_ms as u64, observed_at));
        // Page faults follow the same contract as the cpu percentage above: the delta and the rate are
        // taken against the exact baseline this snapshot read, and the baseline carries when it was
        // captured so the next reader - whichever cadence it runs on - divides by its own window.
        let previous_faults = state.page_fault_baselines.get(&key).copied();
        process.page_faults_delta = previous_faults
            .zip(process.page_fault_count)
            .map(|((previous, _), current)| faults_since(previous, current));
        process.page_faults_per_sec = previous_faults
            .zip(process.page_fault_count)
            .and_then(|((previous, previous_at), current)| {
                estimate_faults_per_second(
                    previous,
                    current,
                    observed_at.saturating_sub(previous_at),
                )
            });
        if let Some(current) = process.page_fault_count {
            state
                .page_fault_baselines
                .insert(key, (current, observed_at));
        }
    }

    state.snapshot = snapshot;
    state.snapshot_ok = true;
    // Window state is observed once per cycle in the monitor loop, which also logs transitions;
    // observing here too would consume the transition before the loop could report it.
    state.last_error.clear();
    let active: std::collections::BTreeMap<u32, u64> = state
        .snapshot
        .processes
        .iter()
        .map(|p| (p.pid, p.creation))
        .collect();
    state
        .cpu_baselines
        .retain(|(pid, creation), _| active.get(pid).copied() == Some(*creation));
}

pub(crate) fn spotify_process_is_foreground(
    foreground_pid: Option<u32>,
    spotify_process_ids: impl IntoIterator<Item = u32>,
) -> bool {
    foreground_pid
        .map(|pid| spotify_process_ids.into_iter().any(|spotify_pid| spotify_pid == pid))
        .unwrap_or(false)
}

pub(crate) fn descendants(state: &AppState) -> Vec<(windows::ProcessRow, ProcessRole)> {
    let Some(root_pid) = state.root_pid else {
        return Vec::new();
    };
    let ids = memleash::descendant_pids(
        state.snapshot.processes.iter().map(|p| (p.pid, p.ppid)),
        root_pid,
    );
    state
        .snapshot
        .processes
        .iter()
        .filter(|p| ids.contains(&p.pid))
        .map(|p| (p.clone(), role_from_label(&p.role)))
        .collect()
}

// In-memory bookkeeping key for one concrete process instance. The tuple is Copy, so the hot paths
// (every focus poll while hidden, every snapshot accept, every memory refresh) can key retry timers
// and fault baselines without allocating a String per process per pass.
pub(crate) fn target_key(pid: u32, creation: u64) -> (u32, u64) {
    (pid, creation)
}

pub(crate) fn persist_or_log(state: &mut AppState) -> bool {
    match persist_backups(state) {
        Ok(()) => true,
        Err(error) => {
            log_event(
                state,
                format!("Could not persist recovery data: {error}"),
                "error",
            );
            false
        }
    }
}

// Log suffix describing how a fixed limit landed: pinned, ceiling-only
// fallback after a Win32 pin error, and what the trim step did. Keeping the
// three apart is what makes the fallback visible in the log instead of
// looking like a pin.
fn fixed_limit_note(outcome: &memleash::PinOutcome) -> String {
    let trim = match outcome.trim {
        memleash::PinTrim::Trimmed => ", one-time trim requested",
        memleash::PinTrim::TrimFailed => ", one-time trim failed",
        memleash::PinTrim::NotRequested => "",
    };
    match &outcome.pin_error {
        None => format!(" pinned{trim}"),
        Some(error) => format!(" ceiling only, pin failed with a Win32 error ({error}){trim}"),
    }
}

/// Apply one episode cap. The recovery record carrying the new value is
/// durable before the limit changes; a crash between persist and apply
/// leaves a record claiming a cap that never landed, which the startup
/// release harmlessly returns to the defaults. On failure the previous
/// record (if any) is restored, so recovery never claims a limit that is
/// not in effect, and the caller queues the action for retry.
fn apply_episode_cap(
    state: &mut AppState,
    id: episode::ProcessId,
    role: ProcessRole,
    cap_mb: u32,
    trim_first: bool,
) -> Result<(), String> {
    apply_episode_cap_with_pin(state, id, role, cap_mb, trim_first, |trim_first| {
        memleash::pin_working_set(process_id(id.pid, id.creation_time), cap_mb, trim_first)
            .map_err(|error| error.to_string())
    })
}

/// Seam over the pin call so the persist-before-apply order, the
/// `trim_first` pass-through and the previous-record restore on failure
/// are testable without touching a real process.
pub(crate) fn apply_episode_cap_with_pin(
    state: &mut AppState,
    id: episode::ProcessId,
    role: ProcessRole,
    cap_mb: u32,
    trim_first: bool,
    pin: impl FnOnce(bool) -> Result<memleash::PinOutcome, String>,
) -> Result<(), String> {
    let previous = state
        .active_caps
        .get(&id.pid)
        .filter(|record| record.creation == id.creation_time)
        .cloned();
    if state.active_caps.contains_key(&id.pid) && previous.is_none() {
        // A stale record for a recycled PID: drop it without touching the
        // new process, whose own record is written below.
        state.active_caps.remove(&id.pid);
        if !persist_or_log(state) {
            return Err(
                "Could not clear stale recovery data; no memory limit was changed.".to_string(),
            );
        }
    }
    let manual = state.settings.manual_role_caps.contains_key(role.label());
    let mut record = previous
        .clone()
        .unwrap_or_else(|| BackupRecord::new(id.pid, id.creation_time, role, manual));
    record.record_applied_cap(role, cap_mb, manual);
    state.active_caps.insert(id.pid, record);
    if !persist_or_log(state) {
        restore_previous_record(state, id.pid, previous);
        return Err("Recovery data could not be saved; no memory limit was changed.".to_string());
    }
    match pin(trim_first) {
        Ok(outcome) => {
            log_event(
                state,
                format!(
                    "Applied {} limit to PID {} at {cap_mb} MB{}.",
                    role.label(),
                    id.pid,
                    fixed_limit_note(&outcome)
                ),
                "info",
            );
            Ok(())
        }
        Err(error) => {
            restore_previous_record(state, id.pid, previous);
            let _ = persist_or_log(state);
            Err(error)
        }
    }
}

fn restore_previous_record(state: &mut AppState, pid: u32, previous: Option<BackupRecord>) {
    match previous {
        Some(previous) => {
            state.active_caps.insert(pid, previous);
        }
        None => {
            state.active_caps.remove(&pid);
        }
    }
}

/// Release one record and log the outcome. Gone and reused PIDs are success: there is nothing
/// left to release and the new process must not be touched. The record only goes
/// away once the release is confirmed, so a failed release keeps it for the next retry.
fn release_and_log(
    state: &mut AppState,
    record: &BackupRecord,
    reason: &str,
) -> Result<(), ReleaseError> {
    release_and_log_with(state, record, reason, release_record)
}

/// Seam over the release call so record removal/preservation is testable
/// without touching a real process.
fn release_and_log_with(
    state: &mut AppState,
    record: &BackupRecord,
    reason: &str,
    release: impl FnOnce(&BackupRecord) -> Result<ReleaseOutcome, ReleaseError>,
) -> Result<(), ReleaseError> {
    match release(record) {
        Ok(ReleaseOutcome::Released) => log_event(
            state,
            format!(
                "Released working-set cap for {} PID {} ({reason}).",
                record.role, record.pid
            ),
            "info",
        ),
        Ok(ReleaseOutcome::ProcessGone) => log_event(
            state,
            format!("Removed recovery for exited PID {} ({reason}).", record.pid),
            "warn",
        ),
        Ok(ReleaseOutcome::PidReused) => log_event(
            state,
            format!(
                "PID {} was reused; did not touch the new process ({reason}).",
                record.pid
            ),
            "warn",
        ),
        Err(error) => return Err(error),
    }
    state.active_caps.remove(&record.pid);
    Ok(())
}

pub(crate) fn restore_one_record(
    state: &mut AppState,
    record: &BackupRecord,
    reason: &str,
) -> Result<(), String> {
    release_and_log(state, record, reason).map_err(|error| error.message)?;
    if !persist_or_log(state) {
        return Err(
            "The cap was released, but recovery data could not be updated.".to_string(),
        );
    }
    Ok(())
}

/// Access-denied counts as a failure everywhere: reporting success while a
/// cap may still sit on a protected process would drop the retry. The
/// durable record is preserved either way; only the log level is softer.
pub(crate) fn restore_all(state: &mut AppState, reason: &str) -> (usize, usize) {
    let records: Vec<BackupRecord> = state.active_caps.values().cloned().collect();
    restore_records(state, records, reason)
}

/// Release only the records the policy no longer desires. A queued
/// release-all retry (startup recovery, a failed foreground release) must
/// never lift a cap a later episode applied, but the stale records beside
/// it still release instead of waiting for that episode to end.
pub(crate) fn restore_undesired(state: &mut AppState, reason: &str) -> (usize, usize) {
    restore_undesired_with(state, reason, release_record)
}

/// Seam over the release call so the desired/undesired filter is testable:
/// a record the policy still desires is never released here, and a failed
/// release keeps its record.
pub(crate) fn restore_undesired_with(
    state: &mut AppState,
    reason: &str,
    release: impl FnMut(&BackupRecord) -> Result<ReleaseOutcome, ReleaseError>,
) -> (usize, usize) {
    let records: Vec<BackupRecord> = state
        .active_caps
        .values()
        .filter(|record| {
            state
                .policy
                .desired_cap(episode::ProcessId {
                    pid: record.pid,
                    creation_time: record.creation,
                })
                .is_none()
        })
        .cloned()
        .collect();
    restore_records_with(state, records, reason, release)
}

fn restore_records(
    state: &mut AppState,
    records: Vec<BackupRecord>,
    reason: &str,
) -> (usize, usize) {
    restore_records_with(state, records, reason, release_record)
}

fn restore_records_with(
    state: &mut AppState,
    records: Vec<BackupRecord>,
    reason: &str,
    mut release: impl FnMut(&BackupRecord) -> Result<ReleaseOutcome, ReleaseError>,
) -> (usize, usize) {
    if records.is_empty() {
        return (0, 0);
    }
    // Every record goes through the release call, which reports an exited or reused PID as
    // success. Resolving liveness from the snapshot first could discard a record without
    // releasing when discovery transiently omits a live capped process, stranding its limit
    // with nothing tracking it.
    let started = std::time::Instant::now();
    let mut restored_or_gone = 0usize;
    let mut failed = 0usize;
    for record in records {
        match release_and_log_with(state, &record, reason, &mut release) {
            Ok(()) => restored_or_gone += 1,
            Err(error) => {
                failed += 1;
                log_event(
                    state,
                    format!("{}; recovery was preserved.", error.message),
                    if error.access_denied { "warn" } else { "error" },
                );
            }
        }
    }
    let _ = persist_or_log(state);
    state.telemetry.last_restore_duration_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
    state.telemetry.last_restore_at = Some(iso_now());
    state.telemetry.last_restore_restored = restored_or_gone as u32;
    state.telemetry.last_restore_failures = failed as u32;
    (restored_or_gone, failed)
}

/// Coarse system memory pressure for the episode policy. The primary signal is the OS memory
/// resource notification, the same Low/High condition Windows uses to ask applications to shrink
/// or grow; the available/total ratio is only a fallback when the notification cannot be read.
pub(crate) fn pressure_from_availability(
    availability: memleash::MemoryAvailability,
) -> MemoryPressure {
    match availability {
        memleash::MemoryAvailability::Low => MemoryPressure::Low,
        memleash::MemoryAvailability::High => MemoryPressure::High,
        memleash::MemoryAvailability::Normal => MemoryPressure::Normal,
    }
}

pub(crate) fn pressure_from_system_memory(memory: memleash::SystemMemory) -> MemoryPressure {
    let available_pct = if memory.total_mb > 0 {
        memory
            .available_mb
            .saturating_mul(100)
            .checked_div(memory.total_mb)
            .unwrap_or(100)
    } else {
        100
    };
    if memory.load_percent >= 90 || available_pct <= 10 {
        MemoryPressure::Low
    } else if available_pct >= 40 {
        MemoryPressure::High
    } else {
        MemoryPressure::Normal
    }
}

fn memory_pressure() -> MemoryPressure {
    use std::sync::OnceLock;
    static WATCHER: OnceLock<Option<memleash::MemoryWatcher>> = OnceLock::new();
    // The notification handles live for the process; re-creating them per pass would churn handles
    // at the monitor cadence.
    if let Some(watcher) = WATCHER.get_or_init(|| memleash::MemoryWatcher::new().ok()) {
        if let Ok(availability) = watcher.availability() {
            return pressure_from_availability(availability);
        }
    }
    match memleash::system_memory() {
        Ok(memory) => pressure_from_system_memory(memory),
        Err(_) => MemoryPressure::Normal,
    }
}

pub(crate) fn snapshot_fresh(state: &AppState, now: u64) -> bool {
    // Freshness is the capture instant, not when the loop accepted the
    // snapshot: a snapshot held in the channel is already that old.
    state.snapshot_ok
        && state.snapshot.captured_at_ms > 0
        && now.saturating_sub(state.snapshot.captured_at_ms) <= SNAPSHOT_STALE_MS
}

/// Settings as an episode-policy configuration. The delay and the three
/// trigger toggles are the existing settings, not a second copy; manual
/// limits are per role and already range-checked on load and on save.
pub(crate) fn episode_config(settings: &Settings) -> episode::Config {
    let triggers = episode::Triggers::new(
        settings.optimize_when_minimized,
        settings.optimize_when_background,
        settings.optimize_when_hidden,
    )
    .unwrap_or_default();
    let mut config = episode::Config::new(
        settings.enabled,
        triggers,
        (settings.hidden_delay_seconds * 1000.0) as u64,
    );
    for (label, cap_mb) in &settings.manual_role_caps {
        if !ProcessRole::is_known_label(label) {
            continue;
        }
        let role = role_from_label(label);
        config = config.with_manual_cap(role, Some((*cap_mb).clamp(MIN_CAP_MB, MAX_CAP_MB)));
    }
    config
}

/// Execute one policy action through MemLeash, in the order the policy
/// emitted it (housekeeping first under scarcity). Identity is revalidated
/// by the library on every call.
fn execute_action(
    state: &mut AppState,
    action: episode::Action,
    targets: &[(windows::ProcessRow, ProcessRole)],
) -> Result<(), String> {
    execute_action_with(
        state,
        action,
        targets,
        |state, id, role| {
            memleash::empty_working_set(process_id(id.pid, id.creation_time))
                .map_err(|error| error.to_string())?;
            log_event(
                state,
                format!("Trimmed {} PID {}.", role.label(), id.pid),
                "info",
            );
            Ok(())
        },
        apply_episode_cap,
    )
}

/// Seam over the trim and cap calls so the action-to-`trim_first` mapping
/// is testable: `TrimAndCap` trims first, `Cap` never does.
pub(crate) fn execute_action_with(
    state: &mut AppState,
    action: episode::Action,
    targets: &[(windows::ProcessRow, ProcessRole)],
    mut trim: impl FnMut(&mut AppState, episode::ProcessId, ProcessRole) -> Result<(), String>,
    mut cap: impl FnMut(
        &mut AppState,
        episode::ProcessId,
        ProcessRole,
        u32,
        bool,
    ) -> Result<(), String>,
) -> Result<(), String> {
    let role_of = |id: episode::ProcessId| {
        targets
            .iter()
            .find(|(p, _)| p.pid == id.pid && p.creation == id.creation_time)
            .map(|(_, role)| *role)
            .unwrap_or(ProcessRole::Helper)
    };
    match action {
        episode::Action::Trim { id } => trim(state, id, role_of(id)),
        episode::Action::TrimAndCap { id, cap_mb } => cap(state, id, role_of(id), cap_mb, true),
        episode::Action::Cap { id, cap_mb } => cap(state, id, role_of(id), cap_mb, false),
        episode::Action::Release { id } => {
            let record = state
                .active_caps
                .get(&id.pid)
                .filter(|record| record.creation == id.creation_time)
                .cloned();
            match record {
                Some(record) => restore_one_record(state, &record, "episode policy"),
                // No record: nothing durable claims this cap, but release
                // anyway so a limit applied before a failed persist cannot
                // strand. Gone/reused is success, as in release_record.
                None => {
                    let record = BackupRecord::new(id.pid, id.creation_time, role_of(id), false);
                    release_record(&record)
                        .map(|_| ())
                        .map_err(|error| error.message)
                }
            }
        }
        episode::Action::ReleaseAll => {
            let (_, failed) = restore_undesired(state, "episode policy");
            if failed > 0 {
                Err(format!("{failed} process limit(s) could not be released"))
            } else {
                Ok(())
            }
        }
    }
}

pub(crate) fn queue_retry(state: &mut AppState, action: episode::Action, now: u64) {
    if !state.pending_actions.iter().any(|(queued, _)| *queued == action) {
        state
            .pending_actions
            .push((action, now + ACTION_RETRY_DELAY_MS));
    }
}

/// Take the retries due at `now` out of the queue, leaving the rest queued.
/// Seam so dedup, delay and Keep-requeue are testable without Win32.
pub(crate) fn take_due_retries(state: &mut AppState, now: u64) -> Vec<episode::Action> {
    let mut due = Vec::new();
    state.pending_actions.retain(|(action, retry_at)| {
        if *retry_at <= now {
            due.push(*action);
            false
        } else {
            true
        }
    });
    due
}

/// What a due retry may do this pass. Pure seam so the guard is testable
/// without executing Win32 actions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RetryDecision {
    Execute(episode::Action),
    /// Snapshot too stale to judge; keep queued for a fresh pass.
    Keep,
    /// The policy no longer wants this; reconciliation already emitted
    /// whatever replaced it.
    Drop,
}

/// Assemble what `retry_decision` judges from this pass's targets and the
/// policy's current desire. Pure seam so the assembly is testable: a target
/// is the same instance (pid and creation) and not playing audio.
pub(crate) fn retry_context(
    action: episode::Action,
    targets: &[(windows::ProcessRow, ProcessRole)],
    policy: &episode::Policy,
) -> (bool, Option<u32>) {
    let id = match action {
        episode::Action::Trim { id }
        | episode::Action::TrimAndCap { id, .. }
        | episode::Action::Cap { id, .. }
        | episode::Action::Release { id } => Some(id),
        episode::Action::ReleaseAll => None,
    };
    let still_target = id.is_some_and(|id| {
        targets.iter().any(|(process, _)| {
            process.pid == id.pid && process.creation == id.creation_time && !process.audio_active
        })
    });
    (still_target, id.and_then(|id| policy.desired_cap(id)))
}

pub(crate) fn retry_decision(
    action: episode::Action,
    triggered: bool,
    fresh: bool,
    still_target: bool,
    desired_cap: Option<u32>,
) -> RetryDecision {
    match action {
        // A release retry only runs while the policy wants no cap there:
        // a foreground release that failed must not lift the fresh cap a
        // later minimized episode applied. Stale snapshot or not, lifting
        // an undesired limit is the safe direction.
        episode::Action::Release { .. } => {
            if desired_cap.is_none() {
                RetryDecision::Execute(action)
            } else {
                RetryDecision::Drop
            }
        }
        // Release-all executes selectively (only records outside the
        // policy's desire), so it is safe even mid-episode and never has
        // to wait for the desired caps to end.
        episode::Action::ReleaseAll => RetryDecision::Execute(action),
        episode::Action::Trim { .. } => {
            if !triggered || desired_cap.is_some() {
                // A desired cap means the cap path owns this process now;
                // a stale trim retry would trim a capped process again.
                RetryDecision::Drop
            } else if !fresh {
                RetryDecision::Keep
            } else if still_target {
                RetryDecision::Execute(action)
            } else {
                RetryDecision::Drop
            }
        }
        // A failed TrimAndCap already trimmed (or the pin is what failed):
        // retry as a plain Cap, never a second trim, and only while the
        // policy still desires exactly this value.
        episode::Action::TrimAndCap { id, cap_mb } | episode::Action::Cap { id, cap_mb } => {
            if !triggered {
                RetryDecision::Drop
            } else if !fresh {
                RetryDecision::Keep
            } else if still_target && desired_cap == Some(cap_mb) {
                RetryDecision::Execute(episode::Action::Cap { id, cap_mb })
            } else {
                RetryDecision::Drop
            }
        }
    }
}

/// One monitor pass of the episode policy: observe, execute in order, and
/// retry what failed before. The policy never re-emits an action, so a
/// failed trim/cap/release is queued here and re-judged by `retry_decision`
/// when due, so a retry can never cap the foreground, active audio, or a
/// value the policy no longer desires, nor release a cap it now desires.
pub(crate) fn maybe_episode_optimize(state: &mut AppState, now: u64) {
    let pressure = memory_pressure();
    maybe_episode_optimize_with(state, now, pressure, execute_action)
}

/// Seam over pressure and action execution so the pass itself is testable:
/// this pass's actions run before due retries, a failed action is queued,
/// and a triggered pass on a stale snapshot only releases known active
/// audio instead of feeding the policy the stale tree.
pub(crate) fn maybe_episode_optimize_with(
    state: &mut AppState,
    now: u64,
    pressure: MemoryPressure,
    mut execute: impl FnMut(
        &mut AppState,
        episode::Action,
        &[(windows::ProcessRow, ProcessRole)],
    ) -> Result<(), String>,
) {
    // A successful shutdown already released everything and the monitor
    // loop is about to exit (its final restore still runs): no pass may
    // re-cap in between, whatever the window or pressure does meanwhile.
    if state.shutdown_requested {
        return;
    }
    // A fresh dashboard beacon that says Spotify is focused AND on-screen is
    // the strongest foreground signal; it outranks a transient window
    // enumeration gap that would otherwise strand a capped process.
    let client_foreground = state.client_foreground
        && state.client_state_at_ms > 0
        && now.saturating_sub(state.client_state_at_ms) <= CLIENT_STATE_FRESH_MS;
    let window = if client_foreground {
        episode::WindowState::Foreground
    } else {
        state.window_state
    };
    let config = episode_config(&state.settings);
    let triggered = config.triggered(window);
    if triggered {
        if state.hidden_since_ms == 0 {
            state.hidden_since_ms = now;
        }
    } else {
        state.hidden_since_ms = 0;
        // The episode is over, so a queued trim/cap retry belongs to a dead
        // episode: left queued it could fire inside the next episode's
        // delay, or as a second trim beside that episode's own. Release
        // retries stay — lifting an undesired limit is always safe.
        state.pending_actions.retain(|(action, _)| {
            matches!(
                action,
                episode::Action::Release { .. } | episode::Action::ReleaseAll
            )
        });
    }
    state.policy.set_config(config);
    let fresh = snapshot_fresh(state, now);
    state.current_pressure = pressure;

    // Without a fresh snapshot the process list cannot be trusted as
    // targets: do not feed the policy a stale tree. Releases still run —
    // due release retries below, plus active-audio releases from the last
    // known rows, since lifting a limit is always the safe direction.
    let (targets, actions) = if triggered && !fresh {
        let audio: Vec<episode::Process> = state
            .snapshot
            .processes
            .iter()
            .filter(|process| process.audio_active)
            .map(|process| episode::Process {
                id: episode::ProcessId {
                    pid: process.pid,
                    creation_time: process.creation,
                },
                role: role_from_label(&process.role),
                audio_active: true,
            })
            .collect();
        (Vec::new(), state.policy.release_active_audio(&audio))
    } else {
        let targets = if triggered { descendants(state) } else { Vec::new() };
        let processes: Vec<episode::Process> = targets
            .iter()
            .map(|(process, role)| episode::Process {
                id: episode::ProcessId {
                    pid: process.pid,
                    creation_time: process.creation,
                },
                role: *role,
                audio_active: process.audio_active,
            })
            .collect();
        let actions = state.policy.observe(episode::Observation {
            now_ms: now,
            window,
            pressure,
            processes: &processes,
        });
        (targets, actions)
    };

    let mut applied = 0usize;
    let mut failures = Vec::new();
    let mut run = |state: &mut AppState, action: episode::Action| match execute(state, action, &targets) {
        Ok(()) => applied += 1,
        Err(error) => {
            failures.push(format!("{action:?}: {error}"));
            queue_retry(state, action, now);
        }
    };
    // This pass's actions first, so reconciliation lands before any retry
    // is judged against the policy's current desire.
    for action in actions {
        run(state, action);
    }
    let due = take_due_retries(state, now);
    for action in due {
        let (still_target, desired_cap) = retry_context(action, &targets, &state.policy);
        match retry_decision(
            action,
            triggered,
            fresh,
            still_target,
            desired_cap,
        ) {
            RetryDecision::Execute(action) => run(state, action),
            RetryDecision::Keep => queue_retry(state, action, now),
            RetryDecision::Drop => {}
        }
    }
    if applied > 0 || !failures.is_empty() {
        state.last_action = Some(LastAction {
            time: iso_now(),
            reason: "episode".to_string(),
            applied,
            failures: failures.clone(),
        });
        for failure in failures.iter().take(6) {
            log_event(state, failure.clone(), "warn");
        }
    }
}

/// Reads the live window list and records which window represents Spotify now.
/// Detection no longer depends on a remembered handle: the window manager is asked
/// on every pass, so hiding to the tray, a destroyed window and a recreated one are
/// all classified from current facts instead of from cached state.
pub(crate) fn observe_window_state(
    state: &mut AppState,
    is_foreground: bool,
) -> (episode::WindowState, &'static str, String) {
    observe_window_state_with(state, is_foreground, |pids, main_pids, filter| {
        memleash::window_state(pids, main_pids, |window| filter(window))
    })
}

/// Seam over the live window enumeration so the wiring is testable: which
/// PIDs count as principal, which candidates survive the area floor, and
/// how the classified state maps to the episode trigger state.
pub(crate) fn observe_window_state_with(
    state: &mut AppState,
    is_foreground: bool,
    classify: impl FnOnce(
        &[u32],
        &[u32],
        &dyn Fn(&memleash::WindowCandidate) -> bool,
    ) -> (memleash::WindowState, Option<memleash::WindowCandidate>),
) -> (episode::WindowState, &'static str, String) {
    let pids: Vec<u32> = state.snapshot.processes.iter().map(|p| p.pid).collect();
    if pids.is_empty() {
        state.root_pid = None;
        state.window_title.clear();
        return (
            episode::WindowState::Unknown,
            "not-running",
            format!("no-processes foreground={is_foreground}"),
        );
    }
    // Helper processes can own titled windows too; the principal process decides the state
    // whenever one of its windows survives the filter. A window without a usable area is a
    // support surface (Spotify keeps a 1x1 "GDI+ Window", plus IME and 0x0 helper windows);
    // a real window hidden to the tray keeps its last size, so the area floor separates
    // "hidden" from leftover garbage. An unreadable command line is not principal, so an
    // orphan helper cannot mask a tray-hidden main window.
    let main_pids: Vec<u32> = state
        .snapshot
        .processes
        .iter()
        .filter(|process| process.is_main)
        .map(|process| process.pid)
        .collect();
    let (classified, chosen) = classify(&pids, &main_pids, &|window| window.area >= 256);
    // The string label lives only at the API/log edge.
    let (window, label, rule) = match classified {
        memleash::WindowState::Foreground => {
            (episode::WindowState::Foreground, "foreground", "foreground-window")
        }
        memleash::WindowState::BackgroundVisible => (
            episode::WindowState::VisibleBackground,
            "background-visible",
            "visible-window",
        ),
        memleash::WindowState::Minimized => {
            (episode::WindowState::Minimized, "minimized", "iconic-window")
        }
        memleash::WindowState::Hidden => (episode::WindowState::Tray, "hidden", "window-off-screen"),
        memleash::WindowState::NotFound => (
            episode::WindowState::Unknown,
            "window-not-found",
            "no-titled-window",
        ),
    };
    let reason = match &chosen {
        Some(window) => format!(
            "{rule} pid={} onScreen={} iconic={} foreground={is_foreground}",
            window.pid, window.on_screen, window.iconic
        ),
        None => format!("{rule} foreground={is_foreground}"),
    };
    if let Some(window) = chosen {
        state.root_pid = Some(window.pid);
        state.window_title = window.title;
    }
    (window, label, reason)
}

pub(crate) fn refresh_memory(state: &mut AppState, now: u64) {
    let previous = state.last_memory_sample_at_ms;
    let interval = if previous > 0 {
        Some(now.saturating_sub(previous))
    } else {
        None
    };
    let mut fault_delta = 0u64;
    let mut fault_rate = 0.0f64;
    let mut measured = 0u64;
    for process in &mut state.snapshot.processes {
        if let Ok(stats) = memleash::inspect(memleash::ProcessId {
            pid: process.pid,
            creation_time: process.creation,
        }) {
            process.working_set_mb = Some(stats.working_set_mb);
            // The dashboard shows the private working set whenever Windows provides it, so the
            // fast refresh must update that field too, not just working_set_mb.
            process.private_working_set_mb = stats.private_working_set_mb;
            process.private_mb = stats.private_mb;
            // Native CPU on the cheap memory cadence: the percentage divides the cpu-time delta by
            // the exact age of the shared baseline (now - sampled at), not by this loop's nominal
            // interval, and both writers refresh it - so the snapshot path and this one can never
            // dilute each other's windows.
            let key = target_key(process.pid, process.creation);
            if let Some((previous_cpu, previous_at)) = state.cpu_baselines.get(&key).copied() {
                let elapsed = now.saturating_sub(previous_at);
                if elapsed > 0 {
                    if let Some(percent) =
                        estimate_cpu_percent(previous_cpu, stats.cpu_time_ms as u64, elapsed)
                    {
                        process.cpu_percent = Some((percent * 10.0).round() / 10.0);
                    }
                }
            }
            state
                .cpu_baselines
                .insert(key, (stats.cpu_time_ms as u64, now));
            process.cpu_time_ms = stats.cpu_time_ms;
            if let Some((previous_faults, previous_at)) =
                state.page_fault_baselines.get(&key).copied()
            {
                let delta = faults_since(previous_faults, stats.page_fault_count);
                process.page_faults_delta = Some(delta);
                if let Some(rate) = estimate_faults_per_second(
                    previous_faults,
                    stats.page_fault_count,
                    now.saturating_sub(previous_at),
                ) {
                    process.page_faults_per_sec = Some(rate);
                    fault_rate += rate;
                }
                fault_delta = fault_delta.saturating_add(delta);
                measured += 1;
            }
            process.page_fault_count = Some(stats.page_fault_count);
            process.error_code = 0;
            state
                .page_fault_baselines
                .insert(key, (stats.page_fault_count, now));
        }
    }
    if let Some(interval_ms) = interval.filter(|_| measured > 0) {
        state.telemetry.page_fault_delta = Some(fault_delta);
        // Aggregate of each row's own rate, so rows whose baseline a snapshot advanced are still
        // counted over their real window instead of the refresh loop's nominal one.
        state.telemetry.page_faults_per_second = Some(fault_rate);
        state.telemetry.sample_interval_ms = Some(interval_ms);
    }
    state.last_memory_sample_at_ms = now;
    // Clear fault baselines only for process identities no longer present.
    let active_keys: BTreeSet<(u32, u64)> = state
        .snapshot
        .processes
        .iter()
        .map(|p| target_key(p.pid, p.creation))
        .collect();
    state
        .page_fault_baselines
        .retain(|key, _| active_keys.contains(key));
}

pub(crate) fn start_background_copy() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Write the monitor's output into the data directory, never the program directory: the
    // installer owns the program folder and removes it on uninstall, so runtime files there would
    // leave the folder behind.
    let log_dir = data_dir()?.join("logs");
    fs::create_dir_all(&log_dir)
        .map_err(|e| format!("Could not create startup log directory: {e}"))?;
    // The launcher log grows one block per launch and is only debug output, so share the 512 KB
    // rotation every other log uses instead of growing forever.
    rotate_log_if_large(&log_dir.join("startup.log"));
    let stdout_log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_dir.join("startup.log"))
        .map_err(|e| format!("Could not open startup log: {e}"))?;
    let stderr_log = stdout_log
        .try_clone()
        .map_err(|e| format!("Could not duplicate startup log handle: {e}"))?;
    Command::new(exe)
        .arg("--monitor")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_log))
        .stderr(Stdio::from(stderr_log))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start the server: {e}"))
}

pub(crate) fn append_startup_log(path: &Path, message: &str) -> Result<(), String> {
    append_log_line(path, &format!("[{}] [LAUNCHER] {}", iso_now(), message))
}

pub fn launch_monitor() -> Result<(), String> {
    let base = data_dir()?;
    let startup_path = base.join("logs").join("startup.log");

    // Create and write the launch log before reading settings. This records failures
    // such as a missing/corrupt settings file that occur before the detached monitor runs.
    append_startup_log(&startup_path, "Launcher invoked.")?;

    let settings_path = base.join("settings.json");
    let settings = match load_settings(&settings_path) {
        Ok(settings) => settings,
        Err(error) => {
            let detail = format!(
                "Settings at {} were unusable ({error}); booting with fresh defaults",
                settings_path.display()
            );
            let _ = append_startup_log(&startup_path, &detail);
            match bootstrap_default_settings(&settings_path) {
                Ok(settings) => settings,
                Err(recovery_error) => {
                    return Err(format!(
                        "{detail}, but recovery failed: {recovery_error}. Diagnostic log: {}",
                        startup_path.display()
                    ));
                }
            }
        }
    };

    // The monitor might already be running after login or a previous launch attempt.
    if request_status(settings.port, &settings.token).is_ok() {
        let _ = append_startup_log(
            &startup_path,
            "An existing server instance passed the local API health check.",
        );
        return Ok(());
    }

    // Do not let the detached monitor inherit our stdout/stderr: when this runs inside a waiting
    // installer custom action, an inherited output pipe would keep the action from ever returning.
    windows::detach_stdio_from_children();
    if let Err(error) = start_background_copy() {
        let detail = format!("Could not start the detached monitor: {error}");
        let _ = append_startup_log(&startup_path, &detail);
        return Err(format!(
            "{detail}. Diagnostic log: {}",
            startup_path.display()
        ));
    }
    let _ = append_startup_log(
        &startup_path,
        "Detached monitor process spawned; waiting for the local API.",
    );

    let mut last_error = String::from("The server did not respond before the timeout.");
    for _ in 0..50 {
        match request_status(settings.port, &settings.token) {
            Ok(()) => {
                let _ = append_startup_log(&startup_path, "Local API health check succeeded.");
                return Ok(());
            }
            Err(error) => last_error = error,
        }
        thread::sleep(Duration::from_millis(100));
    }

    let _ = append_startup_log(
        &startup_path,
        &format!("Readiness timeout. Last health-check error: {last_error}"),
    );
    let startup_detail = fs::read_to_string(&startup_path).unwrap_or_default();
    let startup_tail = startup_detail
        .lines()
        .rev()
        .take(12)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" | ");
    if startup_tail.is_empty() {
        Err(format!(
            "Memory Sentry failed to become ready after 5 seconds: {last_error}. See {}",
            startup_path.display()
        ))
    } else {
        Err(format!("Memory Sentry failed to become ready after 5 seconds: {last_error}. Startup log: {startup_tail}"))
    }
}
