
use memory_sentry_windows as windows;
use memory_sentry_core::episode;
use memory_sentry_core::{MemoryPressure, ProcessRole, MAX_CAP_MB, MIN_CAP_MB};
use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

mod Setup;
mod Store;
mod Api;
mod Monitor;

#[cfg(feature = "debug-tools")]
pub use Api::debug_cli;
pub use Setup::{
    check_supported_os, configure_install, log_setup_outcome, pre_uninstall,
    restore_limits_command,
};

pub(crate) use Store::*;

pub(crate) use Api::*;

pub(crate) use Monitor::*;

// Mirrors server/Cargo.toml at compile time.
const VERSION: &str = env!("CARGO_PKG_VERSION");
// Build commit from build.rs; empty on a local build.
const COMMIT: &str = env!("MSS_BUILD_COMMIT");
const DEFAULT_PORT: u16 = 38472;
const DEFAULT_HIDDEN_DELAY_SECONDS: f64 = 2.0;
const MIN_HIDDEN_DELAY_SECONDS: f64 = 0.5;
const MAX_HIDDEN_DELAY_SECONDS: f64 = 60.0;
const DEFAULT_REFRESH_INTERVAL_MS: u64 = 700;
const MIN_REFRESH_INTERVAL_MS: u64 = 250;
const MAX_REFRESH_INTERVAL_MS: u64 = 10_000;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 32 * 1024;
const SNAPSHOT_INTERVAL_MS: u64 = 2500;
const SNAPSHOT_STALE_MS: u64 = 6500;
const MEMORY_SAMPLE_INTERVAL_MS: u64 = 2000;
// Dashboard polling boosts sampling.
const WATCH_STALE_MS: u64 = 2500;
const WATCH_SNAPSHOT_MS: u64 = 1300;
const FOCUS_POLL_INTERVAL_MS: u64 = 100;
// Renderer focus beats window enumeration.
const CLIENT_STATE_FRESH_MS: u64 = 5000;
const ACTION_RETRY_DELAY_MS: u64 = 2500;
const RECOVERY_HEADER: &str = "# Memory Sentry recovery records v2";
const APP_NAME: &str = "MemorySentryForSpicetify";
const LEGACY_APP_NAME: &str = "SpicetifyMemorySentry";
const CURRENT_SCHEMA_VERSION: u32 = 4;

#[derive(Clone, Debug)]
pub(crate) struct Settings {
    port: u16,
    token: String,
    enabled: bool,
    hidden_delay_seconds: f64,
    refresh_interval_ms: u64,
    optimize_when_background: bool,
    optimize_when_minimized: bool,
    optimize_when_hidden: bool,
    manual_role_caps: BTreeMap<(ProcessRole, Option<String>), u32>,
    #[cfg(feature = "debug-tools")]
    automatic_caps: BTreeMap<ProcessRole, u32>,
}

impl Settings {
    /// (role cap, tag cap) for one process; the tag cap wins where a
    /// single effective limit is needed.
    fn manual_caps(&self, role: ProcessRole, tag: Option<&str>) -> (Option<u32>, Option<u32>) {
        (
            self.manual_role_caps.get(&(role, None)).copied(),
            tag.and_then(|tag| self.manual_role_caps.get(&(role, Some(tag.to_owned()))).copied()),
        )
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BackupRecord {
    applied_maximum_mb: Option<u32>,
    manual: bool,
}

impl BackupRecord {
    fn new(cap_mb: u32, manual: bool) -> Self {
        Self { applied_maximum_mb: Some(cap_mb), manual }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReleaseOutcome {
    Released,
    ProcessGone,
    PidReused,
}

pub(crate) struct ReleaseError {
    pub(crate) message: String,
    pub(crate) access_denied: bool,
}

// Identity conversion lives here; Core stays MemLeash-free.
pub(crate) fn episode_id(id: memleash::ProcessId) -> episode::ProcessId {
    episode::ProcessId { pid: id.pid, creation_time: id.creation_time }
}

/// Restore a map entry after a failed write or apply.
pub(crate) fn rollback<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, previous: Option<V>) {
    match previous {
        Some(previous) => { map.insert(key, previous); }
        None => { map.remove(&key); }
    }
}

pub(crate) fn memleash_id(id: episode::ProcessId) -> memleash::ProcessId {
    memleash::ProcessId { pid: id.pid, creation_time: id.creation_time }
}

pub(crate) fn release_id(id: episode::ProcessId) -> Result<ReleaseOutcome, ReleaseError> {
    match memleash::release(memleash_id(id)) {
        Ok(()) => Ok(ReleaseOutcome::Released),
        Err(memleash::Error::ProcessGone { .. }) => Ok(ReleaseOutcome::ProcessGone),
        Err(memleash::Error::PidReused { .. }) => Ok(ReleaseOutcome::PidReused),
        Err(error) => Err(ReleaseError {
            access_denied: error.is_access_denied(),
            message: format!("Could not release PID {}: {error}", id.pid),
        }),
    }
}

#[derive(Clone, Debug)]
struct Event {
    time: String,
    level: String,
    message: String,
}

#[derive(Clone, Debug, Default)]
struct Measurements {
    last_restore_duration_ms: Option<f64>,
    last_restore_at: Option<String>,
    last_restore_restored: u32,
    last_restore_failures: u32,
    page_fault_delta: Option<u64>,
    page_faults_per_second: Option<f64>,
    sample_interval_ms: Option<u64>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Sample {
    cpu_ms: u64,
    faults: u64,
    at_ms: u64,
    cpu_percent: Option<f64>,
    page_faults_delta: Option<u64>,
    page_faults_per_sec: Option<f64>,
}

pub(crate) struct AppState {
    settings_path: PathBuf,
    backup_path: PathBuf,
    log_path: PathBuf,
    settings: Settings,
    started_at: String,
    processes: Vec<memleash::ScannedProcess>,
    snapshot_captured_at_ms: u64,
    snapshot_ok: bool,
    root_pid: Option<episode::ProcessId>,
    window_state: episode::WindowState,
    window_state_reason: String,
    hidden_since_ms: u64,
    client_foreground: bool,
    client_state_at_ms: u64,
    last_memory_sample_at_ms: u64,
    last_status_request_ms: u64,
    active_caps: BTreeMap<episode::ProcessId, BackupRecord>,
    policy: episode::Policy,
    pending_actions: Vec<(episode::Action, u64)>,
    samples: BTreeMap<episode::ProcessId, Sample>,
    measurements: Measurements,
    recent_events: VecDeque<Event>,
    last_error: String,
    // Only tests read the last pass's failures; production just logs them.
    #[cfg(test)]
    last_action_failures: Option<Vec<String>>,
    shutdown_requested: bool,
    current_pressure: MemoryPressure,
    #[cfg(feature = "debug-tools")]
    debug_window: Option<episode::WindowState>,
    #[cfg(feature = "debug-tools")]
    debug_hold_released: bool,
    #[cfg(feature = "debug-tools")]
    debug_apply_now: bool,
}

pub(crate) type SharedState = Arc<Mutex<AppState>>;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn iso_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    iso_from_unix_seconds(seconds)
}

// Gregorian date conversion, avoiding a runtime dependency for timestamp formatting.
fn iso_from_unix_seconds(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    let hour = day_seconds / 3600;
    let minute = (day_seconds % 3600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn appdata_root() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?;
    Ok(PathBuf::from(local))
}

fn install_dir() -> Result<PathBuf, String> {
    Ok(appdata_root()?.join("SpicetifyMemorySentry"))
}

fn data_dir() -> Result<PathBuf, String> {
    Ok(appdata_root()?.join("MemorySentryForSpicetify"))
}

fn program_dir() -> Result<PathBuf, String> {
    Ok(appdata_root()?.join("Programs").join("MemorySentryForSpicetify"))
}

fn default_settings() -> Settings {
    Settings {
        port: DEFAULT_PORT,
        token: String::new(),
        enabled: true,
        hidden_delay_seconds: DEFAULT_HIDDEN_DELAY_SECONDS,
        refresh_interval_ms: DEFAULT_REFRESH_INTERVAL_MS,
        optimize_when_background: false,
        optimize_when_minimized: true,
        optimize_when_hidden: true,
        manual_role_caps: BTreeMap::new(),
        #[cfg(feature = "debug-tools")]
        automatic_caps: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn test_settings() -> Settings {
        Settings { token: "a".repeat(64), ..default_settings() }
    }

    fn scanned(pid: u32, cmd: Option<&str>) -> memleash::ScannedProcess {
        let profile = spotify_profile();
        let is_root = profile.classify(cmd.unwrap_or(""), false, false).is_main;
        let class = profile.classify(cmd.unwrap_or(""), is_root, false);
        memleash::ScannedProcess {
            info: memleash::ProcessInfo {
                id: memleash::ProcessId { pid, creation_time: 100 },
                parent_pid: 1,
                exe_name: "Spotify.exe".to_string(),
            },
            command_line: cmd.map(str::to_string),
            role: class.role.to_string(),
            sub_label: class.sub_label.clone(),
            identity: class.identity.clone(),
            config: class.config.copied(),
            metrics: None,
            is_foreground: false,
            is_audio: false,
            is_root,
            is_main: class.is_main,
        }
    }

    fn capped_episode_state(base: &std::path::Path) -> AppState {
        let mut state = build_state(base.to_path_buf(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(episode::ProcessId { pid: 1, creation_time: 100 });
        let mut main = scanned(1, Some("spotify.exe"));
        main.info.parent_pid = 0;
        let mut renderer = scanned(2, Some("spotify.exe --type=renderer"));
        renderer.info.parent_pid = 1;
        state.processes = vec![main, renderer];
        state.snapshot_ok = true;
        for now in [10_000, 20_000] {
            state.snapshot_captured_at_ms = now;
            let _ = maybe_episode_optimize(&mut state, now, MemoryPressure::Normal);
        }
        for (pid, cap_mb) in [(1, 32), (2, 32)] {
            let record = BackupRecord::new(cap_mb, false);
            state.active_caps.insert(episode::ProcessId { pid, creation_time: 100 }, record);
        }
        state.snapshot_captured_at_ms = now_ms();
        state
    }

    fn app_snapshot(processes: Vec<memleash::ScannedProcess>, skipped: usize) -> memleash::AppSnapshot {
        memleash::AppSnapshot {
            exe_name: "Spotify.exe".to_string(),
            window_state: memleash::WindowState::Hidden,
            window: None,
            active_audio_pids: Default::default(),
            audio_available: true,
            processes,
            skipped_processes: skipped,
        }
    }

    #[test]
    fn unix_seconds_iso() {
        assert_eq!(iso_from_unix_seconds(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix_seconds(68_214_896), "1972-02-29T12:34:56Z");
        assert_eq!(iso_from_unix_seconds(1_794_060_000), "2026-11-07T14:00:00Z");
        assert_eq!(iso_from_unix_seconds(2_147_483_647), "2038-01-19T03:14:07Z");
    }

    #[test]
    fn classification_table() {
        // cmd, is_root, audio, role, sub-label, identity, is_main
        for (cmd, root, audio, role, sub, identity, main) in [
            ("spotify.exe", true, false, "Main", None, "Main", true),
            ("spotify.exe --type=renderer --renderer-client-id=7", false, false, "Renderer", Some("#7"), "Renderer:#7", false),
            ("spotify.exe --type=renderer --renderer-client-id=3", false, false, "Renderer", Some("#3"), "Renderer:#3", false),
            ("spotify.exe --type = renderer", false, false, "Renderer", None, "Renderer", false),
            ("spotify.exe --type=renderer --extension-process", false, false, "Renderer", Some("ext"), "Renderer:ext", false),
            ("spotify.exe --type=renderer --crashpad-handler", false, false, "Renderer", None, "Renderer", false),
            ("spotify.exe --type=gpu-process", false, false, "GPU", None, "GPU", false),
            ("Spotify.exe --type = gpu-process", false, false, "GPU", None, "GPU", false),
            ("spotify.exe --type=utility --utility-sub-type=network.mojom.NetworkService", false, false, "Utility", Some("network"), "Utility:network", false),
            ("spotify.exe --crashpad-handler", false, false, "Crashpad", None, "Crashpad", true),
            ("spotify.exe --no-capture-audio", false, false, "Helper", None, "Helper", true),
            ("spotify.exe --utility-sub-type=audio.mojom.AudioService", false, false, "Audio", None, "Audio", true),
            ("spotify.exe --type=utility --utility-sub-type=audio", false, false, "Audio", None, "Audio", false),
            ("spotify.exe --type=renderer", true, true, "Audio", None, "Audio", false),
            ("", false, false, "Helper", None, "Helper", false),
        ] {
            let class = spotify_profile().classify(cmd, root, audio);
            assert_eq!((class.role, class.sub_label.as_deref(), class.identity.as_str(), class.is_main), (role, sub, identity, main), "{cmd}");
        }
        assert_eq!(spotify_profile().exe_name(), "Spotify.exe");
        assert!(scanned(7, None).metrics.is_none());
    }

    #[test]
    fn scan_guard_rejects_partial() {
        let one = || vec![scanned(1, Some("spotify.exe"))];
        let mut no_audio = app_snapshot(one(), 0);
        no_audio.audio_available = false;
        for (snapshot, ok) in [
            (app_snapshot(vec![], 0), true),
            (app_snapshot(one(), 0), true),
            (app_snapshot(one(), 1), false),
            (app_snapshot(vec![], 2), false),
            (app_snapshot(vec![scanned(1, None), scanned(2, None)], 0), false),
            (no_audio, false),
            (app_snapshot(vec![scanned(1, Some("spotify.exe")), scanned(2, None)], 0), true),
        ] {
            assert_eq!(guard_scan(snapshot).is_ok(), ok);
        }
    }


    #[test]
    fn manual_caps_per_role() {
        let caps = parse_manual_role_caps(
            &parse_json_object(r#"{"manualRoleCaps":["Renderer:40","Renderer:@#7:80","Audio:512","Main:3","Unknown:40"]}"#).unwrap(),
        );
        assert_eq!(caps.len(), 2);
        assert_eq!(caps.get(&(ProcessRole::Renderer, None)), Some(&40));
        assert_eq!(caps.get(&(ProcessRole::Renderer, Some("#7".to_owned()))), Some(&80));
        let mut settings = test_settings();
        settings.manual_role_caps = caps;
        let config = episode_config(&settings);
        assert_eq!(config, {
            let mut expected = episode::Config::default();
            expected = expected.with_manual_cap(ProcessRole::Renderer, None, Some(40));
            expected = expected.with_manual_cap(ProcessRole::Renderer, Some("#7"), Some(80));
            expected
        });
    }

    #[test]
    fn settings_schema_round_trip() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("mss-schema-{}-{}.json", std::process::id(), unique));
        let mut settings = test_settings();
        settings.token = "0".repeat(32);
        write_settings(&path, &settings).expect("write settings");
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains(&format!("\"schemaVersion\": {CURRENT_SCHEMA_VERSION}")));
        // Field order stays the hand-written one, floats keep a decimal.
        let keys = ["\"port\"", "\"token\"", "\"enabled\"", "\"hiddenDelaySeconds\"", "\"refreshIntervalMs\"", "\"optimizeWhenBackground\"", "\"optimizeWhenMinimized\"", "\"optimizeWhenHidden\"", "\"manualRoleCaps\"", "\"schemaVersion\"", "\"version\""];
        let positions: Vec<usize> = keys.iter().map(|k| raw.find(k).unwrap()).collect();
        assert!(positions.windows(2).all(|w| w[0] < w[1]), "{raw}");
        assert!(raw.contains("\"hiddenDelaySeconds\": 2.0"), "{raw}");
        let loaded = load_settings(&path).expect("load settings");
        assert_eq!(loaded.token, "0".repeat(32));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn episode_config_triggers() {
        use episode::WindowState::{Minimized, Tray, VisibleBackground};
        // background, minimized, hidden, enabled -> triggered (visible, minimized, tray)
        for (bg, min, hid, enabled, expected) in [
            (false, true, false, true, (false, true, false)),
            (false, true, true, true, (false, true, true)),
            (true, true, false, true, (true, true, false)),
            (false, false, false, true, (false, true, true)),
            (true, true, true, false, (false, false, false)),
        ] {
            let mut settings = test_settings();
            settings.optimize_when_background = bg;
            settings.optimize_when_minimized = min;
            settings.optimize_when_hidden = hid;
            settings.enabled = enabled;
            settings.hidden_delay_seconds = 5.0;
            let config = episode_config(&settings);
            assert_eq!((config.triggered(VisibleBackground), config.triggered(Minimized), config.triggered(Tray)), expected);
            assert_eq!(config.background_delay_ms, 5_000);
        }
    }

    #[test]
    fn episode_config_manual_caps() {
        let mut settings = test_settings();
        settings.manual_role_caps = BTreeMap::from([((ProcessRole::Helper, None), 44)]);
        let mut expected = episode::Config::default();
        expected = expected.with_manual_cap(ProcessRole::Helper, None, Some(44));
        assert_eq!(episode_config(&settings), expected);
        settings.manual_role_caps =
            BTreeMap::from([((ProcessRole::Renderer, None), 999), ((ProcessRole::Gpu, None), 1)]);
        let mut expected = episode::Config::default();
        expected = expected.with_manual_cap(ProcessRole::Renderer, None, Some(MAX_CAP_MB));
        expected = expected.with_manual_cap(ProcessRole::Gpu, None, Some(MIN_CAP_MB));
        assert_eq!(episode_config(&settings), expected);
    }

    #[test]
    fn retry_decision_table() {
        use episode::Action::{Cap, Release, ReleaseAll, TrimAndCap};
        use RetryDecision::{Drop, Execute, Keep};
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        // action, triggered, fresh, still_target, desired -> decision
        for (action, triggered, fresh, target, desired, expected) in [
            (Release { id }, true, false, false, None, Execute(Release { id })),
            (Release { id }, true, true, true, Some(16), Drop),
            (ReleaseAll, false, false, false, None, Execute(ReleaseAll)),
            (ReleaseAll, true, true, false, None, Execute(ReleaseAll)),
            (TrimAndCap { id, cap_mb: 16 }, true, true, true, Some(16), Execute(Cap { id, cap_mb: 16 })),
            (TrimAndCap { id, cap_mb: 16 }, true, true, true, Some(8), Drop),
            (TrimAndCap { id, cap_mb: 16 }, true, true, true, None, Drop),
            (TrimAndCap { id, cap_mb: 16 }, true, false, true, Some(16), Keep),
            (TrimAndCap { id, cap_mb: 16 }, false, false, true, Some(16), Drop),
            (Cap { id, cap_mb: 16 }, true, true, true, Some(16), Execute(Cap { id, cap_mb: 16 })),
            (Cap { id, cap_mb: 16 }, true, false, true, Some(16), Keep),
            (Cap { id, cap_mb: 16 }, true, true, false, Some(16), Drop),
            (Cap { id, cap_mb: 16 }, false, false, true, Some(16), Drop),
        ] {
            assert_eq!(retry_decision(action, triggered, fresh, target, desired), expected, "{action:?}");
        }
    }

    #[test]
    fn release_retry_keeps_new_cap() {
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        let renderer = episode::Process { id, role: ProcessRole::Renderer, tag: None, audio_active: false };
        let mut policy = episode::Policy::new(episode::Config::default());
        let observe = |policy: &mut episode::Policy, now_ms, window| {
            policy.observe(episode::Observation {
                now_ms,
                window,
                pressure: MemoryPressure::Normal,
                processes: std::slice::from_ref(&renderer),
            })
        };
        assert!(observe(&mut policy, 0, episode::WindowState::Minimized).is_empty());
        assert_eq!(
            observe(&mut policy, 10_000, episode::WindowState::Minimized),
            vec![episode::Action::TrimAndCap { id, cap_mb: 32 }]
        );
        assert_eq!(
            observe(&mut policy, 11_000, episode::WindowState::Foreground),
            vec![episode::Action::ReleaseAll]
        );
        assert!(observe(&mut policy, 12_000, episode::WindowState::Minimized).is_empty());
        assert_eq!(
            observe(&mut policy, 20_000, episode::WindowState::Minimized),
            vec![episode::Action::TrimAndCap { id, cap_mb: 32 }]
        );
        assert_eq!(
            retry_decision(episode::Action::ReleaseAll, true, true, false, None),
            RetryDecision::Execute(episode::Action::ReleaseAll)
        );
        assert_eq!(policy.desired_cap(id), Some(32));
        assert_eq!(
            retry_decision(episode::Action::Release { id }, true, true, true, policy.desired_cap(id)),
            RetryDecision::Drop
        );
        assert_eq!(
            observe(&mut policy, 21_000, episode::WindowState::Foreground),
            vec![episode::Action::ReleaseAll]
        );
        assert_eq!(
            retry_decision(episode::Action::ReleaseAll, false, true, false, None),
            RetryDecision::Execute(episode::Action::ReleaseAll)
        );
    }


    #[test]
    fn retry_queue_table() {
        let base = std::env::temp_dir().join(format!("mss-retry-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        let trim = episode::Action::TrimAndCap { id, cap_mb: 32 };
        let cap = episode::Action::Cap { id, cap_mb: 16 };
        let release = episode::Action::Release { id };
        queue_retry(&mut state, trim, 1_000);
        queue_retry(&mut state, trim, 1_100);
        queue_retry(&mut state, cap, 1_000);
        queue_retry(&mut state, release, 1_000);
        queue_retry(&mut state, cap, 1_100);
        assert_eq!(state.pending_actions.len(), 3, "distinct actions queue once each");
        assert!(take_due_retries(&mut state, 1_000 + ACTION_RETRY_DELAY_MS - 1).is_empty());
        assert_eq!(
            take_due_retries(&mut state, 1_000 + ACTION_RETRY_DELAY_MS),
            vec![trim, cap, release],
            "due retries keep queue order"
        );
        let decision = retry_decision(trim, true, false, true, Some(32));
        assert_eq!(decision, RetryDecision::Keep);
        queue_retry(&mut state, trim, 10_000);
        assert!(take_due_retries(&mut state, 10_000 + ACTION_RETRY_DELAY_MS - 1).is_empty());
        assert_eq!(take_due_retries(&mut state, 10_000 + ACTION_RETRY_DELAY_MS), vec![trim]);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn cap_retry_runs_for_active_audio() {
        let base = std::env::temp_dir().join(format!("mss-audio-retry-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        state.processes[1].is_audio = true;
        state.snapshot_captured_at_ms = 30_000;
        state.pending_actions.clear();
        let audio_id = episode::ProcessId { pid: 2, creation_time: 100 };
        state.pending_actions.push((episode::Action::TrimAndCap { id: audio_id, cap_mb: 46 }, 30_000));
        let _ = maybe_episode_optimize(&mut state, 30_000, MemoryPressure::Plentiful);
        // Fake pids fail; the due audio retry runs as Cap, no second trim.
        let failures = &state.last_action_failures.as_ref().expect("pass acted");
        assert!(failures.iter().filter(|failure| failure.contains("Cap") && failure.contains("pid: 2") && failure.contains("cap_mb: 46")).count() >= 2, "{failures:?}");
        assert!(state.pending_actions.contains(&(episode::Action::Cap { id: audio_id, cap_mb: 46 }, 30_000 + ACTION_RETRY_DELAY_MS)), "{:?}", state.pending_actions);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn execute_action_refusals() {
        let base = std::env::temp_dir().join(format!("mss-exec-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let me = memleash::ProcessId::from_pid(std::process::id()).expect("current ProcessId");
        let id = episode::ProcessId { pid: me.pid, creation_time: me.creation_time };
        let targets = vec![episode::Process { id, role: ProcessRole::Renderer, tag: None, audio_active: false }];
        execute_action(&mut state, episode::Action::Cap { id, cap_mb: 64 }, &targets)
            .expect("cap without trim");
        assert_eq!(state.active_caps[&id].applied_maximum_mb, Some(64));
        assert!(!state.recent_events.back().unwrap().message.contains("memory released first"));
        execute_action(&mut state, episode::Action::TrimAndCap { id, cap_mb: 64 }, &targets)
            .expect("trim then cap");
        assert!(state.recent_events.back().unwrap().message.contains("memory released first"));
        execute_action(&mut state, episode::Action::Release { id }, &targets).expect("release");
        assert!(state.active_caps.is_empty());
        let fake = episode::ProcessId { pid: 7, creation_time: 100 };
        assert!(execute_action(
            &mut state,
            episode::Action::TrimAndCap { id: fake, cap_mb: 16 },
            &targets
        )
        .is_err());
        assert!(state.active_caps.is_empty(), "refused cap leaves no record");
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn restore_undesired_only() {
        let base = std::env::temp_dir().join(format!("mss-undesired-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let renderer = episode::Process {
            id: episode::ProcessId { pid: 4, creation_time: 100 },
            role: ProcessRole::Renderer,
            tag: None,
            audio_active: false,
        };
        for now_ms in [0, 10_000] {
            state.policy.observe(episode::Observation {
                now_ms,
                window: episode::WindowState::Minimized,
                pressure: MemoryPressure::Normal,
                processes: std::slice::from_ref(&renderer),
            });
        }
        assert_eq!(state.policy.desired_cap(renderer.id), Some(32));
        for pid in [4, u32::MAX - 3] {
            let record = BackupRecord::new(16, false);
            state.active_caps.insert(episode::ProcessId { pid, creation_time: 100 }, record);
        }
        assert_eq!(restore_undesired(&mut state, "test"), (1, 0));
        assert!(state.active_caps.contains_key(&episode::ProcessId { pid: 4, creation_time: 100 }), "desired record stands");
        assert_eq!(state.active_caps.len(), 1, "released record is removed");
        state.policy.observe(episode::Observation {
            now_ms: 20_000,
            window: episode::WindowState::Foreground,
            pressure: MemoryPressure::Normal,
            processes: &[renderer],
        });
        assert_eq!(restore_undesired(&mut state, "test"), (0, 1));
        assert!(state.active_caps.contains_key(&episode::ProcessId { pid: 4, creation_time: 100 }), "failed release keeps its record");
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn release_persist_failure_retries_removal() {
        let base = std::env::temp_dir().join(format!("mss-release-persist-{}-{}", std::process::id(), now_ms()));
        fs::create_dir_all(&base).expect("base dir");
        let mut state = build_state(base.clone(), test_settings());
        // A directory where the backup file belongs makes removal fail.
        fs::create_dir_all(&state.backup_path).expect("blocking directory");
        let id = episode::ProcessId { pid: u32::MAX - 3, creation_time: 100 };
        let record = BackupRecord::new(16, false);
        state.active_caps.insert(id, record);
        assert!(execute_action(&mut state, episode::Action::Release { id }, &[]).is_err(),
            "persist failure after release is an error, not success");
        assert!(state.active_caps.is_empty(), "the release itself happened");
        assert_eq!(restore_all(&mut state, "test"), (0, 1),
            "restore with nothing left still reports the failed removal");
        fs::remove_dir(&state.backup_path).expect("unblock removal");
        fs::write(&state.backup_path, "stale\n").expect("stale backup file");
        execute_action(&mut state, episode::Action::Release { id }, &[])
            .expect("retry releases and persists the removal");
        assert!(!state.backup_path.exists(), "stale recovery file is gone");
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn pass_actions_before_retries() {
        let base = std::env::temp_dir().join(format!("mss-pass-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(episode::ProcessId { pid: 1, creation_time: 100 });
        let mut main = scanned(1, Some("spotify.exe"));
        main.info.parent_pid = 0;
        let mut renderer = scanned(2, Some("spotify.exe --type=renderer"));
        renderer.info.parent_pid = 1;
        state.processes = vec![main, renderer];
        state.snapshot_ok = true;
        state.snapshot_captured_at_ms = 10_000;
        let _ = maybe_episode_optimize(&mut state, 10_000, MemoryPressure::Normal);
        assert!(state.pending_actions.is_empty());
        assert!(state.last_action_failures.is_none());
        let denied = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: 4, creation_time: 100 }, denied);
        state.pending_actions.push((episode::Action::ReleaseAll, 20_000));
        state.snapshot_captured_at_ms = 20_000;
        let _ = maybe_episode_optimize(&mut state, 20_000, MemoryPressure::Normal);
        let failures = &state.last_action_failures.as_ref().expect("pass acted");
        assert_eq!(failures.len(), 3, "{failures:?}");
        assert!(failures[0].contains("TrimAndCap") && failures[0].contains("pid: 1"), "{failures:?}");
        assert!(failures[1].contains("TrimAndCap") && failures[1].contains("pid: 2"), "{failures:?}");
        assert!(failures[2].contains("ReleaseAll"), "retries run after the pass: {failures:?}");
        assert_eq!(
            state.pending_actions,
            vec![
                (episode::Action::TrimAndCap { id: episode::ProcessId { pid: 1, creation_time: 100 }, cap_mb: 32 }, 20_000 + ACTION_RETRY_DELAY_MS),
                (episode::Action::TrimAndCap { id: episode::ProcessId { pid: 2, creation_time: 100 }, cap_mb: 32 }, 20_000 + ACTION_RETRY_DELAY_MS),
                (episode::Action::ReleaseAll, 20_000 + ACTION_RETRY_DELAY_MS),
            ]
        );
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn stale_pass_keeps_caps() {
        let base = std::env::temp_dir().join(format!("mss-stale-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        state.snapshot_captured_at_ms = 20_000;
        state.pending_actions.clear();
        state.processes[1].is_audio = true;
        let mut utility = scanned(3, Some("spotify.exe --type=utility"));
        utility.info.parent_pid = 1;
        state.processes.push(utility);
        let cap_retry = episode::Action::Cap {
            id: episode::ProcessId { pid: 1, creation_time: 100 },
            cap_mb: 32,
        };
        state.pending_actions.push((cap_retry, 30_000));
        state.last_action_failures = None;
        let _ = maybe_episode_optimize(&mut state, 30_000, MemoryPressure::Normal);
        assert!(state.last_action_failures.is_none(), "stale pass acts on nothing");
        assert_eq!(
            state.policy.desired_cap(episode::ProcessId { pid: 2, creation_time: 100 }),
            Some(32),
            "the episode stands"
        );
        assert_eq!(
            state.policy.desired_cap(episode::ProcessId { pid: 3, creation_time: 100 }),
            None,
            "the stale tree never fed the policy"
        );
        assert_eq!(
            state.pending_actions,
            vec![(cap_retry, 30_000 + ACTION_RETRY_DELAY_MS)],
            "due cap retry is kept for a fresh pass"
        );
        let _ = fs::remove_dir_all(base);
    }
    #[cfg(feature = "debug-tools")]
    #[test]
    fn debug_actions_edit_floors_window_and_hold() {
        // No Spotify processes: caps and apply fail instead of reporting ok,
        // and the apply stays pending for a later pass with targets.
        let base = std::env::temp_dir().join(format!("mss-debug-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        for body in [
            r#"{"action":"setAutomaticFloor","role":"Renderer","capMB":86}"#,
            r#"{"action":"setManualCap","role":"Renderer","capMB":40}"#,
            r#"{"action":"applyCaps"}"#,
        ] {
            let (status, _, payload) = api_action(&mut state, body);
            assert_eq!(status, 400, "{body}: {payload}");
        }
        assert!(state.settings.automatic_caps.is_empty());
        assert!(state.settings.manual_role_caps.is_empty());
        assert!(state.debug_apply_now, "zero targets must not spend the apply");
        assert!(!state.debug_hold_released);
        // Unknown keys and wrong types fail loudly, in actions and config.
        for body in [
            r#"{"action":"applyCaps","bogus":1}"#,
            r#"{"action":"setAutomaticFloor","role":"Renderer","scarce":true,"capMB":86}"#,
            r#"{"action":"setDebugWindow","state":1}"#,
            r#"{"action":"setManualCap","role":"Renderer","capMB":"40"}"#,
            r#"{"action":"setManualCap","role":"Renderer","tag":123,"capMB":40}"#,
            r#"{"action":"applyCaps","action":"applyCaps"}"#,
            r#"{"action":"applyCaps",}"#,
            r#"{"action":"setDebugWindow","state":"minimized","state":"tray"}"#,
            r#"{"action":"setDebugWindow","role":"Renderer","state":"minimized"}"#,
            r#"{"action":"clearManualCaps","role":"Renderer"}"#,
            r#"{"action":"applyCaps","state":"minimized"}"#,
        ] {
            let (status, _, payload) = api_action(&mut state, body);
            assert_eq!(status, 400, "{body}: {payload}");
        }
        let (status, _, payload) = api_action(&mut state, r#"{"action":"applyCaps","action":"applyCaps"}"#);
        assert_eq!(status, 400);
        assert!(payload.contains(r#"Duplicate key \"action\"."#), "{payload}");
        assert_eq!(
            update_config(&mut state, r#"{"enabled":true,"enabled":false}"#).unwrap_err(),
            r#"Duplicate key "enabled"."#
        );
        for body in [
            r#"{"bogus":true}"#,
            r#"{"enabled":"true"}"#,
            r#"{"hiddenDelaySeconds":0.1}"#,
            r#"{"hiddenDelaySeconds":61}"#,
            r#"{"hiddenDelaySeconds":"1"}"#,
            r#"{"refreshIntervalMs":100}"#,
            r#"{"refreshIntervalMs":1.5}"#,
            r#"{"optimizeWhenBackground":false,"optimizeWhenMinimized":false,"optimizeWhenHidden":false}"#,
        ] {
            assert!(update_config(&mut state, body).is_err(), "{body}");
        }
        assert!(state.settings.enabled && state.settings.optimize_when_minimized);
        assert_eq!(state.settings.hidden_delay_seconds, DEFAULT_HIDDEN_DELAY_SECONDS);
        update_config(&mut state, r#"{"enabled":true,"optimizeWhenMinimized":true,"optimizeWhenHidden":true,"optimizeWhenBackground":false,"hiddenDelaySeconds":0.5}"#)
            .expect("valid debug config");
        assert_eq!(state.settings.hidden_delay_seconds, 0.5);
        let _ = fs::remove_dir_all(&base);

        // Fake PIDs cannot be capped, so a real cap attempt surfaces as an
        // error; setting values while foreground/hold only records them.
        let base = std::env::temp_dir().join(format!("mss-debug-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        // Episode already running: changing a cap tries to apply it now.
        let (status, _, payload) = api_action(&mut state, r#"{"action":"setManualCap","role":"Renderer","capMB":40}"#);
        assert_eq!(status, 400, "manual cap failure must not report ok: {payload}");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"clearManualCap","role":"Renderer"}"#);
        assert_eq!(status, 400, "clearing one manual cap also applies now: {payload}");
        assert!(state.settings.manual_role_caps.is_empty());
        // Second clear is a no-op: debug runs the pass and errors
        // instead of reporting ok.
        let (status, _, payload) = api_action(&mut state, r#"{"action":"clearManualCap","role":"Renderer"}"#);
        assert_eq!(status, 400, "no-op clear must not report ok: {payload}");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"setAutomaticFloor","role":"Main","capMB":20}"#);
        assert_eq!(status, 400, "floor cap failure must not report ok: {payload}");
        let (status, _, _) = api_action(&mut state, r#"{"action":"clearAutomaticFloors"}"#);
        assert_eq!(status, 400, "clearing back to the default cap also applies now");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"setDebugWindow","state":"foreground"}"#);
        assert_eq!(status, 200, "{payload}");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"setAutomaticFloor","role":"Renderer","capMB":86}"#);
        assert_eq!(status, 200, "{payload}");
        assert!(payload.contains(r#""automaticCaps":[{"role":"Renderer","capMB":86}]"#), "{payload}");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"setManualCap","role":"Renderer","capMB":40}"#);
        assert_eq!(status, 200, "{payload}");
        assert!(payload.contains(r#""manualCaps":[{"role":"Renderer","tag":null,"capMB":40}]"#), "{payload}");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"clearManualCaps"}"#);
        assert_eq!(status, 200, "{payload}");
        assert!(payload.contains(r#""manualCaps":[]"#), "{payload}");
        assert!(state.settings.manual_role_caps.is_empty());
        let (status, _, payload) = api_action(&mut state, r#"{"action":"setManualCap","role":"Renderer","tag":null,"capMB":40}"#);
        assert_eq!(status, 200, "tag null is the role cap: {payload}");
        let (status, _, _) = api_action(&mut state, r#"{"action":"setAutomaticFloor","role":"Renderer","capMB":999}"#);
        assert_eq!(status, 400);
        let (status, _, _) = api_action(&mut state, r##"{"action":"setAutomaticFloor","role":"Renderer","tag":"#6","capMB":86}"##);
        assert_eq!(status, 400, "floors are by role only, no tag");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"setDebugWindow","state":"minimized"}"#);
        assert_eq!(status, 200, "{payload}");
        let (status, _, _) = api_action(&mut state, r#"{"action":"setDebugWindow"}"#);
        assert_eq!(status, 400, "missing state must not clear");
        let (status, _, _) = api_action(&mut state, r#"{"action":"setDebugWindow","state":"unknown"}"#);
        assert_eq!(status, 400, "unknown is not a debug window");
        assert_eq!(state.debug_window, Some(episode::WindowState::Minimized));
        let (status, _, payload) = api_action(&mut state, r#"{"action":"releaseCaps"}"#);
        assert_eq!(status, 200, "{payload}");
        assert!(state.debug_hold_released);
        // Apply runs the pass now; the fake processes fail to cap.
        let (status, _, payload) = api_action(&mut state, r#"{"action":"applyCaps"}"#);
        assert_eq!(status, 400, "cap failure must not report ok: {payload}");
        assert!(!state.debug_hold_released);
        assert!(!state.debug_apply_now, "apply with targets is spent");
        let payload = status_payload(&state);
        assert!(payload.contains(r#""debug":{"window":"minimized","holdReleased":false,"applyPending":false}"#), "{payload}");
        assert!(!payload.contains("cpuTimeMs") && !payload.contains("audioActive"), "{payload}");
        let (status, _, payload) = api_action(&mut state, r#"{"action":"clearAutomaticFloors"}"#);
        assert_eq!(status, 200, "{payload}");
        assert!(payload.contains(r#""automaticCaps":[]"#), "{payload}");
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn partial_shutdown_forgets_caps() {
        let base = std::env::temp_dir().join(format!("mss-shutdown-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(episode::ProcessId { pid: 1, creation_time: 100 });
        let mut main = scanned(1, Some("spotify.exe"));
        main.info.parent_pid = 0;
        let mut renderer = scanned(2, Some("spotify.exe --type=renderer"));
        renderer.info.parent_pid = 1;
        state.processes = vec![main, renderer];
        state.snapshot_ok = true;
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        state.snapshot_captured_at_ms = 10_000;
        let _ = maybe_episode_optimize(&mut state, 10_000, MemoryPressure::Normal);
        state.snapshot_captured_at_ms = 20_000;
        let _ = maybe_episode_optimize(&mut state, 20_000, MemoryPressure::Normal);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(32));
        state.pending_actions.clear();

        let (status, _, payload) = api_action(&mut state, r#"{"action":"restoreNow"}"#);
        assert_eq!(status, 400);
        assert!(payload.contains("Unknown action"), "{payload}");
        assert!(!state.shutdown_requested);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(32));

        for pid in [u32::MAX - 3, 4] {
            let record = BackupRecord::new(16, false);
            state.active_caps.insert(episode::ProcessId { pid, creation_time: 100 }, record);
        }
        let (status, _, _) = api_action(&mut state, r#"{"action":"shutdown"}"#);
        assert_eq!(status, 409);
        assert!(!state.shutdown_requested);
        assert_eq!(state.policy.desired_cap(renderer_id), None);
        assert!(
            matches!(state.pending_actions.as_slice(), [(episode::Action::ReleaseAll, _)]),
            "partial shutdown queues a release retry for the failed record: {:?}",
            state.pending_actions
        );
        state.snapshot_captured_at_ms = 21_000;
        let _ = maybe_episode_optimize(&mut state, 21_000, MemoryPressure::Normal);
        let failures = &state.last_action_failures.as_ref().expect("re-cap pass");
        assert_eq!(failures.len(), 2, "{failures:?}");
        assert!(failures.iter().all(|f| f.contains("Cap {") && !f.contains("Trim")), "{failures:?}");
        assert_eq!(state.policy.desired_cap(renderer_id), Some(32));
        state.settings.manual_role_caps.insert((ProcessRole::Renderer, None), 40);
        state.snapshot_captured_at_ms = 21_500;
        let _ = maybe_episode_optimize(&mut state, 21_500, MemoryPressure::Normal);
        let failures = &state.last_action_failures.as_ref().expect("manual pass");
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].contains("cap_mb: 40"), "{failures:?}");
        assert_eq!(state.policy.desired_cap(renderer_id), Some(40));

        state.active_caps.clear();
        let pending_before = state.pending_actions.clone();
        let (status, _, _) = api_action(&mut state, r#"{"action":"shutdown"}"#);
        assert_eq!(status, 200);
        assert!(state.shutdown_requested);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(40));
        state.snapshot_captured_at_ms = 22_000;
        let _ = maybe_episode_optimize(&mut state, 22_000, MemoryPressure::Scarce);
        assert_eq!(state.pending_actions, pending_before, "no pass re-caps after shutdown");
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn fresh_window_report_releases() {
        let base = std::env::temp_dir().join(format!("mss-window-report-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(episode::ProcessId { pid: 1, creation_time: 100 });
        let mut main = scanned(1, Some("spotify.exe"));
        main.info.parent_pid = 0;
        let mut renderer = scanned(2, Some("spotify.exe --type=renderer"));
        renderer.info.parent_pid = 1;
        state.processes = vec![main, renderer];
        state.snapshot_ok = true;
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        state.snapshot_captured_at_ms = 10_000;
        let _ = maybe_episode_optimize(&mut state, 10_000, MemoryPressure::Normal);
        state.client_foreground = true;
        state.client_state_at_ms = 10_000;
        state.snapshot_captured_at_ms = 20_000;
        let _ = maybe_episode_optimize(&mut state, 20_000, MemoryPressure::Normal);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(32), "stale window report still caps");
        state.client_state_at_ms = 21_000;
        state.snapshot_captured_at_ms = 21_000;
        let _ = maybe_episode_optimize(&mut state, 21_000, MemoryPressure::Normal);
        assert_eq!(state.policy.desired_cap(renderer_id), None);
        state.client_foreground = false;
        state.client_state_at_ms = 22_000;
        state.snapshot_captured_at_ms = 22_000;
        let _ = maybe_episode_optimize(&mut state, 22_000, MemoryPressure::Normal);
        state.client_state_at_ms = 24_001;
        state.snapshot_captured_at_ms = 24_001;
        let _ = maybe_episode_optimize(&mut state, 24_001, MemoryPressure::Normal);
        assert_eq!(
            state.policy.desired_cap(renderer_id),
            Some(32),
            "fresh unfocused window report still caps"
        );
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn untriggered_purges_retries() {
        let base = std::env::temp_dir().join(format!("mss-purge-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(episode::ProcessId { pid: 1, creation_time: 100 });
        let mut main = scanned(1, Some("spotify.exe"));
        main.info.parent_pid = 0;
        let mut renderer = scanned(2, Some("spotify.exe --type=renderer"));
        renderer.info.parent_pid = 1;
        state.processes = vec![main, renderer];
        state.snapshot_ok = true;
        state.snapshot_captured_at_ms = 10_000;
        let _ = maybe_episode_optimize(&mut state, 10_000, MemoryPressure::Plentiful);
        assert!(state.pending_actions.is_empty());
        let main_id = episode::ProcessId { pid: 1, creation_time: 100 };
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        state.pending_actions = vec![
            (episode::Action::TrimAndCap { id: renderer_id, cap_mb: 32 }, 12_500),
            (episode::Action::Cap { id: renderer_id, cap_mb: 32 }, 12_500),
            (episode::Action::TrimAndCap { id: main_id, cap_mb: 32 }, 12_500),
            (episode::Action::Release { id: renderer_id }, 99_000),
            (episode::Action::ReleaseAll, 99_000),
        ];
        state.window_state = episode::WindowState::Foreground;
        state.snapshot_captured_at_ms = 10_500;
        let _ = maybe_episode_optimize(&mut state, 10_500, MemoryPressure::Plentiful);
        assert_eq!(
            state.pending_actions,
            vec![
                (episode::Action::Release { id: renderer_id }, 99_000),
                (episode::Action::ReleaseAll, 99_000),
            ]
        );
        state.window_state = episode::WindowState::Minimized;
        state.snapshot_captured_at_ms = 11_000;
        let _ = maybe_episode_optimize(&mut state, 11_000, MemoryPressure::Plentiful);
        state.snapshot_captured_at_ms = 12_500;
        let _ = maybe_episode_optimize(&mut state, 12_500, MemoryPressure::Plentiful);
        assert!(
            state.pending_actions.iter().all(|(action, _)| matches!(
                action,
                episode::Action::Release { .. } | episode::Action::ReleaseAll
            )),
            "no retry trim inside the delay: {:?}",
            state.pending_actions
        );
        state.snapshot_captured_at_ms = 13_001;
        let _ = maybe_episode_optimize(&mut state, 13_001, MemoryPressure::Plentiful);
        let failures = &state.last_action_failures.as_ref().expect("cap pass");
        assert_eq!(failures.len(), 2, "one cap per process: {failures:?}");
        assert!(failures.iter().all(|f| f.contains("TrimAndCap {")), "{failures:?}");
        let releases = vec![
            (episode::Action::Release { id: renderer_id }, 99_000),
            (episode::Action::ReleaseAll, 99_000),
        ];
        for (window, enabled, now) in [
            (episode::WindowState::Unknown, true, 14_000),
            (episode::WindowState::Minimized, false, 15_000),
        ] {
            state.pending_actions = vec![
                (episode::Action::TrimAndCap { id: renderer_id, cap_mb: 32 }, 99_000),
                (episode::Action::Cap { id: renderer_id, cap_mb: 32 }, 99_000),
                (episode::Action::TrimAndCap { id: main_id, cap_mb: 32 }, 99_000),
            ];
            state.pending_actions.extend(releases.iter().copied());
            state.window_state = window;
            state.settings.enabled = enabled;
            state.snapshot_captured_at_ms = now;
            let _ = maybe_episode_optimize(&mut state, now, MemoryPressure::Plentiful);
            assert_eq!(state.pending_actions, releases, "purge on {window:?} enabled={enabled}");
        }
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn release_failure_reported() {
        let base = std::env::temp_dir().join(format!("mss-release-exec-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let targets: Vec<episode::Process> = Vec::new();
        let run = |state: &mut AppState, action| execute_action(state, action, &targets);
        let denied_id = episode::ProcessId { pid: 4, creation_time: 100 };
        let denied = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: 4, creation_time: 100 }, denied);
        assert!(run(&mut state, episode::Action::Release { id: denied_id }).is_err());
        assert!(state.active_caps.contains_key(&episode::ProcessId { pid: 4, creation_time: 100 }));
        let error = run(&mut state, episode::Action::ReleaseAll)
            .expect_err("failed release-all is an error, so it is retried");
        assert!(error.contains("could not be released"), "{error}");
        assert!(state.active_caps.contains_key(&episode::ProcessId { pid: 4, creation_time: 100 }));
        state.active_caps.clear();
        let gone_id = episode::ProcessId { pid: u32::MAX - 3, creation_time: 100 };
        let gone = BackupRecord::new(16, false);
        state.active_caps.insert(gone_id, gone);
        run(&mut state, episode::Action::ReleaseAll).expect("gone releases");
        assert!(state.active_caps.is_empty());
        run(&mut state, episode::Action::Release { id: gone_id }).expect("no-record gone");
        let other = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: std::process::id(), creation_time: 999 }, other);
        run(
            &mut state,
            episode::Action::Release {
                id: episode::ProcessId { pid: std::process::id(), creation_time: 1 },
            },
        )
        .expect("reused pid is success");
        assert!(state.active_caps.contains_key(&episode::ProcessId { pid: std::process::id(), creation_time: 999 }));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn release_id_outcomes() {
        let gone = episode::ProcessId { pid: u32::MAX - 3, creation_time: 100 };
        assert_eq!(release_id(gone).ok(), Some(ReleaseOutcome::ProcessGone));
        let reused = episode::ProcessId { pid: std::process::id(), creation_time: 1 };
        assert_eq!(release_id(reused).ok(), Some(ReleaseOutcome::PidReused));
        let denied = episode::ProcessId { pid: 4, creation_time: 100 };
        let error = release_id(denied).err().expect("system process denies release");
        assert!(error.access_denied, "{}", error.message);
    }

    #[test]
    fn cap_failure_restores_record() {
        let base = std::env::temp_dir().join(format!("mss-pin-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let fake = episode::ProcessId { pid: 7, creation_time: 100 };
        let previous = BackupRecord::new(16, false);
        state.active_caps.insert(fake, previous);
        assert!(persist_or_log(&mut state));
        assert!(apply_episode_cap(&mut state, fake, ProcessRole::Renderer, None, 8, true).is_err());
        assert_eq!(state.active_caps[&fake].applied_maximum_mb, Some(16));
        assert_eq!(load_backup_file(&state.backup_path)[&fake].applied_maximum_mb, Some(16));

        let me = memleash::ProcessId::from_pid(std::process::id()).expect("current ProcessId");
        let id = episode::ProcessId { pid: me.pid, creation_time: me.creation_time };
        let stale = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: me.pid, creation_time: 999 }, stale);
        apply_episode_cap(&mut state, id, ProcessRole::Renderer, None, 64, true).expect("trim and cap");
        assert_eq!(state.active_caps[&id].applied_maximum_mb, Some(64));
        assert_eq!(load_backup_file(&state.backup_path)[&id].applied_maximum_mb, Some(64));
        apply_episode_cap(&mut state, id, ProcessRole::Renderer, None, 64, false).expect("cap only");
        restore_one_record(&mut state, id, "test cleanup").expect("own cap releases again");

        let blocker = base.join("blocker");
        fs::write(&blocker, "file").expect("blocker file");
        state.backup_path = blocker.join("working-set-backup.tsv");
        let error = apply_episode_cap(&mut state, fake, ProcessRole::Renderer, None, 20, false)
            .expect_err("persist failure stops before the pin");
        assert!(error.contains("could not be saved"), "{error}");
        assert_eq!(state.active_caps[&fake].applied_maximum_mb, Some(16));

        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn snapshot_freshness_by_capture() {
        let base = std::env::temp_dir().join(format!("mss-fresh-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let now = now_ms();
accept_snapshot(&mut state, Vec::new(), now - SNAPSHOT_STALE_MS - 1);
        assert!(!snapshot_fresh(&state, now));
accept_snapshot(&mut state, Vec::new(), now);
        assert!(snapshot_fresh(&state, now));
        assert!(snapshot_fresh(&state, now + SNAPSHOT_STALE_MS));
        assert!(!snapshot_fresh(&state, now + SNAPSHOT_STALE_MS + 1));
        state.snapshot_ok = false;
        assert!(!snapshot_fresh(&state, now));
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn never_all_triggers_off() {
        let base = std::env::temp_dir().join(format!(
            "mss-triggers-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let settings = test_settings();
        let mut state = build_state(base.clone(), settings);
        assert!(!state.settings.optimize_when_background);
        assert!(state.settings.optimize_when_minimized);
        assert!(state.settings.optimize_when_hidden);
        update_config(
            &mut state,
            r#"{"optimizeWhenBackground":true,"optimizeWhenMinimized":false,"optimizeWhenHidden":false}"#,
        )
        .expect("explicit trigger change should save");
        assert!(state.settings.optimize_when_background);
        assert!(!state.settings.optimize_when_minimized);
        assert!(!state.settings.optimize_when_hidden);
        update_config(&mut state, r#"{"optimizeWhenBackground":false}"#)
            .expect("an all-off trigger set should be coerced");
        assert!(!state.settings.optimize_when_background);
        assert!(state.settings.optimize_when_minimized);
        assert!(state.settings.optimize_when_hidden);
        let loaded = load_settings(&state.settings_path).expect("trigger states should persist");
        assert!(!loaded.optimize_when_background);
        assert!(loaded.optimize_when_minimized);
        assert!(loaded.optimize_when_hidden);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn settings_trigger_defaults_preserve_explicit_choices() {
        let base = std::env::temp_dir().join(format!("mss-trigger-defaults-{}-{}", std::process::id(), now_ms()));
        fs::create_dir_all(&base).unwrap();
        let path = base.join("settings.json");
        let token = "a".repeat(64);
        for (fields, expected) in [
            ("", (false, true, true)),
            (r#","optimizeWhenBackground":true,"optimizeWhenMinimized":false,"optimizeWhenHidden":false"#, (true, false, false)),
            (r#","optimizeWhenBackground":false,"optimizeWhenMinimized":false,"optimizeWhenHidden":false"#, (false, true, true)),
        ] {
            fs::write(&path, format!(r#"{{"token":"{token}"{fields}}}"#)).unwrap();
            let loaded = load_settings(&path).expect("trigger settings should load");
            assert_eq!((loaded.optimize_when_background, loaded.optimize_when_minimized, loaded.optimize_when_hidden), expected);
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn json_accessors_keep_whole_typed_values() {
        let object = parse_json_object(r#"{"capMB":36,"enabled":true,"autoOptimize":false,"delay":1.5}"#).unwrap();
        assert_eq!(json_u64(&object, "capMB"), Some(36));
        assert_eq!(json_bool(&object, "enabled"), Some(true));
        assert_eq!(json_bool(&object, "autoOptimize"), Some(false));
        assert_eq!(json_f64(&object, "delay"), Some(1.5));
        assert_eq!(json_f64(&object, "capMB"), Some(36.0));
        for body in [
            r#"{"capMB":36.5}"#,
            r#"{"capMB":-36}"#,
            r#"{"capMB":"36"}"#,
            r#"{"enabled":"true"}"#,
            r#"{"enabled":truex}"#,
        ] {
            let object = parse_json_object(body).unwrap_or_default();
            assert_eq!(json_u64(&object, "capMB"), None, "{body}");
            assert_eq!(json_bool(&object, "enabled"), None, "{body}");
        }
        assert!(parse_json_object(r#"{"enabled": tru x}"#).is_none());
        assert!(parse_json_object("[1,2]").is_none());
        assert!(parse_json_object("{} garbage").is_none());
    }

    #[test]
    fn duplicate_keys_first_wins_for_settings_and_bodies_reject() {
        let object = parse_json_object(r#"{"port":1111,"port":2222}"#).unwrap();
        assert_eq!(json_u64(&object, "port"), Some(1111));
        assert!(parse_flat_body(r#"{"action":"shutdown","action":"shutdown"}"#).is_none());
        assert!(parse_flat_body(r#"{"action":{"nested":true}}"#).is_none());
        assert!(parse_flat_body(r#"{"action":["shutdown"]}"#).is_none());
        // Escapes decode now instead of rejecting the whole body.
        let object = parse_flat_body(r#"{"role":"Render\u0065r"}"#).unwrap();
        assert_eq!(json_string(&object, "role"), Some("Renderer"));
    }

    #[test]
    fn settings_tolerate_mistyped_and_duplicate_fields() {
        let base = std::env::temp_dir().join(format!("mss-tolerant-{}-{}", std::process::id(), now_ms()));
        fs::create_dir_all(&base).unwrap();
        let path = base.join("settings.json");
        let token = "a".repeat(64);
        fs::write(&path, format!(
            r#"{{"token":"{token}","port":39001,"port":1,"enabled":"yes","hiddenDelaySeconds":1e2,"refreshIntervalMs":1.5,"manualRoleCaps":["Audio:36",7]}}"#
        )).unwrap();
        let loaded = load_settings(&path).expect("tolerant settings load");
        assert_eq!(loaded.port, 39001, "first duplicate wins");
        assert!(loaded.enabled, "mistyped bool defaults");
        assert_eq!(loaded.hidden_delay_seconds, MAX_HIDDEN_DELAY_SECONDS, "exponent clamps");
        assert_eq!(loaded.refresh_interval_ms, DEFAULT_REFRESH_INTERVAL_MS);
        assert!(loaded.manual_role_caps.is_empty(), "one bad entry drops the array");
        // Garbage around a token no longer loads; setup keeps defaults
        // with a fresh token instead of resurrecting fields.
        fs::write(&path, format!("junk \"token\": \"{token}\" junk")).unwrap();
        assert!(load_settings(&path).is_err());
        let replaced = settings_for_setup(&path, || Ok("b".repeat(32))).expect("setup defaults");
        assert_eq!(replaced.port, DEFAULT_PORT);
        assert_eq!(replaced.token, "b".repeat(32));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn legacy_toggle_defaults_on() {
        let path = std::env::temp_dir().join(format!(
            "mss-legacy-settings-{}-{}.json",
            std::process::id(),
            now_ms()
        ));
        let raw = format!(r#"{{"token":"{}"}}"#, "a".repeat(64));
        fs::write(&path, raw).expect("legacy settings should be written");
        let loaded = load_settings(&path).expect("legacy settings should load");
        assert!(loaded.enabled);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn toggle_disables_and_persists() {
        let base = std::env::temp_dir().join(format!(
            "mss-enabled-toggle-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let settings = test_settings();
        let mut state = build_state(base.clone(), settings);
        let denied = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: 4, creation_time: 100 }, denied);
        update_config(&mut state, r#"{"enabled":false}"#)
            .expect("plugin should disable");
        assert!(
            matches!(
                state.pending_actions.as_slice(),
                [(episode::Action::ReleaseAll, _)]
            ),
            "disable queues a release retry for the failed record: {:?}",
            state.pending_actions
        );
        assert!(state.active_caps.contains_key(&episode::ProcessId { pid: 4, creation_time: 100 }));
        update_config(&mut state, r#"{"enabled":false}"#)
            .expect("already disabled stays disabled");
        assert_eq!(state.pending_actions.len(), 1);
        assert!(!state.settings.enabled);
        assert!(public_config(&state.settings).contains("\"enabled\":false"));
        let persisted =
            load_settings(&state.settings_path).expect("disabled setting should persist");
        assert!(!persisted.enabled);
        assert!(set_manual_cap(&mut state, r#"{"role":"Renderer","capMB":40}"#).is_err());
        assert!(clear_manual_cap(&mut state, r#"{"role":"Renderer"}"#).is_err());
        assert!(state.settings.manual_role_caps.is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn settings_manual_round_trip() {
        let path = std::env::temp_dir().join(format!(
            "mss-settings-{}-{}.json",
            std::process::id(),
            now_ms()
        ));
        let mut settings = test_settings();
        settings.enabled = false;
        settings.manual_role_caps.insert((ProcessRole::Renderer, None), 52);
        write_settings(&path, &settings).expect("settings should be written");
        let loaded = load_settings(&path).expect("settings should load");
        assert_eq!(loaded.manual_role_caps.get(&(ProcessRole::Renderer, None)), Some(&52));
        assert!(!loaded.enabled);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn sampler_derives_rates() {
        let mut state = build_state(std::env::temp_dir().join("mss-sampler-test"), test_settings());
        state.root_pid = Some(episode::ProcessId { pid: 10, creation_time: 5 });
        let row = |cpu_time_ms, page_fault_count| {
            let mut row = scanned(10, Some("spotify.exe"));
            row.info.id.creation_time = 5;
            row.metrics = Some(memleash::ProcessMetrics {
                working_set_mb: 20.0,
                private_working_set_mb: None,
                private_mb: None,
                page_fault_count,
                cpu_time_ms,
            });
            row
        };
        accept_snapshot(&mut state, vec![row(0.0, 100)], 10_000);
        accept_snapshot(&mut state, vec![row(1_000.0, 130)], 12_000);
        let sample = state.samples[&episode::ProcessId { pid: 10, creation_time: 5 }];
        assert_eq!((sample.cpu_percent, sample.page_faults_delta, sample.page_faults_per_sec), (Some(50.0), Some(30), Some(15.0)));
        let payload = status_payload(&state);
        assert!(payload.contains("\"pageFaultsPerSec\":15.000"), "{payload}");
        assert!(!payload.contains("demandP95MB") && !payload.contains("adaptive"), "{payload}");
        state.samples.insert(episode::ProcessId { pid: 99, creation_time: 1 }, Sample::default());
        accept_snapshot(&mut state, vec![row(1_000.0, 130)], 12_000);
        assert_eq!(state.samples.len(), 1, "stale samples are retained out");
        let me = memleash::ProcessId::from_pid(std::process::id()).expect("current ProcessId");
        let mut live = scanned(me.pid, Some("spotify.exe"));
        live.info.id = me;
        state.processes = vec![live];
        state.root_pid = Some(episode_id(me));
        let now = now_ms();
        state.last_status_request_ms = now;
        monitor_pass(&mut state, now);
        assert!(state.processes[0].metrics.is_some(), "inspect fills metrics");
        state.last_status_request_ms = now + 2_000;
        monitor_pass(&mut state, now + 2_000);
        assert_eq!(state.measurements.sample_interval_ms, Some(2_000));
        assert!(state.measurements.page_fault_delta.is_some());
        let mut dead = scanned(u32::MAX - 3, Some("spotify.exe"));
        dead.info.id.creation_time = 5;
        dead.metrics = Some(memleash::ProcessMetrics { working_set_mb: 20.0, private_working_set_mb: Some(12.0), private_mb: None, page_fault_count: 7, cpu_time_ms: 1.0 });
        state.samples.insert(episode::ProcessId { pid: u32::MAX - 3, creation_time: 5 }, Sample { cpu_percent: Some(9.0), page_faults_delta: Some(3), page_faults_per_sec: Some(1.5), ..Sample::default() });
        state.processes = vec![dead];
        state.root_pid = Some(episode::ProcessId { pid: u32::MAX - 3, creation_time: 100 });
        state.last_status_request_ms = now + 4_000;
        monitor_pass(&mut state, now + 4_000);
        assert!(state.processes[0].metrics.is_none(), "inspect error clears metrics");
        let sample = state.samples[&episode::ProcessId { pid: u32::MAX - 3, creation_time: 5 }];
        assert_eq!((sample.cpu_percent, sample.page_faults_delta, sample.page_faults_per_sec), (None, None, None));
        assert_eq!(
            (state.measurements.page_fault_delta, state.measurements.page_faults_per_second, state.measurements.sample_interval_ms),
            (None, None, None),
            "aggregate clears without measurement"
        );
    }
    #[test]
    fn pressure_scale() {
        let base = std::env::temp_dir().join(format!("mss-pressure-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        for (pressure, label) in [
            (MemoryPressure::Scarce, "scarce"),
            (MemoryPressure::Normal, "normal"),
            (MemoryPressure::Plentiful, "plentiful"),
        ] {
            state.current_pressure = pressure;
            let payload = status_payload(&state);
            assert!(
                payload.contains(&format!("\"pressureLevel\":\"{label}\"")),
                "{pressure:?} must read {label}: {payload}"
            );
        }
        state.current_pressure = MemoryPressure::Plentiful;
        let _ = maybe_episode_optimize(&mut state, 10_000, MemoryPressure::Scarce);
        assert_eq!(state.current_pressure, MemoryPressure::Scarce);
        for (availability, pressure) in [
            (memleash::MemoryAvailability::Low, MemoryPressure::Scarce),
            (memleash::MemoryAvailability::Normal, MemoryPressure::Normal),
            (memleash::MemoryAvailability::High, MemoryPressure::Plentiful),
        ] {
            assert_eq!(pressure_of(availability), pressure);
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn descendants_stay_inside_the_root_tree() {
        let base = std::env::temp_dir().join(format!("mss-tree-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let row = |pid, ppid, cmd| {
            let mut row = scanned(pid, Some(cmd));
            row.info.parent_pid = ppid;
            row
        };
        state.processes = vec![
            row(1, 0, "spotify.exe"),
            row(2, 1, "spotify.exe --type=renderer"),
            row(3, 2, "spotify.exe --type=utility"),
            row(10, 0, "spotify.exe"),
            row(11, 10, "spotify.exe --type=renderer"),
            row(12, 99, "spotify.exe --type=utility"),
        ];
        // Orphan of a previous root incarnation and its later child stay out.
        let mut orphan = row(4, 1, "spotify.exe --type=renderer");
        orphan.info.id.creation_time = 50;
        let mut orphan_child = row(5, 4, "spotify.exe --type=utility");
        orphan_child.info.id.creation_time = 150;
        state.processes.push(orphan);
        state.processes.push(orphan_child);
        // Orphan of a reused intermediate pid stays out too.
        state.processes[1].info.id.creation_time = 200;
        state.processes[2].info.id.creation_time = 250;
        let mut mid_orphan = row(6, 2, "spotify.exe --type=utility");
        mid_orphan.info.id.creation_time = 150;
        state.processes.push(mid_orphan);
        state.root_pid = Some(episode::ProcessId { pid: 1, creation_time: 100 });
        let targets: Vec<(u32, ProcessRole)> =
            descendants(&state).iter().map(|(p, role)| (p.info.id.pid, *role)).collect();
        assert_eq!(
            targets,
            vec![
                (1, ProcessRole::Main),
                (2, ProcessRole::Renderer),
                (3, ProcessRole::Utility)
            ]
        );
        state.root_pid = Some(episode::ProcessId { pid: 10, creation_time: 100 });
        let targets: Vec<u32> = descendants(&state).iter().map(|(p, _)| p.info.id.pid).collect();
        assert_eq!(targets, vec![10, 11]);
        state.root_pid = None;
        assert!(descendants(&state).is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn manual_api_rejects_and_rolls_back() {
        let base = std::env::temp_dir().join(format!("mss-manual-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        for body in [
            r#"{"role":"Renderer:#7","capMB":40}"#,
            r#"{"identity":"Renderer:#7","capMB":40}"#,
            r#"{"role":"Browser","capMB":40}"#,
            r#"{"role":"Renderer","capMB":3}"#,
            r#"{"role":"Renderer","capMB":257}"#,
        ] {
            assert!(set_manual_cap(&mut state, body).is_err(), "{body} must be rejected");
        }
        assert!(state.settings.manual_role_caps.is_empty());
        assert!(!state.settings_path.exists(), "rejection writes nothing");

        for cap_mb in [MIN_CAP_MB, 256] {
            set_manual_cap(&mut state, &format!(r#"{{"role":"Renderer","capMB":{cap_mb}}}"#))
                .expect("boundary value");
            let persisted = load_settings(&state.settings_path).expect("persisted");
            assert_eq!(persisted.manual_role_caps.get(&(ProcessRole::Renderer, None)), Some(&cap_mb));
        }

        let _ = fs::remove_dir_all(base);
    }

    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn manual_clear_noop_unset() {
        let base = std::env::temp_dir().join(format!("mss-manual-rollback-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        set_manual_cap(&mut state, &format!(r#"{{"role":"Renderer","capMB":{MAX_CAP_MB}}}"#))
            .expect("boundary value");
        let blocker = base.join("blocker");
        fs::write(&blocker, "file").expect("blocker file");
        let good_path = state.settings_path.clone();
        state.settings_path = blocker.join("settings.json");
        assert!(set_manual_cap(&mut state, r#"{"role":"Renderer","capMB":40}"#).is_err());
        assert_eq!(state.settings.manual_role_caps.get(&(ProcessRole::Renderer, None)), Some(&MAX_CAP_MB));
        assert!(set_manual_cap(&mut state, r#"{"role":"GPU","capMB":40}"#).is_err());
        assert!(!state.settings.manual_role_caps.contains_key(&(ProcessRole::Gpu, None)));
        state.settings_path = good_path;

        let before = fs::read_to_string(&state.settings_path).expect("settings file");
        clear_manual_cap(&mut state, r#"{"role":"GPU"}"#).expect("clearing an unset role");
        assert_eq!(fs::read_to_string(&state.settings_path).unwrap(), before);
        state.settings_path = blocker.join("settings.json");
        assert!(clear_manual_cap(&mut state, r#"{"role":"Renderer"}"#).is_err());
        assert_eq!(state.settings.manual_role_caps.get(&(ProcessRole::Renderer, None)), Some(&MAX_CAP_MB));
        state.settings_path = base.join("settings.json");
        clear_manual_cap(&mut state, r#"{"role":"Renderer"}"#).expect("clearing a set role");
        assert!(state.settings.manual_role_caps.is_empty());
        let persisted = load_settings(&state.settings_path).expect("persisted");
        assert!(persisted.manual_role_caps.is_empty());

        state.settings.manual_role_caps.insert((ProcessRole::Renderer, None), 40);
        state.settings.enabled = false;
        assert!(set_manual_cap(&mut state, r#"{"role":"Renderer","capMB":52}"#).is_err());
        assert!(clear_manual_cap(&mut state, r#"{"role":"Renderer"}"#).is_err());
        assert_eq!(state.settings.manual_role_caps.get(&(ProcessRole::Renderer, None)), Some(&40));
        let _ = fs::remove_dir_all(base);
    }
    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn manual_actions_dispatch() {
        let base = std::env::temp_dir().join(format!("mss-dispatch-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let (status, _, _) = api_action(
            &mut state,
            r#"{"action":"setManualCap","role":"Renderer","capMB":40}"#,
        );
        assert_eq!(status, 200);
        assert_eq!(state.settings.manual_role_caps.get(&(ProcessRole::Renderer, None)), Some(&40));
        let persisted = load_settings(&state.settings_path).expect("set should persist");
        assert_eq!(persisted.manual_role_caps.get(&(ProcessRole::Renderer, None)), Some(&40));
        let (status, _, _) = api_action(
            &mut state,
            r#"{"action":"clearManualCap","role":"Renderer"}"#,
        );
        assert_eq!(status, 200);
        assert!(state.settings.manual_role_caps.is_empty());
        let persisted = load_settings(&state.settings_path).expect("clear should persist");
        assert!(persisted.manual_role_caps.is_empty());
        for body in [
            r#"{"action":"setManualCap","role":"Renderer:#7","capMB":40}"#,
            r#"{"action":"setManualCap","role":"Renderer","capMB":257}"#,
            r#"{"action":"clearManualCap","role":"Browser"}"#,
        ] {
            let (status, _, payload) = api_action(&mut state, body);
            assert_eq!(status, 400, "{body}");
            assert!(payload.contains(r#""ok":false"#), "{body}: {payload}");
            assert!(payload.contains(r#""error":"#), "{body}: {payload}");
        }
        assert!(state.settings.manual_role_caps.is_empty());
        let _ = fs::remove_dir_all(base);
    }
    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn config_clamps_and_writes_first() {
        let base = std::env::temp_dir().join(format!("mss-clamps-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        update_config(&mut state, r#"{"hiddenDelaySeconds":0,"refreshIntervalMs":0}"#)
            .expect("low values clamp");
        assert_eq!(state.settings.hidden_delay_seconds, 0.5);
        assert_eq!(state.settings.refresh_interval_ms, 250);
        let persisted = load_settings(&state.settings_path).expect("persisted");
        assert_eq!(persisted.hidden_delay_seconds, 0.5);
        assert_eq!(persisted.refresh_interval_ms, 250);
        update_config(&mut state, r#"{"hiddenDelaySeconds":3600,"refreshIntervalMs":60000}"#)
            .expect("high values clamp");
        assert_eq!(state.settings.hidden_delay_seconds, 60.0);
        assert_eq!(state.settings.refresh_interval_ms, 10_000);
        let blocker = base.join("blocker");
        fs::write(&blocker, "file").expect("blocker file");
        state.settings_path = blocker.join("settings.json");
        assert!(update_config(&mut state, r#"{"hiddenDelaySeconds":5,"refreshIntervalMs":1000}"#).is_err());
        assert_eq!(state.settings.hidden_delay_seconds, 60.0);
        assert_eq!(state.settings.refresh_interval_ms, 10_000);
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn window_report_needs_focus_visible() {
        let base = std::env::temp_dir().join(format!("mss-window-report-assembly-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        for (body, expected) in [
            (r#"{"focused":true,"visible":true}"#, true),
            (r#"{"focused":true,"visible":false}"#, false),
            (r#"{"focused":false,"visible":true}"#, false),
            (r#"{"focused":false,"visible":false}"#, false),
            (r#"{"focused":true}"#, false),
            (r#"{"visible":true}"#, false),
            ("{}", false),
        ] {
            apply_window_state(&mut state, body, 123_456);
            assert_eq!(state.client_foreground, expected, "{body}");
            assert_eq!(state.client_state_at_ms, 123_456, "{body} stamps the window report");
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn window_state_mapping_and_empty_snapshot() {
        let base = std::env::temp_dir().join(format!("mss-window-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.root_pid = Some(episode::ProcessId { pid: 1, creation_time: 100 });
        let (window, _) = observe_window_state(&mut state, false);
        state.window_state = window;
        assert_eq!((window, window_state_label(&state)), (episode::WindowState::Unknown, "not-running"));
        assert_eq!(state.root_pid, None);
        state.processes = vec![
            scanned(u32::MAX - 3, Some("spotify.exe")),
            scanned(u32::MAX - 7, Some("spotify.exe --type=utility")),
        ];
        let (window, _) = observe_window_state(&mut state, false);
        state.window_state = window;
        assert_eq!((window, window_state_label(&state)), (episode::WindowState::Unknown, "window-not-found"));
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn monitor_cycle_wiring() {
        let base = std::env::temp_dir().join(format!("mss-cycle-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        apply_snapshot_result(&mut state, Err("scan refused".to_string()));
        apply_snapshot_result(&mut state, Err("scan refused".to_string()));
        assert!(!state.snapshot_ok);
        assert_eq!(state.last_error, "Could not list Spotify's processes: scan refused");
        apply_snapshot_result(
            &mut state,
            Ok((
                vec![
                    scanned(u32::MAX - 3, Some("spotify.exe")),
                    scanned(u32::MAX - 7, Some("spotify.exe --type=renderer")),
                ],
                10_000,
            )),
        );
        assert!(state.snapshot_ok);
        assert!(state.last_error.is_empty());
        assert!(!monitor_pass(&mut state, 10_000));
        assert_eq!(state.window_state, episode::WindowState::Unknown);
        assert_eq!(window_state_label(&state), "window-not-found");
        assert_eq!(state.last_memory_sample_at_ms, 10_000);
        state.shutdown_requested = true;
        assert!(monitor_pass(&mut state, 10_500));
        assert_eq!(state.last_memory_sample_at_ms, 10_000, "refresh is not due yet");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn recovery_queues_failures() {
        let base = std::env::temp_dir().join(format!("mss-recovery-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        startup_recovery(&mut state, 1_000);
        assert!(state.pending_actions.is_empty());
        let denied = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: 4, creation_time: 100 }, denied);
        startup_recovery(&mut state, 2_000);
        assert_eq!(
            state.pending_actions,
            vec![(episode::Action::ReleaseAll, 2_000 + ACTION_RETRY_DELAY_MS)]
        );
        state.pending_actions.clear();
        state.active_caps.clear();
        let gone = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: u32::MAX - 3, creation_time: 100 }, gone);
        startup_recovery(&mut state, 3_000);
        assert!(state.pending_actions.is_empty());
        assert!(state.active_caps.is_empty());

        let denied = BackupRecord::new(16, false);
        state.active_caps.insert(episode::ProcessId { pid: 4, creation_time: 100 }, denied);
        shutdown_recovery(&mut state);
        assert!(state.active_caps.contains_key(&episode::ProcessId { pid: 4, creation_time: 100 }));
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn window_report_reconciles_immediately() {
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };

        let base = std::env::temp_dir().join(format!("mss-window-report-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(32));
        apply_window_state(&mut state, r#"{"focused":true,"visible":true}"#, now_ms());
        assert_eq!(state.policy.desired_cap(renderer_id), None);
        assert!(state.active_caps.is_empty(), "release landed in the handler");
        let _ = fs::remove_dir_all(&base);

    }

    #[test]
    fn config_handler_reconciles_immediately() {
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        let base = std::env::temp_dir().join(format!("mss-config-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        update_config(&mut state, r#"{"optimizeWhenMinimized":false}"#)
            .expect("trigger change saves");
        assert_eq!(state.policy.desired_cap(renderer_id), None);
        assert!(state.active_caps.is_empty(), "release landed in the handler");
        let _ = fs::remove_dir_all(&base);

    }

    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn manual_handler_reconciles_immediately() {
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        let base = std::env::temp_dir().join(format!("mss-manual-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        let (status, _, payload) = api_action(
            &mut state,
            r#"{"action":"setManualCap","role":"Renderer","capMB":40}"#,
        );
        assert_eq!(status, 200);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(40));
        assert!(
            payload.contains(r#""capped":true"#)
                && payload.contains(r#""roleManualCapMB":40"#)
                && payload.contains(r#""limitMB":32"#),
            "response carries the capped target: {payload}"
        );
        assert!(
            state.pending_actions.iter().any(|(action, _)| {
                *action == episode::Action::Cap { id: renderer_id, cap_mb: 40 }
            }),
            "refused pin queued its retry: {:?}",
            state.pending_actions
        );
        let _ = fs::remove_dir_all(&base);

    }

    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn clear_handler_reconciles_immediately() {
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        let base = std::env::temp_dir().join(format!("mss-clear-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        state
            .settings
            .manual_role_caps
            .insert((ProcessRole::Renderer, None), 40);
        state.snapshot_captured_at_ms = now_ms();
        let now = state.snapshot_captured_at_ms;
        let _ = maybe_episode_optimize(&mut state, now, MemoryPressure::Normal);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(40));
        let (status, _, payload) = api_action(
            &mut state,
            r#"{"action":"clearManualCap","role":"Renderer"}"#,
        );
        assert_eq!(status, 200);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(32));
        assert!(
            payload.contains(r#""capped":true"#)
                && payload.contains(r#""roleManualCapMB":null"#),
            "response carries the automatic cap: {payload}"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn tag_cap_api_and_round_trip() {
        let base = std::env::temp_dir().join(format!("mss-tag-api-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        state.processes[1].sub_label = Some("#7".to_owned());
        let (status, _, payload) = api_action(&mut state, r##"{"action":"setManualCap","role":"Renderer","tag":"#7","capMB":80}"##);
        assert_eq!(status, 200);
        assert_eq!(
            state.policy.desired_cap(episode::ProcessId { pid: 2, creation_time: 100 }),
            Some(80),
            "tag reaches the episode policy"
        );
        assert!(payload.contains(r#""tagManualCapMB":80"#), "{payload}");
        assert_eq!(state.settings.manual_role_caps.get(&(ProcessRole::Renderer, Some("#7".to_owned()))), Some(&80));
        assert!(!state.settings.manual_role_caps.contains_key(&(ProcessRole::Renderer, None)));
        let loaded = load_settings(&state.settings_path).expect("reload");
        assert_eq!(loaded.manual_role_caps.get(&(ProcessRole::Renderer, Some("#7".to_owned()))), Some(&80));
        // Malformed tag must not widen to the role scope.
        let (status, _, _) = api_action(&mut state, r#"{"action":"setManualCap","role":"Renderer","tag":123,"capMB":40}"#);
        assert_eq!(status, 400);
        assert!(!state.settings.manual_role_caps.contains_key(&(ProcessRole::Renderer, None)));
        for tag in ["", "a:b", "has space", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"] {
            let body = format!(
                r#"{{"action":"setManualCap","role":"Renderer","tag":"{tag}","capMB":40}}"#
            );
            let (status, _, _) = api_action(&mut state, &body);
            assert_eq!(status, 400, "invalid tag {tag:?}");
        }
        for body in [
            r#"{"action":"trimRole","role":"Main","role":"Renderer"}"#,
            r#"{"action":"trimProcess","pid":2,"pid":3,"creation":"100"}"#,
            r#"{"action":"trimRole","identity":"Renderer"}"#,
            r##"{"action":"trimRole","role":"Renderer","tag":"#7"}"##,
            r#"{"action":"setManualCap","role":"Renderer","capMB":40,"pid":2}"#,
            r##"{"action":"setManualCap","role":"Renderer","capMB":40,"x":{"tag":"#7"}}"##,
            r#"[{"action":"shutdown"}]"#,
            r#"{"action":"shutdown"}junk"#,
            r##"{"action":"setManualCap","role":"Renderer","ta\g":"#7","capMB":4}"##,
            r##"{"action":"setManualCap","role":"Renderer","capMB":4,"tag":"#7","tag":"#8"}"##,
            r#"{"action":"setManualCap","role":"Renderer","role":"Main","capMB":4}"#,
            r##"{"action":"setManualCap","role":"Renderer","tag":"#8","\u0074ag":"#7","capMB":4}"##,
            r#"{"action":"setManualCap","identity":"Renderer","identity":"Main","capMB":4}"#,
            r#"{"action":"setManualCap","role":"Renderer","identity":"Main","capMB":4}"#,
        ] {
            let (status, _, payload) = api_action(&mut state, body);
            assert_eq!(status, 400, "{body}");
            assert!(payload.contains("Invalid request."), "{body}: {payload}");
        }
        assert!(!state.settings.manual_role_caps.contains_key(&(ProcessRole::Renderer, None)));
        let (status, _, _) = api_action(&mut state, r##"{"action":"clearManualCap","role":"Renderer","tag":"#7"}"##);
        assert_eq!(status, 200);
        assert!(state.settings.manual_role_caps.is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn trim_manual_refusals() {
        let base = std::env::temp_dir().join(format!("mss-trim-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        let caps_before = state.active_caps.len();
        // Reused pid: same pid, different creation.
        let refused = trim_manual(&mut state, TrimTarget::Process(episode::ProcessId { pid: 2, creation_time: 999 }));
        assert!(refused.unwrap_err().contains("no longer running"));
        // Stale snapshot.
        state.snapshot_captured_at_ms = 1;
        let refused = trim_manual(&mut state, TrimTarget::Role(ProcessRole::Renderer));
        assert!(refused.unwrap_err().contains("stale"));
        state.snapshot_captured_at_ms = now_ms();
        // Disabled is the kill switch.
        state.settings.enabled = false;
        let refused = trim_manual(&mut state, TrimTarget::Role(ProcessRole::Renderer));
        assert_eq!(refused.unwrap_err(), "Memory Sentry is off.");
        state.settings.enabled = true;
        state.shutdown_requested = true;
        let refused = trim_manual(&mut state, TrimTarget::Role(ProcessRole::Renderer));
        assert_eq!(refused.unwrap_err(), "Memory Sentry is off.");
        state.shutdown_requested = false;
        state.processes[0].is_main = false;
        let refused = trim_manual(&mut state, TrimTarget::Role(ProcessRole::Renderer));
        assert!(refused.unwrap_err().contains("no longer running"));
        state.processes[0].is_main = true;
        assert_eq!(state.active_caps.len(), caps_before, "trim never applies a cap");
        // Success path: trim this test process as a descendant; no cap appears.
        let me = memleash::ProcessId::from_pid(std::process::id()).expect("current ProcessId");
        let mut own = scanned(me.pid, Some("spotify.exe --type=renderer"));
        own.info.id = me;
        own.info.parent_pid = 1;
        state.processes.push(own);
        state.snapshot_captured_at_ms = now_ms();
        // Observable effect: touched pages leave the working set.
        let mut blob = vec![0u8; 64 * 1024 * 1024];
        for page in blob.chunks_mut(4096) { page[0] = 1; }
        let before = memleash::inspect(me).expect("inspect").working_set_mb;
        assert!(trim_manual(&mut state, TrimTarget::Process(episode_id(me))).is_ok());
        let after = memleash::inspect(me).expect("inspect").working_set_mb;
        assert!(after < before - 16.0, "trim lowered resident pages: {before} -> {after}");
        assert_eq!(blob[0], 1);
        assert_eq!(state.active_caps.len(), caps_before, "trim never applies a cap");
        // Role trim reaches the same descendant (fake renderer removed first).
        state.processes.retain(|p| p.info.id.pid != 2);
        state.snapshot_captured_at_ms = now_ms();
        assert!(trim_manual(&mut state, TrimTarget::Role(ProcessRole::Renderer)).is_ok());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ambiguous_post_guard_covers_config() {
        use std::io::{Read, Write};
        let base = std::env::temp_dir().join(format!("mss-http-{}-{}", std::process::id(), now_ms()));
        let state = build_state(base.clone(), test_settings());
        let port = state.settings.port;
        let shared = Arc::new(Mutex::new(state));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            handle_http_request(stream, shared);
        });
        let body = r#"{"enabled":true,"enabled":false}"#;
        let mut client = std::net::TcpStream::connect(addr).expect("connect");
        write!(
            client,
            "POST /api/config HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://xpui.app.spotify.com\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{body}",
            "a".repeat(64),
            body.len()
        )
        .expect("write");
        let mut response = String::new();
        client.read_to_string(&mut response).expect("read");
        server.join().expect("server");
        assert!(response.contains("400"), "{response}");
        assert!(response.contains("Invalid request."), "{response}");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(not(feature = "debug-tools"))]
    #[test]
    fn manual_cap_cardinality() {
        let base = std::env::temp_dir().join(format!("mss-card-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        for i in 0..MAX_MANUAL_CAPS {
            state.settings.manual_role_caps.insert(
                (ProcessRole::Renderer, Some(format!("#{i}"))),
                40,
            );
        }
        let (status, _, _) = api_action(&mut state, r##"{"action":"setManualCap","role":"Renderer","tag":"#new","capMB":40}"##);
        assert_eq!(status, 400, "65th new key rejected");
        let (status, _, _) = api_action(&mut state, r##"{"action":"setManualCap","role":"Renderer","tag":"#0","capMB":41}"##);
        assert_eq!(status, 200, "editing an existing key still works");
        let many = (0..MAX_MANUAL_CAPS + 5)
            .map(|i| format!("\"Renderer:@#{i}:40\""))
            .collect::<Vec<_>>()
            .join(",");
        let parsed = parse_manual_role_caps(&parse_json_object(&format!("{{\"manualRoleCaps\":[{many}]}}")).unwrap());
        assert_eq!(parsed.len(), MAX_MANUAL_CAPS);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn status_payload_shape() {
        let base = std::env::temp_dir().join(format!("mss-status-contract-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        state
            .settings
            .manual_role_caps
            .insert((ProcessRole::Renderer, None), 40);
        let mut utility = scanned(3, Some("spotify.exe --type=utility --utility-sub-type=network.mojom.NetworkService"));
        utility.info.parent_pid = 1;
        state.processes.push(utility);
        let recycled = BackupRecord::new(8, false);
        state.active_caps.insert(episode::ProcessId { pid: 3, creation_time: 999 }, recycled);

        state.processes[1].sub_label = Some("#7".to_owned());
        state.settings.manual_role_caps.insert((ProcessRole::Renderer, Some("#7".to_owned())), 80);
        let payload = status_payload(&state);
        assert!(
            payload.contains(&format!(r#""commit":"{COMMIT}""#))
                && (COMMIT.is_empty()
                    || (COMMIT.len() == 40 && COMMIT.bytes().all(|b| b.is_ascii_hexdigit()))),
            "helper commit: {payload}"
        );
        assert!(
            payload.contains(r##""subLabel":"#7""##)
                && payload.contains(r#""roleManualCapMB":40,"tagManualCapMB":80"#),
            "tag cap in payload: {payload}"
        );
        assert!(
            payload.contains(r#""windowState":"minimized""#)
                && !payload.contains(r#""rootPid""#)
                && !payload.contains(r#""lastAction""#),
            "spotify block: {payload}"
        );
        assert!(
            payload.contains(r#""policy":{"minMB":4,"maxMB":256}"#),
            "policy range: {payload}"
        );
        assert!(payload.contains(r#""role":"Main""#) && payload.contains(r#""capped":true,"manual":false,"limitMB":32,"roleManualCapMB":null,"tagManualCapMB":null,"defaultCapMB":32"#), "main: {payload}");
        assert!(payload.contains(r#""capped":true,"manual":false,"limitMB":32,"roleManualCapMB":40,"tagManualCapMB":80,"defaultCapMB":32"#), "renderer: {payload}");
        assert!(payload.contains(r#""subLabel":"network""#) && payload.contains(r#""capped":false,"manual":false,"limitMB":null,"roleManualCapMB":null,"tagManualCapMB":null,"defaultCapMB":12"#), "network utility: {payload}");
        // An active audio session decides the reported default, not the role.
        state.processes[2].is_audio = true;
        let payload = status_payload(&state);
        assert!(payload.contains(r#""role":"Utility""#) && payload.contains(r#""defaultCapMB":46"#), "audio utility: {payload}");
        // Instantaneous scarcity alone does not move the reported default:
        // the running episode locked the normal level.
        state.current_pressure = MemoryPressure::Scarce;
        let payload = status_payload(&state);
        assert!(payload.contains(r#""defaultCapMB":46"#), "locked normal audio utility: {payload}");
        // Once an observation escalates the episode to scarce, the reported
        // default stays at the scarce floor after pressure recovers.
        state.snapshot_captured_at_ms = now_ms();
        let _ = maybe_episode_optimize(&mut state, now_ms(), MemoryPressure::Scarce);
        state.current_pressure = MemoryPressure::Normal;
        let payload = status_payload(&state);
        assert!(payload.contains(r#""defaultCapMB":36"#), "scarce audio utility: {payload}");
        state.processes[2].is_audio = false;
        let payload = status_payload(&state);
        assert!(payload.contains(r#""subLabel":"network""#) && payload.contains(r#""defaultCapMB":4"#), "scarce network utility: {payload}");
        assert!(payload.contains(r#""privateWorkingSet":false"#) && payload.contains(r#""privateWorkingSetMB":null"#) && !payload.contains(r#""errorCode""#) && !payload.contains(r#""identity""#), "unmeasured: {payload}");
        // Mixed measurement: overall unavailable, measured target keeps its value.
        state.processes[0].metrics = Some(memleash::ProcessMetrics { working_set_mb: 20.0, private_working_set_mb: Some(12.0), private_mb: None, page_fault_count: 7, cpu_time_ms: 1.0 });
        let payload = status_payload(&state);
        assert!(payload.contains(r#""privateWorkingSet":false"#) && payload.contains(r#""privateWorkingSetMB":12.000"#) && payload.contains(r#""privateWorkingSetMB":null"#), "mixed: {payload}");
        for process in &mut state.processes {
            process.metrics = Some(memleash::ProcessMetrics { working_set_mb: 20.0, private_working_set_mb: Some(12.0), private_mb: None, page_fault_count: 7, cpu_time_ms: 1.0 });
        }
        state.measurements.page_fault_delta = Some(9);
        state.measurements.page_faults_per_second = Some(4.5);
        state.measurements.sample_interval_ms = Some(2_000);
        let payload = status_payload(&state);
        assert!(payload.contains(r#""privateWorkingSet":true"#) && payload.contains(r#""privateWorkingSetMB":12.000"#), "measured: {payload}");
        assert!(payload.contains(r#""pageFaultsPerSecond":4.500"#) && !payload.contains(r#""pageFaultDelta""#), "measurements: {payload}");
        let _ = fs::remove_dir_all(base);
    }
}
