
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

// Classification only; built once, shared by the scan thread and its tests.
pub(crate) fn spotify_profile() -> &'static memleash::AppProfile {
    static PROFILE: std::sync::OnceLock<memleash::AppProfile> = std::sync::OnceLock::new();
    PROFILE.get_or_init(|| memleash::AppProfile::chromium("Spotify.exe").classification_only())
}

// Fail-closed discovery guard; tested directly on fabricated snapshots.
pub(crate) fn guard_scan(
    scan: memleash::AppSnapshot,
) -> Result<Vec<memleash::ScannedProcess>, String> {
    if !scan.audio_available {
        return Err("audio sessions could not be read during discovery".to_string());
    }
    if scan.skipped_processes > 0 {
        return Err(format!(
            "{} Spotify process(es) could not be read during discovery",
            scan.skipped_processes
        ));
    }
    if !scan.processes.is_empty() && scan.processes.iter().all(|p| p.command_line.is_none()) {
        return Err("no Spotify command line could be read during discovery".to_string());
    }
    Ok(scan.processes)
}

pub(crate) fn build_state(base: PathBuf, settings: Settings) -> AppState {
    let policy = episode::Policy::new(episode_config(&settings));
    AppState {
        settings_path: base.join("settings.json"),
        backup_path: base.join("working-set-backup.tsv"),
        log_path: base.join("logs").join("helper.log"),
        settings,
        started_at: iso_now(),
        processes: Vec::new(),
        snapshot_captured_at_ms: 0,
        snapshot_ok: false,
        root_pid: None,
        window_state: episode::WindowState::Unknown,
        window_state_reason: "startup".to_string(),
        hidden_since_ms: 0,
        client_foreground: false,
        client_state_at_ms: 0,
        last_memory_sample_at_ms: 0,
        last_status_request_ms: 0,
        active_caps: BTreeMap::new(),
        policy,
        pending_actions: Vec::new(),
        samples: BTreeMap::new(),
        measurements: Measurements::default(),
        recent_events: VecDeque::new(),
        last_error: String::new(),
        #[cfg(test)]
        last_action_failures: None,
        shutdown_requested: false,
        current_pressure: memory_pressure(),
        #[cfg(feature = "debug-tools")]
        debug_window: None,
        #[cfg(feature = "debug-tools")]
        debug_hold_released: false,
        #[cfg(feature = "debug-tools")]
        debug_apply_now: false,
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
    state.active_caps = load_backup_file(&state.backup_path);
    startup_recovery(&mut state, now_ms());
    let pid_file = base.join("helper.pid");
    let _ = fs::write(&pid_file, std::process::id().to_string());

    let shared = Arc::new(Mutex::new(state));
    if let Err(error) = start_api(Arc::clone(&shared)) {
        let _ = fs::remove_file(&pid_file);
        return Err(error);
    }
    let (tx, rx) = mpsc::channel::<Result<(Vec<memleash::ScannedProcess>, u64), String>>();
    let snapshot_shared = Arc::clone(&shared);
    thread::spawn(move || loop {
        let result = memleash::scan(spotify_profile())
            .map_err(|error| error.to_string())
            .and_then(guard_scan);
        // Stamp capture now; channel delivery can lag a poll.
let result = result.map(|processes| (processes, now_ms()));
        if tx.send(result).is_err() {
            break;
        }
        let watched = snapshot_shared
            .lock()
            .map(|s| now_ms().saturating_sub(s.last_status_request_ms) < WATCH_STALE_MS)
            .unwrap_or(false);
        let interval = if watched { WATCH_SNAPSHOT_MS } else { SNAPSHOT_INTERVAL_MS };
        thread::sleep(Duration::from_millis(interval));
    });

    {
        let mut s = shared.lock().map_err(|_| "State lock poisoned")?;
        log_event(&mut s, format!("Memory Sentry {VERSION} started. Supported OS: Windows 10/11. Background limits, manual limits {MIN_CAP_MB}-{MAX_CAP_MB} MB. Nothing is sent anywhere."), "info");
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
            monitor_pass(&mut s, now_ms())
        };
        if should_shutdown {
            break;
        }
        thread::sleep(Duration::from_millis(FOCUS_POLL_INTERVAL_MS));
    }

    let mut s = shared.lock().map_err(|_| "State lock poisoned")?;
    shutdown_recovery(&mut s);
    let _ = fs::remove_file(&pid_file);
    Ok(())
}

/// Release leftover records before the API; queue failures.
pub(crate) fn startup_recovery(state: &mut AppState, now: u64) {
    if state.active_caps.is_empty() {
        return;
    }
    let result = restore_all(state, "at startup");
    if result.1 > 0 {
        queue_retry(state, episode::Action::ReleaseAll, now);
    }
    log_event(
        state,
        format!(
            "Startup: {} limit(s) released or already gone, {} pending.",
            result.0, result.1
        ),
        if result.1 > 0 { "warn" } else { "info" },
    );
}

pub(crate) fn shutdown_recovery(state: &mut AppState) {
    let result = restore_all(state, "shutting down");
    log_event(
        state,
        format!(
            "Shutdown: {} limit(s) released or already gone, {} pending.",
            result.0, result.1
        ),
        if result.1 > 0 { "error" } else { "info" },
    );
}

/// Failed scans mark the snapshot untrusted.
pub(crate) fn apply_snapshot_result(
    state: &mut AppState,
    snapshot_result: Result<(Vec<memleash::ScannedProcess>, u64), String>,
) {
    match snapshot_result {
        Ok((processes, captured_at_ms)) => accept_snapshot(state, processes, captured_at_ms),
        Err(error) => {
            state.snapshot_ok = false;
            let message = format!("Could not list Spotify's processes: {error}");
            if state.last_error != message {
                log_event(state, message, "error");
            }
        }
    }
}

pub(crate) fn monitor_pass(state: &mut AppState, now: u64) -> bool {
    let is_foreground = memleash::foreground_pid()
        .is_some_and(|pid| state.processes.iter().any(|process| process.info.id.pid == pid));
    let (current_window_state, reason) = observe_window_state(state, is_foreground);
    if current_window_state != state.window_state || reason != state.window_state_reason {
        state.window_state = current_window_state;
        state.window_state_reason = reason;
        let message = format!(
            "Spotify window: {} ({})",
            window_state_label(state),
            state.window_state_reason
        );
        log_event(state, message, "info");
    }
    let watched = now.saturating_sub(state.last_status_request_ms) < WATCH_STALE_MS;
    // Watched cadence is the clamped dashboard setting.
    let memory_interval = if watched {
        state.settings.refresh_interval_ms
    } else {
        MEMORY_SAMPLE_INTERVAL_MS
    };
    if now.saturating_sub(state.last_memory_sample_at_ms) >= memory_interval {
        sample_memory(state, now, true);
    }
    let _ = maybe_episode_optimize(state, now, memory_pressure());
    state.shutdown_requested
}

pub(crate) fn accept_snapshot(
    state: &mut AppState,
    processes: Vec<memleash::ScannedProcess>,
    captured_at_ms: u64,
) {
    // Capture time pairs baselines; acceptance can lag a poll interval.
    let observed_at = if captured_at_ms > 0 { captured_at_ms } else { now_ms() };
    state.processes = processes;
    sample_memory(state, observed_at, false);
    state.snapshot_captured_at_ms = captured_at_ms;
    state.snapshot_ok = true;
    state.last_error.clear();
}

fn sample_memory(state: &mut AppState, now: u64, inspect: bool) {
    let interval = (inspect && state.last_memory_sample_at_ms > 0)
        .then(|| now.saturating_sub(state.last_memory_sample_at_ms));
    let (mut fault_delta, mut fault_rate, mut measured) = (0u64, 0.0f64, 0u64);
    for process in &mut state.processes {
        if inspect {
            match memleash::inspect(process.info.id) {
                Ok(stats) => process.metrics = Some(stats),
                // Unreadable now: stale metrics must not survive.
                Err(_) => process.metrics = None,
            }
        }
        let id = episode_id(process.info.id);
        let Some(metrics) = process.metrics else {
            if let Some(sample) = state.samples.get_mut(&id) {
                sample.cpu_percent = None;
                sample.page_faults_delta = None;
                sample.page_faults_per_sec = None;
            }
            continue;
        };
        let previous = state.samples.get(&id).copied();
        let elapsed = previous.map(|sample| now.saturating_sub(sample.at_ms));
        let sample = Sample {
            cpu_ms: metrics.cpu_time_ms as u64,
            faults: metrics.page_fault_count,
            at_ms: now,
            cpu_percent: previous
                .zip(elapsed)
                .and_then(|(sample, elapsed)| {
                    estimate_cpu_percent(sample.cpu_ms, metrics.cpu_time_ms as u64, elapsed)
                })
                .map(|value| (value * 10.0).round() / 10.0),
            page_faults_delta: previous
                .map(|sample| faults_since(sample.faults, metrics.page_fault_count)),
            page_faults_per_sec: previous.zip(elapsed).and_then(|(sample, elapsed)| {
                estimate_faults_per_second(sample.faults, metrics.page_fault_count, elapsed)
            }),
        };
        if inspect {
            if let Some(delta) = sample.page_faults_delta {
                fault_delta = fault_delta.saturating_add(delta);
                fault_rate += sample.page_faults_per_sec.unwrap_or_default();
                measured += 1;
            }
        }
        state.samples.insert(id, sample);
    }
    if inspect {
        // No measurement, no aggregate: stale totals must not survive.
        let aggregate = interval.filter(|_| measured > 0);
        state.measurements.page_fault_delta = aggregate.map(|_| fault_delta);
        state.measurements.page_faults_per_second = aggregate.map(|_| fault_rate);
        state.measurements.sample_interval_ms = aggregate;
    }
    if inspect {
        state.last_memory_sample_at_ms = now;
    }
    let active: BTreeSet<episode::ProcessId> = state
        .processes
        .iter()
        .map(|p| episode_id(p.info.id))
        .collect();
    state.samples.retain(|id, _| active.contains(id));
}

pub(crate) fn descendants(state: &AppState) -> Vec<(&memleash::ScannedProcess, ProcessRole)> {
    let Some(root) = state
        .processes
        .iter()
        .find(|p| Some(episode_id(p.info.id)) == state.root_pid && p.is_main)
    else {
        return Vec::new();
    };
    let (root_pid, root_creation) = (root.info.id.pid, root.info.id.creation_time);
    let ids = memleash::descendant_pids(
        state
            .processes
            .iter()
            .filter(|p| {
                p.info.id.creation_time >= root_creation
                    && (p.info.id.pid == root_pid
                        || state.processes.iter().any(|parent| {
                            parent.info.id.pid == p.info.parent_pid
                                && parent.info.id.creation_time <= p.info.id.creation_time
                        }))
            })
            .map(|p| (p.info.id.pid, p.info.parent_pid)),
        root_pid,
    );
    state
        .processes
        .iter()
        .filter(|p| ids.contains(&p.info.id.pid) && p.info.id.creation_time >= root_creation)
        .filter_map(|p| ProcessRole::from_label(&p.role).map(|role| (p, role)))
        .collect()
}

pub(crate) fn apply_episode_cap(
    state: &mut AppState,
    id: episode::ProcessId,
    role: ProcessRole,
    tag: Option<&str>,
    cap_mb: u32,
    trim_first: bool,
) -> Result<(), String> {
    let previous = state.active_caps.get(&id).cloned();
    let stale: Vec<episode::ProcessId> = state
        .active_caps
        .keys()
        .filter(|key| key.pid == id.pid && **key != id)
        .copied()
        .collect();
    if !stale.is_empty() {
        // Recycled PID: never touch the new process.
        for key in stale {
            state.active_caps.remove(&key);
        }
        if !persist_or_log(state) {
            return Err(
                "Could not clear the old recovery record; no limit was changed.".to_string(),
            );
        }
    }
    let (role_cap, tag_cap) = state.settings.manual_caps(role, tag);
    let manual = tag_cap.or(role_cap).is_some();
    state.active_caps.insert(id, BackupRecord::new(cap_mb, manual));
    if !persist_or_log(state) {
        rollback(&mut state.active_caps, id, previous.clone());
        return Err("The recovery file could not be saved; no limit was changed.".to_string());
    }
    match memleash::pin_working_set(memleash_id(id), cap_mb, trim_first)
        .map_err(|error| error.to_string())
    {
        Ok(outcome) => {
            let trim = match outcome.trim {
                memleash::PinTrim::Trimmed => ", memory released first",
                memleash::PinTrim::TrimFailed => ", releasing memory first failed",
                memleash::PinTrim::NotRequested => "",
            };
            let note = match &outcome.pin_error {
                None => format!(", fixed{trim}"),
                Some(error) => {
                    format!(", maximum only, fixing it failed (Windows error {error}){trim}")
                }
            };
            log_event(
                state,
                format!("Applied {} limit to PID {} at {cap_mb} MB{note}.", role.label(), id.pid),
                "info",
            );
            Ok(())
        }
        Err(error) => {
            rollback(&mut state.active_caps, id, previous.clone());
            if persist_or_log(state) {
                Err(error)
            } else {
                Err(format!(
                    "{error}; the recovery file could not be updated"
                ))
            }
        }
    }
}


fn release_and_log(
    state: &mut AppState,
    id: episode::ProcessId,
    reason: &str,
) -> Result<(), ReleaseError> {
    match release_id(id) {
        Ok(ReleaseOutcome::Released) => log_event(
            state,
            format!(
                "Released the limit on PID {} ({reason}).",
                id.pid
            ),
            "info",
        ),
        Ok(ReleaseOutcome::ProcessGone) => log_event(
            state,
            format!("Dropped the saved limit for exited PID {} ({reason}).", id.pid),
            "warn",
        ),
        Ok(ReleaseOutcome::PidReused) => log_event(
            state,
            format!(
                "PID {} was reused; did not touch the new process ({reason}).",
                id.pid
            ),
            "warn",
        ),
        Err(error) => return Err(error),
    }
    state.active_caps.remove(&id);
    Ok(())
}

pub(crate) fn restore_one_record(
    state: &mut AppState,
    id: episode::ProcessId,
    reason: &str,
) -> Result<(), String> {
    release_and_log(state, id, reason).map_err(|error| error.message)?;
    if !persist_or_log(state) {
        return Err(
            "The limit was released, but the recovery file could not be updated.".to_string(),
        );
    }
    Ok(())
}

/// Access-denied is failure, or retries drop.
pub(crate) fn restore_all(state: &mut AppState, reason: &str) -> (usize, usize) {
    let ids: Vec<episode::ProcessId> = state.active_caps.keys().copied().collect();
    restore_records(state, ids, reason)
}

pub(crate) fn restore_undesired(state: &mut AppState, reason: &str) -> (usize, usize) {
    let ids: Vec<episode::ProcessId> = state
        .active_caps
        .keys()
        .filter(|id| state.policy.desired_cap(**id).is_none())
        .copied()
        .collect();
    restore_records(state, ids, reason)
}

fn restore_records(
    state: &mut AppState,
    ids: Vec<episode::ProcessId>,
    reason: &str,
) -> (usize, usize) {
    // Gone/reused release as success. Even with no ids, persist: a retry after
    // a failed persist still has to delete the stale file.
    let started = std::time::Instant::now();
    let mut restored_or_gone = 0usize;
    let mut failed = 0usize;
    for id in ids {
        match release_and_log(state, id, reason) {
            Ok(()) => restored_or_gone += 1,
            Err(error) => {
                failed += 1;
                log_event(
                    state,
                    format!("{}; the recovery file was kept.", error.message),
                    if error.access_denied { "warn" } else { "error" },
                );
            }
        }
    }
    if !persist_or_log(state) {
        // Released in memory, still on disk: count it so the caller retries.
        failed += 1;
    }
    state.measurements.last_restore_duration_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
    state.measurements.last_restore_at = Some(iso_now());
    state.measurements.last_restore_restored = restored_or_gone as u32;
    state.measurements.last_restore_failures = failed as u32;
    (restored_or_gone, failed)
}

pub(crate) fn pressure_of(availability: memleash::MemoryAvailability) -> MemoryPressure {
    match availability {
        memleash::MemoryAvailability::Low => MemoryPressure::Scarce,
        memleash::MemoryAvailability::High => MemoryPressure::Plentiful,
        memleash::MemoryAvailability::Normal => MemoryPressure::Normal,
    }
}

pub(crate) fn memory_pressure() -> MemoryPressure {
    // Handles live for the process; creation failure retries at most every
    // 30 s instead of being cached forever or hammered every poll.
    static WATCHER: Mutex<(Option<memleash::MemoryWatcher>, Option<std::time::Instant>)> =
        Mutex::new((None, None));
    let mut watcher = WATCHER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if watcher.0.is_none()
        && watcher
            .1
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(30))
    {
        watcher.1 = Some(std::time::Instant::now());
        watcher.0 = memleash::MemoryWatcher::new().ok();
    }
    // Watcher failure is Normal; no local thresholds second-guess it.
    watcher
        .0
        .as_ref()
        .and_then(|watcher| watcher.availability().ok())
        .map_or(MemoryPressure::Normal, pressure_of)
}

pub(crate) fn snapshot_fresh(state: &AppState, now: u64) -> bool {
    // Freshness starts at capture, not acceptance.
    state.snapshot_ok
        && state.snapshot_captured_at_ms > 0
        && now.saturating_sub(state.snapshot_captured_at_ms) <= SNAPSHOT_STALE_MS
}

pub(crate) fn episode_config(settings: &Settings) -> episode::Config {
    let triggers = episode::Triggers::new(
        settings.optimize_when_minimized,
        settings.optimize_when_background,
        settings.optimize_when_hidden,
    )
    .unwrap_or_default();
    let mut config = episode::Config::default();
    config.enabled = settings.enabled;
    config.triggers = triggers;
    config.background_delay_ms = (settings.hidden_delay_seconds * 1000.0) as u64;
    for ((role, tag), cap_mb) in &settings.manual_role_caps {
        config = config.with_manual_cap(
            *role,
            tag.as_deref(),
            Some((*cap_mb).clamp(MIN_CAP_MB, MAX_CAP_MB)),
        );
    }
    #[cfg(feature = "debug-tools")]
    for (role, cap_mb) in &settings.automatic_caps {
        config = config.with_automatic_cap(*role, *cap_mb);
    }
    config
}

/// User-requested trim: trims resident pages only, never applies a cap and
/// needs no trigger. Identity is revalidated by MemLeash on the same handle.
pub(crate) enum TrimTarget {
    Process(episode::ProcessId),
    Role(ProcessRole),
}

pub(crate) fn trim_manual(state: &mut AppState, target: TrimTarget) -> Result<(), String> {
    if !state.settings.enabled || state.shutdown_requested {
        return Err("Memory Sentry is off.".to_string());
    }
    if !snapshot_fresh(state, now_ms()) {
        return Err("Process list is stale; try again.".to_string());
    }
    let targets: Vec<episode::ProcessId> = descendants(state)
        .iter()
        .filter(|(process, process_role)| match target {
            TrimTarget::Role(role) => *process_role == role,
            TrimTarget::Process(id) => episode_id(process.info.id) == id,
        })
        .map(|(process, _)| episode_id(process.info.id))
        .collect();
    if targets.is_empty() {
        return Err("That process is no longer running.".to_string());
    }
    let mut failures = Vec::new();
    for target in &targets {
        if let Err(error) = memleash::empty_working_set(memleash_id(*target)) {
            failures.push(format!("PID {}: {error}", target.pid));
        }
    }
    let trimmed = targets.len() - failures.len();
    if trimmed > 0 {
        log_event(state, format!("Released memory in {trimmed} process(es) on request; no limit applied."), "info");
    }
    if failures.is_empty() { Ok(()) } else { Err(failures.join("; ")) }
}

pub(crate) fn execute_action(
    state: &mut AppState,
    action: episode::Action,
    targets: &[episode::Process],
) -> Result<(), String> {
    match action {
        episode::Action::TrimAndCap { id, cap_mb } | episode::Action::Cap { id, cap_mb } => {
            let target = targets.iter().find(|process| process.id == id);
            apply_episode_cap(
                state,
                id,
                target.map_or(ProcessRole::Helper, |p| p.role),
                target.and_then(|p| p.tag.as_deref()),
                cap_mb,
                matches!(action, episode::Action::TrimAndCap { .. }),
            )
        }
        episode::Action::Release { id } => {
            if state.active_caps.contains_key(&id) {
                restore_one_record(state, id, "background rules")
            } else {
                // Release anyway, then persist the removal: this is the retry
                // path when the first release could not update the file.
                release_id(id).map_err(|error| error.message)?;
                if persist_or_log(state) {
                    Ok(())
                } else {
                    Err("The limit was released, but the recovery file could not be updated.".to_string())
                }
            }
        }
        episode::Action::ReleaseAll => {
            let (_, failed) = restore_undesired(state, "background rules");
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RetryDecision {
    Execute(episode::Action),
    /// Snapshot too stale to judge; keep queued for a fresh pass.
    Keep,
    /// The policy no longer wants this; reconciliation already emitted whatever replaced it.
    Drop,
}

pub(crate) fn retry_decision(
    action: episode::Action,
    triggered: bool,
    fresh: bool,
    still_target: bool,
    desired_cap: Option<u32>,
) -> RetryDecision {
    match action {
        // Release retries must not lift a later episode cap.
        episode::Action::Release { .. } => {
            if desired_cap.is_none() {
                RetryDecision::Execute(action)
            } else {
                RetryDecision::Drop
            }
        }
        // Selective release-all is safe mid-episode.
        episode::Action::ReleaseAll => RetryDecision::Execute(action),
        // Retry as Cap: never a second trim.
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

/// Runs one policy pass; `Err` carries this pass's action failures for
/// callers that must surface them (debug actions). Others log and retry.
#[cfg_attr(not(feature = "debug-tools"), allow(unused_mut))]
pub(crate) fn maybe_episode_optimize(state: &mut AppState, now: u64, pressure: MemoryPressure) -> Result<(), String> {
    // No pass may re-cap after successful shutdown.
    if state.shutdown_requested {
        return Ok(());
    }
    // A fresh focus report from the dashboard outranks window enumeration.
    let client_foreground = state.client_foreground
        && state.client_state_at_ms > 0
        && now.saturating_sub(state.client_state_at_ms) <= CLIENT_STATE_FRESH_MS;
    let mut window = if client_foreground {
        episode::WindowState::Foreground
    } else {
        state.window_state
    };
    #[cfg(feature = "debug-tools")]
    if let Some(debug_window) = state.debug_window {
        window = debug_window;
    }
    let mut config = episode_config(&state.settings);
    #[cfg(feature = "debug-tools")]
    if state.debug_hold_released {
        config.enabled = false;
    }
    let triggered = config.triggered(window);
    if triggered {
        if state.hidden_since_ms == 0 {
            state.hidden_since_ms = now;
        }
    } else {
        state.hidden_since_ms = 0;
        // Dead-episode trim/cap retries must not fire later.
        state.pending_actions.retain(|(action, _)| {
            matches!(
                action,
                episode::Action::Release { .. } | episode::Action::ReleaseAll
            )
        });
    }
    let fresh = snapshot_fresh(state, now);
    state.current_pressure = pressure;

    // Stale tree never feeds policy.
    let targets: Vec<episode::Process> = if triggered && fresh {
        descendants(state)
            .iter()
            .map(|(process, role)| episode::Process {
                id: episode_id(process.info.id),
                role: *role,
                tag: process.sub_label.clone(),
                audio_active: process.is_audio,
            })
            .collect()
    } else {
        Vec::new()
    };
    // A pending apply is only spent on a pass that can actually cap:
    // triggered, fresh and with targets. Otherwise it stays pending.
    #[cfg(feature = "debug-tools")]
    if state.debug_apply_now && triggered && fresh && !targets.is_empty() {
        config.background_delay_ms = 0;
        state.debug_apply_now = false;
    }
    state.policy.set_config(config);
    let actions = if triggered && !fresh {
        Vec::new()
    } else {
        state.policy.observe(episode::Observation {
            now_ms: now,
            window,
            pressure,
            processes: &targets,
        })
    };

    let mut applied = 0usize;
    let mut failures = Vec::new();
    let mut run = |state: &mut AppState, action: episode::Action| match execute_action(state, action, &targets) {
        Ok(()) => applied += 1,
        Err(error) => {
            failures.push(format!("{action:?}: {error}"));
            queue_retry(state, action, now);
        }
    };
    for action in actions {
        run(state, action);
    }
    let due = take_due_retries(state, now);
    for action in due {
        let id = match action {
            episode::Action::TrimAndCap { id, .. }
            | episode::Action::Cap { id, .. }
            | episode::Action::Release { id } => Some(id),
            episode::Action::ReleaseAll => None,
        };
        let still_target = id.is_some_and(|id| {
targets.iter().any(|process| process.id == id)
        });
        let desired_cap = id.and_then(|id| state.policy.desired_cap(id));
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
        #[cfg(test)]
        {
            state.last_action_failures = Some(failures.clone());
        }
        for failure in failures.iter().take(6) {
            log_event(state, failure.clone(), "warn");
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// API/log label, derived from state at the edge.
pub(crate) fn window_state_label(state: &AppState) -> &'static str {
    match state.window_state {
        episode::WindowState::Foreground => "foreground",
        episode::WindowState::VisibleBackground => "background-visible",
        episode::WindowState::Minimized => "minimized",
        episode::WindowState::Tray => "hidden",
        episode::WindowState::Unknown if state.processes.is_empty() => "not-running",
        episode::WindowState::Unknown => "window-not-found",
    }
}

pub(crate) fn observe_window_state(
    state: &mut AppState,
    is_foreground: bool,
) -> (episode::WindowState, String) {
    let pids: Vec<u32> = state.processes.iter().map(|p| p.info.id.pid).collect();
    if pids.is_empty() {
        state.root_pid = None;
        return (
            episode::WindowState::Unknown,
            format!("no processes, in front {is_foreground}"),
        );
    }
    // Principal window decides; helpers can own titles.
    let main_pids: Vec<u32> = state
        .processes
        .iter()
        .filter(|process| process.is_main)
        .map(|process| process.info.id.pid)
        .collect();
    let (classified, chosen) =
        memleash::window_state(&pids, &main_pids, |window| window.area >= 256);
    let (window, rule) = match classified {
        memleash::WindowState::Foreground => (episode::WindowState::Foreground, "window in front"),
        memleash::WindowState::BackgroundVisible => {
            (episode::WindowState::VisibleBackground, "visible window")
        }
        memleash::WindowState::Minimized => (episode::WindowState::Minimized, "minimized window"),
        memleash::WindowState::Hidden => (episode::WindowState::Tray, "window off screen"),
        memleash::WindowState::NotFound => (episode::WindowState::Unknown, "no titled window"),
    };
    let reason = match &chosen {
        Some(window) => format!(
            "{rule}, pid {}, on screen {}, minimized {}, in front {is_foreground}",
            window.pid, window.on_screen, window.iconic
        ),
        None => format!("{rule}, in front {is_foreground}"),
    };
    match &chosen {
        Some(window) => {
            state.root_pid = state
                .processes
                .iter()
                .find(|p| p.info.id.pid == window.pid && p.is_main)
                .map(|p| episode_id(p.info.id));
        }
        // No window: do not keep acting on a stale root identity.
        None => state.root_pid = None,
    }
    (window, reason)
}

pub(crate) fn start_background_copy() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Logs belong in data, not the installer-owned program folder.
    let log_dir = data_dir()?.join("logs");
    fs::create_dir_all(&log_dir)
        .map_err(|e| format!("Could not create startup log directory: {e}"))?;
    // Share log rotation; debug output must not grow forever.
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
        .map_err(|e| format!("Could not start the memory program: {e}"))
}

pub(crate) fn append_startup_log(path: &Path, message: &str) -> Result<(), String> {
    append_log_line(path, &format!("[{}] [LAUNCHER] {}", iso_now(), message))
}

pub fn launch_monitor() -> Result<(), String> {
    let base = data_dir()?;
    let startup_path = base.join("logs").join("startup.log");

    // Create and write the launch log before reading settings.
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

    // May already be running.
    if request_status(settings.port, &settings.token).is_ok() {
        let _ = append_startup_log(
            &startup_path,
            "Memory Sentry is already running and answering.",
        );
        return Ok(());
    }

    // Inherited pipes would stall a waiting installer action.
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

    let mut last_error = String::from("The memory program did not respond before the timeout.");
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
