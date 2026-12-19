//! Windows server runtime in Rust: episode working-set management, recovery, and a loopback-only API.
//! The UI contract intentionally mirrors the legacy Node.js server so the Custom App stays usable.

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

// Re-export the CLI-time entry points so the `Runtime::` command dispatch in main.rs keeps working
// now that the install/upgrade operations live in the Setup submodule.
pub use Setup::{
    check_supported_os, configure_install, pre_uninstall, restore_limits_command, swap_server,
};

// The persistence helpers are shared by every other module (and the parent itself), so re-export
// them into the `Runtime` namespace where descendants can reach them through `use super::*;`.
pub(crate) use Store::*;

// The loopback API is invoked from the monitor loop (start_api) and the launcher (request_status),
// so its entry points are shared back into the `Runtime` namespace.
pub(crate) use Api::*;

// The monitor loop and its helpers are driven from here and from the API handlers, so re-export
// them into the `Runtime` namespace as well.
pub(crate) use Monitor::*;

// Single source of truth is server/Cargo.toml: this mirrors it at compile time so a release bump
// only touches one place (the const previously hardcodes rc.9 by hand and drifted from --version).
const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_PORT: u16 = 38472;
const DEFAULT_HIDDEN_DELAY_SECONDS: f64 = 2.0;
const DEFAULT_REFRESH_INTERVAL_MS: u64 = 700;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 32 * 1024;
const SNAPSHOT_INTERVAL_MS: u64 = 2500;
const SNAPSHOT_STALE_MS: u64 = 6500;
const MEMORY_SAMPLE_INTERVAL_MS: u64 = 2000;
// "Watched" boost: while the dashboard is actively polling /api/status (the Memory Sentry screen is
// open and visible), sample per-process memory far more often and refresh the process list a bit
// sooner so the numbers feel live. When polling stops (tab hidden or closed) the loop falls back to
// the economical cadences above. The status handler stamps last_status_request_ms on every read; a
// read within WATCH_STALE_MS counts as "watched". Both signals are in-process Win32 calls now, so the
// boosted cadences cost microseconds per pass and never spawn a helper process.
const WATCH_STALE_MS: u64 = 2500;
const WATCH_SNAPSHOT_MS: u64 = 1300;
const FOCUS_POLL_INTERVAL_MS: u64 = 100;
// The dashboard (Spotify's Electron renderer) can assert, far more reliably than the server's Win32
// window enumeration, that the user is actually looking at a focused, on-screen Spotify: it fires
// window focus/blur and document visibilitychange the instant focus returns, even after a transient
// enumeration gap that leaves window_state "unknown" (the bug that strands a capped process in the
// foreground). A client beacon is trusted only while fresh; focus/visibility updates it on every
// change, so it stays current while the renderer is alive and simply ages out when Spotify is closed,
// crashes or the page is fully throttled - at which point the server falls back to its own detection.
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
    /// Manual limit per role label, never per process identity. Identity
    /// pins from older settings files are dropped on load.
    manual_role_caps: BTreeMap<String, u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct BackupRecord {
    pid: u32,
    creation: u64,
    role: String,
    applied_maximum_mb: Option<u32>,
    applied_at: String,
    manual: bool,
}

impl BackupRecord {
    fn new(pid: u32, creation: u64, role: ProcessRole, manual: bool) -> Self {
        Self {
            pid,
            creation,
            role: role.label().to_string(),
            applied_maximum_mb: None,
            applied_at: iso_now(),
            manual,
        }
    }

    fn record_applied_cap(&mut self, role: ProcessRole, cap_mb: u32, manual: bool) {
        self.role = role.label().to_string();
        self.applied_maximum_mb = Some(cap_mb);
        self.applied_at = iso_now();
        self.manual = manual;
    }
}

pub(crate) fn process_id(pid: u32, creation: u64) -> memleash::ProcessId {
    memleash::ProcessId { pid, creation_time: creation }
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

/// Release a capped process back to the Windows default soft working-set limits.
/// A process that already exited (or whose PID was reused) is not an error: there
/// is nothing left to release, and the new process must not be touched.
pub(crate) fn release_record(record: &BackupRecord) -> Result<ReleaseOutcome, ReleaseError> {
    match memleash::release(process_id(record.pid, record.creation)) {
        Ok(()) => Ok(ReleaseOutcome::Released),
        Err(memleash::Error::ProcessGone { .. }) => Ok(ReleaseOutcome::ProcessGone),
        Err(memleash::Error::PidReused { .. }) => Ok(ReleaseOutcome::PidReused),
        Err(error) => Err(ReleaseError {
            access_denied: error.is_access_denied(),
            message: format!("Could not release PID {}: {error}", record.pid),
        }),
    }
}

#[derive(Clone, Debug)]
struct Event {
    time: String,
    level: String,
    message: String,
}

#[derive(Clone, Debug)]
struct LastAction {
    time: String,
    reason: String,
    applied: usize,
    failures: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct Telemetry {
    last_restore_duration_ms: Option<f64>,
    last_restore_at: Option<String>,
    last_restore_restored: u32,
    last_restore_failures: u32,
    page_fault_delta: Option<u64>,
    page_faults_per_second: Option<f64>,
    sample_interval_ms: Option<u64>,
}

pub(crate) struct AppState {
    settings_path: PathBuf,
    backup_path: PathBuf,
    log_path: PathBuf,
    settings: Settings,
    started_at: String,
    snapshot: windows::Snapshot,
    snapshot_ok: bool,
    root_pid: Option<u32>,
    window_title: String,
    window_state: episode::WindowState,
    /// API/log label for `window_state`; the string lives only at that edge.
    window_state_label: &'static str,
    window_state_reason: String,
    hidden_since_ms: u64,
    // Last focus/visibility beacon from the dashboard renderer: whether it reported Spotify focused AND
    // on-screen, and when. Drives a foreground restore that outranks a transiently-unknown Win32
    // window_state. See CLIENT_STATE_FRESH_MS.
    client_foreground: bool,
    client_state_at_ms: u64,
    last_memory_sample_at_ms: u64,
    last_status_request_ms: u64,
    active_caps: BTreeMap<u32, BackupRecord>,
    /// The pure episode policy, fed one observation per monitor pass.
    policy: episode::Policy,
    /// Actions whose execution failed, with their next retry time. The
    /// policy never re-emits, so retrying is the caller's job; a queued
    /// trim/cap only runs while its trigger still holds.
    pending_actions: Vec<(episode::Action, u64)>,
    page_fault_baselines: BTreeMap<(u32, u64), (u64, u64)>,
    cpu_baselines: BTreeMap<(u32, u64), (u64, u64)>,
    telemetry: Telemetry,
    recent_events: VecDeque<Event>,
    last_error: String,
    last_action: Option<LastAction>,
    shutdown_requested: bool,
    current_pressure: MemoryPressure,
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

/// Data directory (settings, backup, pid, logs), separate from the program directory.
fn data_dir() -> Result<PathBuf, String> {
    Ok(appdata_root()?.join("MemorySentryForSpicetify"))
}

/// Program directory (the executable and its bundled docs) used by the MSI install. The MSI
/// removes the previous product on upgrade, so the program lives in its own stable folder under
/// Programs, separate from the user data directory.
fn program_dir() -> Result<PathBuf, String> {
    Ok(appdata_root()?.join("Programs").join("MemorySentryForSpicetify"))
}

/// The factory default for every Settings field except the token, shared by the fresh-install
/// path and the test fixtures. Committing one field addition here reaches both instead of
/// drifting through ten hand-written struct literals. The token is deliberately empty: the
/// installer fills it with a per-install random one, tests fill it with a fixture.
fn default_settings() -> Settings {
    Settings {
        port: DEFAULT_PORT,
        token: String::new(),
        enabled: true,
        hidden_delay_seconds: DEFAULT_HIDDEN_DELAY_SECONDS,
        refresh_interval_ms: DEFAULT_REFRESH_INTERVAL_MS,
        optimize_when_background: true,
        optimize_when_minimized: true,
        optimize_when_hidden: true,
        manual_role_caps: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;

    use super::*;

    fn test_settings() -> Settings {
        Settings { token: "a".repeat(64), ..default_settings() }
    }

    fn scanned(pid: u32, cmd: Option<&str>) -> memleash::ScannedProcess {
        // The fixture's principal process is its tree root, as in a scan.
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

    fn process_row(pid: u32, cmd: &str) -> windows::ProcessRow {
        row_from_scanned(scanned(pid, Some(cmd)))
    }

    /// A minimized episode already capped at the role floors, with the
    /// recovery records a landed cap would have written. The snapshot is
    /// stamped fresh so production handlers (which read the real clock
    /// and pressure) reconcile against it immediately.
    fn capped_episode_state(base: &std::path::Path) -> AppState {
        let mut state = build_state(base.to_path_buf(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.window_state_label = "minimized";
        state.root_pid = Some(1);
        let mut main = process_row(1, "spotify.exe");
        main.ppid = 0;
        let mut renderer = process_row(2, "spotify.exe --type=renderer");
        renderer.ppid = 1;
        state.snapshot.processes = vec![main, renderer];
        state.snapshot_ok = true;
        for now in [10_000, 20_000] {
            state.snapshot.captured_at_ms = now;
            maybe_episode_optimize_with(&mut state, now, MemoryPressure::Normal, |_, _, _| Ok(()));
        }
        for (pid, role) in [(1, ProcessRole::Main), (2, ProcessRole::Renderer)] {
            let mut record = BackupRecord::new(pid, 100, role, false);
            record.record_applied_cap(role, 16, false);
            state.active_caps.insert(pid, record);
        }
        state.snapshot.captured_at_ms = now_ms();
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
    fn unix_seconds_format_matches_the_expected_iso() {
        assert_eq!(iso_from_unix_seconds(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix_seconds(68_214_896), "1972-02-29T12:34:56Z");
        assert_eq!(iso_from_unix_seconds(1_794_060_000), "2026-11-07T14:00:00Z");
        assert_eq!(iso_from_unix_seconds(2_147_483_647), "2038-01-19T03:14:07Z");
    }

    #[test]
    fn foreground_child_process_is_recognized_as_spotify() {
        let spotify_pids = [42, 84, 126];
        assert!(spotify_process_is_foreground(Some(84), spotify_pids));
        assert!(!spotify_process_is_foreground(Some(7), spotify_pids));
        assert!(!spotify_process_is_foreground(None, spotify_pids));
    }

    #[test]
    fn renderer_and_utility_sub_labels_disambiguate_same_role_processes() {
        let renderer_a = process_row(1, "spotify.exe --type=renderer --renderer-client-id=7");
        let renderer_b = process_row(2, "spotify.exe --type=renderer --renderer-client-id=3");
        assert_eq!(renderer_a.sub_label.as_deref(), Some("#7"));
        assert_eq!(renderer_b.sub_label.as_deref(), Some("#3"));
        let utility = process_row(3, "spotify.exe --type=utility --utility-sub-type=network.mojom.NetworkService");
        assert_eq!(utility.sub_label.as_deref(), Some("network"));
        let ext = process_row(4, "spotify.exe --type=renderer --extension-process");
        assert_eq!(ext.sub_label.as_deref(), Some("ext"));
        assert_eq!(ext.identity, "Renderer:ext");
        assert_eq!(process_row(5, "spotify.exe --type=renderer").sub_label, None);
        assert_eq!(renderer_a.identity, "Renderer:#7");
        assert_eq!(utility.identity, "Utility:network");
        // A role from the audio session carries no token sub-label.
        let mut audio = scanned(6, Some("spotify.exe --type=renderer --renderer-client-id=7"));
        audio.role = "Audio".to_string();
        audio.identity = "Audio".to_string();
        audio.sub_label = None;
        let audio = row_from_scanned(audio);
        assert_eq!((audio.identity.as_str(), audio.sub_label.as_deref()), ("Audio", None));
        // Missing metrics derive the row error code; the command line defaults empty.
        let unreadable = row_from_scanned(scanned(7, None));
        assert_eq!(unreadable.error_code, -1);
        assert!(unreadable.cmd.is_empty());
        // Present metrics land on the row field by field.
        let mut measured = scanned(8, Some("spotify.exe --type=renderer"));
        measured.metrics = Some(memleash::ProcessMetrics {
            working_set_mb: 120.5,
            private_working_set_mb: Some(80.25),
            private_mb: Some(200.75),
            page_fault_count: 4242,
            cpu_time_ms: 9000.0,
        });
        let measured = row_from_scanned(measured);
        assert_eq!(measured.working_set_mb, Some(120.5));
        assert_eq!(measured.private_working_set_mb, Some(80.25));
        assert_eq!(measured.private_mb, Some(200.75));
        assert_eq!(measured.cpu_time_ms, 9000.0);
        assert_eq!(measured.page_fault_count, Some(4242));
        assert_eq!(measured.error_code, 0);
    }

    #[test]
    fn scan_guard_rejects_partial_and_broad_discovery_failures() {
        // Complete discovery, including Spotify simply not running, is accepted.
        assert!(adapt_scan(app_snapshot(vec![], 0)).is_ok());
        assert!(adapt_scan(app_snapshot(vec![scanned(1, Some("spotify.exe"))], 0)).is_ok());
        // Any skipped process is partial discovery, even with readable siblings.
        assert!(adapt_scan(app_snapshot(vec![scanned(1, Some("spotify.exe"))], 1)).is_err());
        assert!(adapt_scan(app_snapshot(vec![], 2)).is_err());
        // Every command line unreadable collapses identities to bare roles.
        assert!(adapt_scan(app_snapshot(vec![scanned(1, None), scanned(2, None)], 0)).is_err());
        // Audio sessions unreadable: the audio process would lose its protection.
        let mut no_audio = app_snapshot(vec![scanned(1, Some("spotify.exe"))], 0);
        no_audio.audio_available = false;
        assert!(adapt_scan(no_audio).is_err());
        // One unreadable command line among readable ones stays a degraded row.
        assert!(adapt_scan(app_snapshot(
            vec![scanned(1, Some("spotify.exe")), scanned(2, None)],
            0
        ))
        .is_ok());
    }

    #[test]
    fn roles_follow_the_chromium_command_line_tokens() {
        let role = |cmd: &str, pid: u32, root: Option<u32>, audio: &BTreeSet<u32>| {
            role_from_label(spotify_profile().classify(cmd, Some(pid) == root, audio.contains(&pid)).role)
        };
        let none = BTreeSet::new();
        assert_eq!(role("spotify.exe", 1, Some(1), &none), ProcessRole::Main);
        assert_eq!(role("spotify.exe --type=renderer --renderer-client-id=7", 2, Some(1), &none), ProcessRole::Renderer);
        assert_eq!(role("spotify.exe --type = renderer", 2, Some(1), &none), ProcessRole::Renderer);
        assert_eq!(role("spotify.exe --type=gpu-process", 3, Some(1), &none), ProcessRole::Gpu);
        assert_eq!(role("spotify.exe --type=utility --utility-sub-type=network.mojom.NetworkService", 4, Some(1), &none), ProcessRole::Utility);
        assert_eq!(
            role("spotify.exe --type=renderer --crashpad-handler", 5, Some(1), &none),
            ProcessRole::Renderer,
            "the renderer type token wins over a stray crashpad substring"
        );
        assert_eq!(role("spotify.exe --crashpad-handler", 6, Some(1), &none), ProcessRole::Crashpad);
        assert_eq!(role("spotify.exe --no-capture-audio", 7, Some(1), &none), ProcessRole::Helper);
        assert_eq!(role("spotify.exe --utility-sub-type=audio.mojom.AudioService", 8, Some(1), &none), ProcessRole::Audio);
        assert_eq!(role("spotify.exe --type=utility --utility-sub-type=audio", 8, Some(1), &none), ProcessRole::Audio);
        // An audio-session PID overrides every token, even on the root.
        let audio = BTreeSet::from([9]);
        assert_eq!(role("spotify.exe --type=renderer", 9, Some(9), &audio), ProcessRole::Audio);
        assert!(!spotify_profile().classify("spotify.exe --type=renderer", false, false).is_main);
        assert!(!spotify_profile().classify("Spotify.exe --type = gpu-process", false, false).is_main);
        assert!(spotify_profile().classify("spotify.exe", true, false).is_main);
        // An unreadable command line is not principal.
        assert!(!spotify_profile().classify("", false, false).is_main);
        assert_eq!(spotify_profile().exe_name(), "Spotify.exe");
    }

    #[test]
    fn manual_caps_are_per_role_and_identity_pins_are_dropped() {
        // Bare role keys survive; per-process identity pins and values
        // outside the manual range are dropped on load, not widened.
        let caps = parse_manual_role_caps(
            r#"{"manualRoleCaps":["Renderer:40","Renderer:#7:80","Audio:512","Main:3","Unknown:40"]}"#,
        );
        assert_eq!(caps.len(), 1);
        assert_eq!(caps.get("Renderer"), Some(&40));
        // The episode config carries the role value, clamped to the range.
        let mut settings = test_settings();
        settings.manual_role_caps = caps;
        let config = episode_config(&settings);
        assert_eq!(config, {
            let mut expected = episode::Config::new(true, episode::Triggers::default(), 2_000);
            expected = expected.with_manual_cap(ProcessRole::Renderer, Some(40));
            expected
        });
    }

    #[test]
    fn settings_write_and_load_round_trip_the_schema_version() {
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
        let loaded = load_settings(&path).expect("load settings");
        assert_eq!(loaded.token, "0".repeat(32));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn updating_caps_keeps_the_record_identity() {
        let mut record = BackupRecord::new(42, 100, ProcessRole::Main, false);

        record.record_applied_cap(ProcessRole::Main, 36, false);
        record.record_applied_cap(ProcessRole::Main, 64, false);

        assert_eq!(record.pid, 42);
        assert_eq!(record.creation, 100);
        assert_eq!(record.applied_maximum_mb, Some(64));
    }

    #[test]
    fn episode_config_honors_asymmetric_triggers_delay_and_disabled() {
        let mut settings = test_settings();
        settings.optimize_when_background = false;
        settings.optimize_when_hidden = false;
        settings.hidden_delay_seconds = 5.0;
        let config = episode_config(&settings);
        assert!(config.triggered(episode::WindowState::Minimized));
        assert!(!config.triggered(episode::WindowState::VisibleBackground));
        assert!(!config.triggered(episode::WindowState::Tray));
        assert_eq!(config.background_delay_ms, 5_000);
        settings.enabled = false;
        assert!(!episode_config(&settings).triggered(episode::WindowState::Minimized));
        // Only background off: minimized and tray still trigger.
        let mut settings = test_settings();
        settings.optimize_when_background = false;
        let config = episode_config(&settings);
        assert!(config.triggered(episode::WindowState::Minimized));
        assert!(!config.triggered(episode::WindowState::VisibleBackground));
        assert!(config.triggered(episode::WindowState::Tray));
        // Only hidden off: minimized and background still trigger.
        let mut settings = test_settings();
        settings.optimize_when_hidden = false;
        let config = episode_config(&settings);
        assert!(config.triggered(episode::WindowState::Minimized));
        assert!(config.triggered(episode::WindowState::VisibleBackground));
        assert!(!config.triggered(episode::WindowState::Tray));
        // All three off in settings normalizes to the default trigger set:
        // an episode policy with no trigger is invalid configuration.
        let mut settings = test_settings();
        settings.optimize_when_background = false;
        settings.optimize_when_minimized = false;
        settings.optimize_when_hidden = false;
        let config = episode_config(&settings);
        assert!(config.triggered(episode::WindowState::Minimized));
        assert!(config.triggered(episode::WindowState::VisibleBackground));
        assert!(config.triggered(episode::WindowState::Tray));
        // An unknown manual label is ignored, never folded into Helper.
        settings.manual_role_caps = BTreeMap::from([
            ("Helper".to_string(), 44),
            ("Unknown".to_string(), 40),
        ]);
        let mut expected = episode::Config::new(true, episode::Triggers::default(), 2_000);
        expected = expected.with_manual_cap(ProcessRole::Helper, Some(44));
        assert_eq!(episode_config(&settings), expected);
        // Manual values clamp into the manual range, never widen past it.
        settings.manual_role_caps =
            BTreeMap::from([("Renderer".to_string(), 999), ("GPU".to_string(), 1)]);
        let mut expected = episode::Config::new(true, episode::Triggers::default(), 2_000);
        expected = expected.with_manual_cap(ProcessRole::Renderer, Some(MAX_CAP_MB));
        expected = expected.with_manual_cap(ProcessRole::Gpu, Some(MIN_CAP_MB));
        assert_eq!(episode_config(&settings), expected);
    }

    #[test]
    fn retry_decision_guards_stale_trigger_and_desired_value() {
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        let release = episode::Action::Release { id };
        // A release retry runs only while no cap is desired there, even
        // stale and untriggered; a desired cap drops it.
        assert_eq!(retry_decision(release, true, false, false, None), RetryDecision::Execute(release));
        assert_eq!(retry_decision(release, true, true, true, Some(16)), RetryDecision::Drop);
        assert_eq!(
            retry_decision(episode::Action::ReleaseAll, false, false, false, None),
            RetryDecision::Execute(episode::Action::ReleaseAll)
        );
        assert_eq!(
            retry_decision(episode::Action::ReleaseAll, true, true, false, None),
            RetryDecision::Execute(episode::Action::ReleaseAll)
        );
        // Release-all executes even mid-episode: execution is selective,
        // releasing only records outside the policy's desire.
        assert_eq!(
            retry_decision(episode::Action::ReleaseAll, true, true, false, None),
            RetryDecision::Execute(episode::Action::ReleaseAll)
        );
        let trim = episode::Action::Trim { id };
        assert_eq!(retry_decision(trim, true, false, true, None), RetryDecision::Keep);
        assert_eq!(retry_decision(trim, false, true, true, None), RetryDecision::Drop);
        // Untriggered and stale drops instead of keeping for a fresh pass.
        assert_eq!(retry_decision(trim, false, false, true, None), RetryDecision::Drop);
        assert_eq!(retry_decision(trim, true, true, false, None), RetryDecision::Drop);
        assert_eq!(retry_decision(trim, true, true, true, None), RetryDecision::Execute(trim));
        // A desired cap owns the process: a stale trim retry drops instead
        // of trimming a capped process again, fresh or stale.
        assert_eq!(retry_decision(trim, true, true, true, Some(16)), RetryDecision::Drop);
        assert_eq!(retry_decision(trim, true, false, true, Some(16)), RetryDecision::Drop);
        // TrimAndCap retries as Cap only, and only at the desired value.
        let trim_and_cap = episode::Action::TrimAndCap { id, cap_mb: 16 };
        assert_eq!(
            retry_decision(trim_and_cap, true, true, true, Some(16)),
            RetryDecision::Execute(episode::Action::Cap { id, cap_mb: 16 })
        );
        assert_eq!(retry_decision(trim_and_cap, true, true, true, Some(8)), RetryDecision::Drop);
        assert_eq!(retry_decision(trim_and_cap, true, true, true, None), RetryDecision::Drop);
        assert_eq!(retry_decision(trim_and_cap, true, false, true, Some(16)), RetryDecision::Keep);
        assert_eq!(retry_decision(trim_and_cap, false, false, true, Some(16)), RetryDecision::Drop);
        let cap = episode::Action::Cap { id, cap_mb: 16 };
        assert_eq!(
            retry_decision(cap, true, true, true, Some(16)),
            RetryDecision::Execute(cap)
        );
        assert_eq!(retry_decision(cap, true, false, true, Some(16)), RetryDecision::Keep);
        assert_eq!(retry_decision(cap, true, true, false, Some(16)), RetryDecision::Drop);
        assert_eq!(retry_decision(cap, false, false, true, Some(16)), RetryDecision::Drop);
    }

    #[test]
    fn failed_foreground_release_retry_never_lifts_the_next_episode_cap() {
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        let renderer = episode::Process { id, role: ProcessRole::Renderer, audio_active: false };
        let mut policy = episode::Policy::new(episode::Config::default());
        let observe = |policy: &mut episode::Policy, now_ms, window| {
            policy.observe(episode::Observation {
                now_ms,
                window,
                pressure: MemoryPressure::Normal,
                processes: &[renderer],
            })
        };
        assert!(observe(&mut policy, 0, episode::WindowState::Minimized).is_empty());
        assert_eq!(
            observe(&mut policy, 10_000, episode::WindowState::Minimized),
            vec![episode::Action::TrimAndCap { id, cap_mb: 16 }]
        );
        // Foreground release fails and is queued; before its retry is due
        // the window minimizes again and a fresh episode caps again.
        assert_eq!(
            observe(&mut policy, 11_000, episode::WindowState::Foreground),
            vec![episode::Action::ReleaseAll]
        );
        assert!(observe(&mut policy, 12_000, episode::WindowState::Minimized).is_empty());
        assert_eq!(
            observe(&mut policy, 20_000, episode::WindowState::Minimized),
            vec![episode::Action::TrimAndCap { id, cap_mb: 16 }]
        );
        // The stale release-all retry executes selectively, so it cannot
        // lift the fresh cap; the per-process release retry drops.
        let targets = vec![(process_row(7, "spotify.exe --type=renderer"), ProcessRole::Renderer)];
        let (still_target, desired_cap) =
            retry_context(episode::Action::ReleaseAll, &targets, &policy);
        assert_eq!((still_target, desired_cap), (false, None));
        assert_eq!(
            retry_decision(episode::Action::ReleaseAll, true, true, still_target, desired_cap),
            RetryDecision::Execute(episode::Action::ReleaseAll)
        );
        let release = episode::Action::Release { id };
        let (still_target, desired_cap) = retry_context(release, &targets, &policy);
        assert_eq!((still_target, desired_cap), (true, Some(16)));
        assert_eq!(
            retry_decision(release, true, true, still_target, desired_cap),
            RetryDecision::Drop
        );
        // Active audio is not a still target, and a recycled pid neither.
        let mut audio_row = process_row(7, "spotify.exe --type=renderer");
        audio_row.audio_active = true;
        let audio_targets = vec![(audio_row, ProcessRole::Renderer)];
        assert_eq!(retry_context(release, &audio_targets, &policy).0, false);
        // Same pid, new creation time: a different instance, not a target.
        let mut recycled_row = process_row(7, "spotify.exe --type=renderer");
        recycled_row.creation = 101;
        let recycled = vec![(recycled_row, ProcessRole::Renderer)];
        assert_eq!(retry_context(release, &recycled, &policy), (false, Some(16)));
        // Back in the foreground nothing is desired and the release runs.
        assert_eq!(
            observe(&mut policy, 21_000, episode::WindowState::Foreground),
            vec![episode::Action::ReleaseAll]
        );
        let (still_target, desired_cap) =
            retry_context(episode::Action::ReleaseAll, &targets, &policy);
        assert_eq!(
            retry_decision(episode::Action::ReleaseAll, false, true, still_target, desired_cap),
            RetryDecision::Execute(episode::Action::ReleaseAll)
        );
    }


    #[test]
    fn retry_queue_dedups_delays_and_requeues_keep() {
        let base = std::env::temp_dir().join(format!("mss-retry-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        let trim = episode::Action::Trim { id };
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
        // A Keep decision requeues with a fresh delay from the keep pass.
        let decision = retry_decision(trim, true, false, true, None);
        assert_eq!(decision, RetryDecision::Keep);
        queue_retry(&mut state, trim, 10_000);
        assert!(take_due_retries(&mut state, 10_000 + ACTION_RETRY_DELAY_MS - 1).is_empty());
        assert_eq!(take_due_retries(&mut state, 10_000 + ACTION_RETRY_DELAY_MS), vec![trim]);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn execute_action_maps_trim_first_by_action_kind() {
        let base = std::env::temp_dir().join(format!("mss-exec-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        let targets = vec![(process_row(7, "spotify.exe --type=renderer"), ProcessRole::Renderer)];
        let calls = std::cell::RefCell::new(Vec::new());
        let run = |state: &mut AppState, action| {
            execute_action_with(
                state,
                action,
                &targets,
                |_, id, role| {
                    calls.borrow_mut().push(format!("trim:{}:{:?}", id.pid, role));
                    Ok(())
                },
                |_, id, role, cap_mb, trim_first| {
                    calls
                        .borrow_mut()
                        .push(format!("cap:{}:{:?}:{cap_mb}:{trim_first}", id.pid, role));
                    Ok(())
                },
            )
        };
        run(&mut state, episode::Action::TrimAndCap { id, cap_mb: 16 }).expect("trim+cap");
        run(&mut state, episode::Action::Cap { id, cap_mb: 8 }).expect("cap");
        run(&mut state, episode::Action::Trim { id }).expect("trim");
        assert_eq!(
            *calls.borrow(),
            vec!["cap:7:Renderer:16:true", "cap:7:Renderer:8:false", "trim:7:Renderer"],
            "TrimAndCap trims first, Cap never does, Trim never caps"
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn restore_undesired_releases_only_records_the_policy_no_longer_desires() {
        let base = std::env::temp_dir().join(format!("mss-undesired-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        // Drive the policy into a capped episode for pid 7 only.
        let renderer = episode::Process {
            id: episode::ProcessId { pid: 7, creation_time: 100 },
            role: ProcessRole::Renderer,
            audio_active: false,
        };
        for now_ms in [0, 10_000] {
            state.policy.observe(episode::Observation {
                now_ms,
                window: episode::WindowState::Minimized,
                pressure: MemoryPressure::Normal,
                processes: &[renderer],
            });
        }
        assert_eq!(state.policy.desired_cap(renderer.id), Some(16));
        for pid in [7, 8, 9] {
            let mut record = BackupRecord::new(pid, 100, ProcessRole::Renderer, false);
            record.record_applied_cap(ProcessRole::Renderer, 16, false);
            state.active_caps.insert(pid, record);
        }
        let released = std::cell::RefCell::new(Vec::new());
        let (restored, failed) = restore_undesired_with(&mut state, "test", |record| {
            released.borrow_mut().push(record.pid);
            if record.pid == 9 {
                Err(ReleaseError {
                    message: "denied".to_string(),
                    access_denied: true,
                })
            } else {
                Ok(ReleaseOutcome::Released)
            }
        });
        assert_eq!((restored, failed), (1, 1));
        assert_eq!(*released.borrow(), vec![8, 9], "desired pid 7 is never released here");
        assert!(state.active_caps.contains_key(&7), "desired record stands");
        assert!(!state.active_caps.contains_key(&8), "released record is removed");
        assert!(state.active_caps.contains_key(&9), "failed release keeps its record");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn episode_pass_runs_actions_before_retries_and_queues_failures() {
        let base = std::env::temp_dir().join(format!("mss-pass-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(1);
        let mut main = process_row(1, "spotify.exe");
        main.ppid = 0;
        let mut renderer = process_row(2, "spotify.exe --type=renderer");
        renderer.ppid = 1;
        state.snapshot.processes = vec![main, renderer];
        state.snapshot_ok = true;
        let executed = std::cell::RefCell::new(Vec::new());
        let mut execute = |_: &mut AppState, action: episode::Action, _: &[(windows::ProcessRow, ProcessRole)]| {
            executed.borrow_mut().push(action);
            // The renderer's cap fails once; everything else lands.
            if action
                == (episode::Action::TrimAndCap {
                    id: episode::ProcessId { pid: 2, creation_time: 100 },
                    cap_mb: 16,
                })
            {
                Err("pin refused".to_string())
            } else {
                Ok(())
            }
        };
        // First pass only starts the background delay.
        state.snapshot.captured_at_ms = 10_000;
        maybe_episode_optimize_with(&mut state, 10_000, MemoryPressure::Normal, &mut execute);
        assert!(executed.borrow().is_empty());
        // A due release-all retry is queued before the acting pass.
        state.pending_actions.push((episode::Action::ReleaseAll, 20_000));
        state.snapshot.captured_at_ms = 20_000;
        maybe_episode_optimize_with(&mut state, 20_000, MemoryPressure::Normal, &mut execute);
        assert_eq!(
            *executed.borrow(),
            vec![
                episode::Action::TrimAndCap {
                    id: episode::ProcessId { pid: 1, creation_time: 100 },
                    cap_mb: 16,
                },
                episode::Action::TrimAndCap {
                    id: episode::ProcessId { pid: 2, creation_time: 100 },
                    cap_mb: 16,
                },
                episode::Action::ReleaseAll,
            ],
            "this pass's actions run before due retries"
        );
        // The failed action is queued for retry, not dropped or re-emitted.
        assert_eq!(
            state.pending_actions,
            vec![(
                episode::Action::TrimAndCap {
                    id: episode::ProcessId { pid: 2, creation_time: 100 },
                    cap_mb: 16,
                },
                20_000 + ACTION_RETRY_DELAY_MS,
            )]
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn triggered_stale_pass_only_releases_known_active_audio() {
        let base = std::env::temp_dir().join(format!("mss-stale-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(1);
        let mut main = process_row(1, "spotify.exe");
        main.ppid = 0;
        let mut renderer = process_row(2, "spotify.exe --type=renderer");
        renderer.ppid = 1;
        state.snapshot.processes = vec![main, renderer];
        state.snapshot_ok = true;
        let executed = std::cell::RefCell::new(Vec::new());
        let mut execute = |_: &mut AppState, action: episode::Action, _: &[(windows::ProcessRow, ProcessRole)]| {
            executed.borrow_mut().push(action);
            Ok(())
        };
        state.snapshot.captured_at_ms = 10_000;
        maybe_episode_optimize_with(&mut state, 10_000, MemoryPressure::Normal, &mut execute);
        state.snapshot.captured_at_ms = 20_000;
        maybe_episode_optimize_with(&mut state, 20_000, MemoryPressure::Normal, &mut execute);
        assert_eq!(executed.borrow().len(), 2, "episode capped main and renderer");
        executed.borrow_mut().clear();
        // Stale snapshot: renderer now plays audio and a new utility row
        // appears. Only the audio release may run; the stale tree must not
        // feed the policy (no action for the new row), and a due cap retry
        // stays queued instead of executing or dropping.
        state.snapshot.processes[1].audio_active = true;
        let mut utility = process_row(3, "spotify.exe --type=utility");
        utility.ppid = 1;
        state.snapshot.processes.push(utility);
        let cap_retry = episode::Action::Cap {
            id: episode::ProcessId { pid: 1, creation_time: 100 },
            cap_mb: 16,
        };
        state.pending_actions.push((cap_retry, 30_000));
        maybe_episode_optimize_with(&mut state, 30_000, MemoryPressure::Normal, &mut execute);
        assert_eq!(
            *executed.borrow(),
            vec![episode::Action::Release {
                id: episode::ProcessId { pid: 2, creation_time: 100 },
            }]
        );
        assert_eq!(
            state.policy.desired_cap(episode::ProcessId { pid: 2, creation_time: 100 }),
            None,
            "audio cap is forgotten"
        );
        assert_eq!(
            state.policy.desired_cap(episode::ProcessId { pid: 1, creation_time: 100 }),
            Some(16),
            "the rest of the episode stands"
        );
        assert_eq!(
            state.pending_actions,
            vec![(cap_retry, 30_000 + ACTION_RETRY_DELAY_MS)],
            "due cap retry is kept for a fresh pass"
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn shutdown_action_forgets_caps_only_when_partial_and_unknown_action_is_400() {
        let base = std::env::temp_dir().join(format!("mss-shutdown-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(1);
        let mut main = process_row(1, "spotify.exe");
        main.ppid = 0;
        let mut renderer = process_row(2, "spotify.exe --type=renderer");
        renderer.ppid = 1;
        state.snapshot.processes = vec![main, renderer];
        state.snapshot_ok = true;
        let executed = std::cell::RefCell::new(Vec::new());
        let mut execute = |_: &mut AppState, action: episode::Action, _: &[(windows::ProcessRow, ProcessRole)]| {
            executed.borrow_mut().push(action);
            Ok(())
        };
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        state.snapshot.captured_at_ms = 10_000;
        maybe_episode_optimize_with(&mut state, 10_000, MemoryPressure::Normal, &mut execute);
        state.snapshot.captured_at_ms = 20_000;
        maybe_episode_optimize_with(&mut state, 20_000, MemoryPressure::Normal, &mut execute);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(16));
        executed.borrow_mut().clear();

        // A removed action is rejected and touches nothing.
        let (status, _, payload) =
            api_action_with(&mut state, r#"{"action":"restoreNow"}"#, |_| (0, 0));
        assert_eq!(status, 400);
        assert!(payload.contains("Unknown action"), "{payload}");
        assert!(!state.shutdown_requested);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(16));

        // Partial shutdown: the server keeps running, the released caps are
        // forgotten, and the next pass re-caps without a second trim.
        let (status, _, _) = api_action_with(&mut state, r#"{"action":"shutdown"}"#, |_| (1, 1));
        assert_eq!(status, 409);
        assert!(!state.shutdown_requested);
        assert_eq!(state.policy.desired_cap(renderer_id), None);
        assert!(
            matches!(
                state.pending_actions.as_slice(),
                [(episode::Action::ReleaseAll, _)]
            ),
            "partial shutdown queues a release retry for the failed record: {:?}",
            state.pending_actions
        );
        state.snapshot.captured_at_ms = 21_000;
        maybe_episode_optimize_with(&mut state, 21_000, MemoryPressure::Normal, &mut execute);
        assert_eq!(
            *executed.borrow(),
            vec![
                episode::Action::Cap {
                    id: episode::ProcessId { pid: 1, creation_time: 100 },
                    cap_mb: 16,
                },
                episode::Action::Cap { id: renderer_id, cap_mb: 16 },
            ],
            "partial shutdown re-caps as Cap, never a second trim"
        );
        executed.borrow_mut().clear();
        // A manual limit edited mid-episode reaches the policy through the
        // pass's set_config: the next pass re-caps that role at the new
        // value and leaves the other role alone.
        state
            .settings
            .manual_role_caps
            .insert("Renderer".to_string(), 40);
        state.snapshot.captured_at_ms = 21_500;
        maybe_episode_optimize_with(&mut state, 21_500, MemoryPressure::Normal, &mut execute);
        assert_eq!(
            *executed.borrow(),
            vec![episode::Action::Cap { id: renderer_id, cap_mb: 40 }],
            "manual edit reconciles on the next pass"
        );
        executed.borrow_mut().clear();

        // Full shutdown: caps are not forgotten, exit is requested, and no
        // later pass re-caps — not even a pressure drop that would tighten.
        let (status, _, _) = api_action_with(&mut state, r#"{"action":"shutdown"}"#, |_| (2, 0));
        assert_eq!(status, 200);
        assert!(state.shutdown_requested);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(40));
        state.snapshot.captured_at_ms = 22_000;
        maybe_episode_optimize_with(&mut state, 22_000, MemoryPressure::Low, &mut execute);
        assert!(executed.borrow().is_empty(), "no pass re-caps after shutdown");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn client_foreground_beacon_releases_only_while_fresh() {
        let base = std::env::temp_dir().join(format!("mss-beacon-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(1);
        let mut main = process_row(1, "spotify.exe");
        main.ppid = 0;
        let mut renderer = process_row(2, "spotify.exe --type=renderer");
        renderer.ppid = 1;
        state.snapshot.processes = vec![main, renderer];
        state.snapshot_ok = true;
        let executed = std::cell::RefCell::new(Vec::new());
        let mut execute = |_: &mut AppState, action: episode::Action, _: &[(windows::ProcessRow, ProcessRole)]| {
            executed.borrow_mut().push(action);
            Ok(())
        };
        state.snapshot.captured_at_ms = 10_000;
        maybe_episode_optimize_with(&mut state, 10_000, MemoryPressure::Normal, &mut execute);
        // A stale beacon does not outrank the minimized window: the episode
        // caps as usual.
        state.client_foreground = true;
        state.client_state_at_ms = 10_000;
        state.snapshot.captured_at_ms = 20_000;
        maybe_episode_optimize_with(&mut state, 20_000, MemoryPressure::Normal, &mut execute);
        assert_eq!(executed.borrow().len(), 2, "stale beacon still caps");
        executed.borrow_mut().clear();
        // A fresh beacon is foreground even though the window enumeration
        // still says minimized: everything releases.
        state.client_state_at_ms = 21_000;
        state.snapshot.captured_at_ms = 21_000;
        maybe_episode_optimize_with(&mut state, 21_000, MemoryPressure::Normal, &mut execute);
        assert_eq!(*executed.borrow(), vec![episode::Action::ReleaseAll]);
        assert_eq!(
            state.policy.desired_cap(episode::ProcessId { pid: 2, creation_time: 100 }),
            None
        );
        executed.borrow_mut().clear();
        // A fresh beacon that says NOT focused is the normal reporting
        // path: it must not read as foreground, so the minimized episode
        // caps again after its delay.
        state.client_foreground = false;
        state.client_state_at_ms = 22_000;
        state.snapshot.captured_at_ms = 22_000;
        maybe_episode_optimize_with(&mut state, 22_000, MemoryPressure::Normal, &mut execute);
        state.client_state_at_ms = 24_001;
        state.snapshot.captured_at_ms = 24_001;
        maybe_episode_optimize_with(&mut state, 24_001, MemoryPressure::Normal, &mut execute);
        assert_eq!(
            executed.borrow().len(),
            2,
            "fresh not-focused beacon still caps: {:?}",
            executed.borrow()
        );
        assert_eq!(
            state.policy.desired_cap(episode::ProcessId { pid: 2, creation_time: 100 }),
            Some(16)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn untriggered_pass_purges_trim_and_cap_retries_but_keeps_releases() {
        let base = std::env::temp_dir().join(format!("mss-purge-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        state.window_state = episode::WindowState::Minimized;
        state.root_pid = Some(1);
        let mut main = process_row(1, "spotify.exe");
        main.ppid = 0;
        let mut renderer = process_row(2, "spotify.exe --type=renderer");
        renderer.ppid = 1;
        state.snapshot.processes = vec![main, renderer];
        state.snapshot_ok = true;
        let executed = std::cell::RefCell::new(Vec::new());
        let mut execute = |_: &mut AppState, action: episode::Action, _: &[(windows::ProcessRow, ProcessRole)]| {
            executed.borrow_mut().push(action);
            Ok(())
        };
        // Plentiful memory: the episode action is a trim alone.
        state.snapshot.captured_at_ms = 10_000;
        maybe_episode_optimize_with(&mut state, 10_000, MemoryPressure::High, &mut execute);
        assert!(executed.borrow().is_empty());
        // A trim failed and its retry is due at 12_500; cap retries and
        // release retries are queued beside it.
        let main_id = episode::ProcessId { pid: 1, creation_time: 100 };
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };
        state.pending_actions = vec![
            (episode::Action::Trim { id: renderer_id }, 12_500),
            (episode::Action::Cap { id: renderer_id, cap_mb: 16 }, 12_500),
            (episode::Action::TrimAndCap { id: main_id, cap_mb: 16 }, 12_500),
            (episode::Action::Release { id: renderer_id }, 99_000),
            (episode::Action::ReleaseAll, 99_000),
        ];
        // Foreground before the retry is due ends the episode: trim/cap
        // retries are purged, release retries stay.
        state.window_state = episode::WindowState::Foreground;
        state.snapshot.captured_at_ms = 10_500;
        maybe_episode_optimize_with(&mut state, 10_500, MemoryPressure::High, &mut execute);
        assert_eq!(
            state.pending_actions,
            vec![
                (episode::Action::Release { id: renderer_id }, 99_000),
                (episode::Action::ReleaseAll, 99_000),
            ]
        );
        // Minimized again: the old trim retry must not fire inside the new
        // episode's delay, and the episode then trims exactly once each.
        state.window_state = episode::WindowState::Minimized;
        state.snapshot.captured_at_ms = 11_000;
        maybe_episode_optimize_with(&mut state, 11_000, MemoryPressure::High, &mut execute);
        state.snapshot.captured_at_ms = 12_500;
        maybe_episode_optimize_with(&mut state, 12_500, MemoryPressure::High, &mut execute);
        assert!(executed.borrow().is_empty(), "no retry trim inside the delay");
        state.snapshot.captured_at_ms = 13_001;
        maybe_episode_optimize_with(&mut state, 13_001, MemoryPressure::High, &mut execute);
        assert_eq!(
            *executed.borrow(),
            vec![
                episode::Action::Trim { id: main_id },
                episode::Action::Trim { id: renderer_id },
            ],
            "one trim per process in the new episode"
        );
        // Foreground is not the only episode end: unknown and disabled
        // passes purge the same dead-episode retries, releases stay.
        let releases = vec![
            (episode::Action::Release { id: renderer_id }, 99_000),
            (episode::Action::ReleaseAll, 99_000),
        ];
        for (window, enabled, now) in [
            (episode::WindowState::Unknown, true, 14_000),
            (episode::WindowState::Minimized, false, 15_000),
        ] {
            state.pending_actions = vec![
                (episode::Action::Trim { id: renderer_id }, 99_000),
                (episode::Action::Cap { id: renderer_id, cap_mb: 16 }, 99_000),
                (episode::Action::TrimAndCap { id: main_id, cap_mb: 16 }, 99_000),
            ];
            state.pending_actions.extend(releases.iter().copied());
            state.window_state = window;
            state.settings.enabled = enabled;
            state.snapshot.captured_at_ms = now;
            maybe_episode_optimize_with(&mut state, now, MemoryPressure::High, &mut execute);
            assert_eq!(
                state.pending_actions, releases,
                "purge on {window:?} enabled={enabled}"
            );
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn execute_action_release_and_release_all_report_failure() {
        let base = std::env::temp_dir().join(format!("mss-release-exec-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let targets: Vec<(windows::ProcessRow, ProcessRole)> = Vec::new();
        let run = |state: &mut AppState, action| {
            execute_action_with(
                state,
                action,
                &targets,
                |_, _, _| panic!("release never trims"),
                |_, _, _, _, _| panic!("release never caps"),
            )
        };
        // The System process denies the release: Err, and the record (and
        // so its retry) survives — for Release and ReleaseAll alike.
        let denied_id = episode::ProcessId { pid: 4, creation_time: 100 };
        let mut denied = BackupRecord::new(4, 100, ProcessRole::Renderer, false);
        denied.record_applied_cap(ProcessRole::Renderer, 16, false);
        state.active_caps.insert(4, denied);
        assert!(run(&mut state, episode::Action::Release { id: denied_id }).is_err());
        assert!(state.active_caps.contains_key(&4));
        let error = run(&mut state, episode::Action::ReleaseAll)
            .expect_err("failed release-all is an error, so it is retried");
        assert!(error.contains("could not be released"), "{error}");
        assert!(state.active_caps.contains_key(&4));
        // A gone process releases cleanly and its record is removed.
        state.active_caps.clear();
        let gone_id = episode::ProcessId { pid: u32::MAX - 3, creation_time: 100 };
        let mut gone = BackupRecord::new(gone_id.pid, 100, ProcessRole::Renderer, false);
        gone.record_applied_cap(ProcessRole::Renderer, 16, false);
        state.active_caps.insert(gone_id.pid, gone);
        run(&mut state, episode::Action::ReleaseAll).expect("gone releases");
        assert!(state.active_caps.is_empty());
        // No record at all still releases (a limit applied before a failed
        // persist must not strand), and gone is success there too.
        run(&mut state, episode::Action::Release { id: gone_id }).expect("no-record gone");
        // A record from another instance is not this release's to remove:
        // the reused PID is left alone and the record stands.
        let mut other = BackupRecord::new(std::process::id(), 999, ProcessRole::Renderer, false);
        other.record_applied_cap(ProcessRole::Renderer, 16, false);
        state.active_caps.insert(std::process::id(), other);
        run(
            &mut state,
            episode::Action::Release {
                id: episode::ProcessId { pid: std::process::id(), creation_time: 1 },
            },
        )
        .expect("reused pid is success");
        assert!(state.active_caps.contains_key(&std::process::id()));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn release_record_maps_gone_reused_and_access_denied() {
        // A PID that cannot exist is gone: nothing to release, not an error.
        let gone = BackupRecord::new(u32::MAX - 3, 100, ProcessRole::Renderer, false);
        assert_eq!(release_record(&gone).ok(), Some(ReleaseOutcome::ProcessGone));
        // This process with a wrong creation time is a reused PID: the new
        // process must not be touched, and that is success, not a retry.
        let reused = BackupRecord::new(std::process::id(), 1, ProcessRole::Renderer, false);
        assert_eq!(release_record(&reused).ok(), Some(ReleaseOutcome::PidReused));
        // The System process denies the open: a real failure, flagged
        // access-denied, so the record and its retry survive.
        let denied = BackupRecord::new(4, 100, ProcessRole::Renderer, false);
        let error = release_record(&denied).err().expect("system process denies release");
        assert!(error.access_denied, "{}", error.message);
    }

    #[test]
    fn episode_cap_persists_before_pin_and_restores_previous_on_failure() {
        let base = std::env::temp_dir().join(format!("mss-pin-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let id = episode::ProcessId { pid: 7, creation_time: 100 };
        let mut previous = BackupRecord::new(7, 100, ProcessRole::Renderer, false);
        previous.record_applied_cap(ProcessRole::Renderer, 16, false);
        state.active_caps.insert(7, previous);
        assert!(persist_or_log(&mut state));
        let backup_path = state.backup_path.clone();
        let result = apply_episode_cap_with_pin(
            &mut state,
            id,
            ProcessRole::Renderer,
            8,
            true,
            |trim_first| {
                assert!(trim_first, "TrimAndCap passes trim_first through");
                // The new value is durable before the pin runs.
                let durable = load_backup_file(&backup_path);
                assert_eq!(durable.len(), 1);
                assert_eq!(durable[0].applied_maximum_mb, Some(8));
                Err("pin refused".to_string())
            },
        );
        assert_eq!(result, Err("pin refused".to_string()));
        // Previous record restored in memory and on disk.
        assert_eq!(state.active_caps[&7].applied_maximum_mb, Some(16));
        assert_eq!(load_backup_file(&state.backup_path)[0].applied_maximum_mb, Some(16));
        // Cap without trim passes trim_first=false and keeps the new record.
        apply_episode_cap_with_pin(&mut state, id, ProcessRole::Renderer, 8, false, |trim_first| {
            assert!(!trim_first);
            Ok(memleash::PinOutcome { trim: memleash::PinTrim::NotRequested, pin_error: None })
        })
        .expect("pin succeeds");
        assert_eq!(state.active_caps[&7].applied_maximum_mb, Some(8));
        // Degraded pin outcome (ceiling-only fallback) still keeps the
        // record and logs the fallback, not a pin.
        apply_episode_cap_with_pin(&mut state, id, ProcessRole::Renderer, 12, false, |_| {
            Ok(memleash::PinOutcome {
                trim: memleash::PinTrim::NotRequested,
                pin_error: Some(memleash::Error::InvalidLimit(0)),
            })
        })
        .expect("degraded pin is success");
        assert_eq!(state.active_caps[&7].applied_maximum_mb, Some(12));
        assert!(state
            .recent_events
            .back()
            .is_some_and(|event| event.message.contains("ceiling only")));
        // A failed trim with a landed pin is still success: the record
        // stands and the log says the trim failed, not that it happened.
        apply_episode_cap_with_pin(&mut state, id, ProcessRole::Renderer, 12, true, |trim_first| {
            assert!(trim_first);
            Ok(memleash::PinOutcome {
                trim: memleash::PinTrim::TrimFailed,
                pin_error: None,
            })
        })
        .expect("trim failure with landed pin is success");
        assert_eq!(state.active_caps[&7].applied_maximum_mb, Some(12));
        assert!(state.recent_events.back().is_some_and(|event| {
            event.message.contains("pinned") && event.message.contains("one-time trim failed")
        }));
        // Persist failure before apply: pin never runs, previous restored.
        let blocker = base.join("blocker");
        fs::write(&blocker, "file").expect("blocker file");
        state.backup_path = blocker.join("working-set-backup.tsv");
        let pin_ran = std::cell::Cell::new(false);
        let result = apply_episode_cap_with_pin(
            &mut state,
            id,
            ProcessRole::Renderer,
            20,
            false,
            |_| {
                pin_ran.set(true);
                Ok(memleash::PinOutcome {
                    trim: memleash::PinTrim::NotRequested,
                    pin_error: None,
                })
            },
        );
        assert!(result.is_err());
        assert!(!pin_ran.get(), "persist failure stops before the pin");
        assert_eq!(state.active_caps[&7].applied_maximum_mb, Some(12));
        // Stale record for a recycled PID is dropped, new instance recorded.
        state.backup_path = base.join("working-set-backup.tsv");
        let recycled = episode::ProcessId { pid: 7, creation_time: 200 };
        apply_episode_cap_with_pin(&mut state, recycled, ProcessRole::Renderer, 16, false, |_| {
            Ok(memleash::PinOutcome {
                trim: memleash::PinTrim::NotRequested,
                pin_error: None,
            })
        })
        .expect("recycled pid cap succeeds");
        assert_eq!(state.active_caps[&7].creation, 200);
        assert_eq!(load_backup_file(&state.backup_path)[0].creation, 200);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn snapshot_freshness_uses_capture_time_not_acceptance() {
        let base = std::env::temp_dir().join(format!("mss-fresh-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let now = now_ms();
        // Captured long ago, accepted now: stale, however fresh acceptance is.
        accept_snapshot(&mut state, windows::Snapshot {
            processes: Vec::new(),
            captured_at_ms: now - SNAPSHOT_STALE_MS - 1,
        });
        assert!(!snapshot_fresh(&state, now));
        accept_snapshot(&mut state, windows::Snapshot {
            processes: Vec::new(),
            captured_at_ms: now,
        });
        assert!(snapshot_fresh(&state, now));
        assert!(snapshot_fresh(&state, now + SNAPSHOT_STALE_MS));
        assert!(!snapshot_fresh(&state, now + SNAPSHOT_STALE_MS + 1));
        // A failed discovery is stale even with a recent capture time.
        state.snapshot_ok = false;
        assert!(!snapshot_fresh(&state, now));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn each_trigger_state_can_be_disabled_but_never_all_three() {
        let base = std::env::temp_dir().join(format!(
            "mss-triggers-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let settings = test_settings();
        let mut state = build_state(base.clone(), settings);
        update_config(
            &mut state,
            r#"{"optimizeWhenMinimized":false,"optimizeWhenHidden":false}"#,
        )
        .expect("partial trigger change should save");
        assert!(!state.settings.optimize_when_minimized);
        assert!(!state.settings.optimize_when_hidden);
        assert!(state.settings.optimize_when_background);
        update_config(&mut state, r#"{"optimizeWhenBackground":false}"#)
            .expect("an all-off trigger set should be coerced");
        assert!(state.settings.optimize_when_background);
        let loaded = load_settings(&state.settings_path).expect("trigger states should persist");
        assert!(loaded.optimize_when_background);
        assert!(!loaded.optimize_when_minimized);
        assert!(!loaded.optimize_when_hidden);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn capmb_number_parser_requires_whole_positive_values() {
        assert_eq!(parse_json_number(r#"{"capMB":36}"#, "capMB"), Some(36));
        assert_eq!(parse_json_number(r#"{"capMB":36.5}"#, "capMB"), None);
    }

    #[test]
    fn bool_parser_requires_a_whole_literal() {
        let ok = r#"{"enabled": true, "autoOptimize": false}"#;
        assert_eq!(parse_json_bool(ok, "enabled"), Some(true));
        assert_eq!(parse_json_bool(ok, "autoOptimize"), Some(false));
        assert_eq!(parse_json_bool(r#"{"a":true,"b":false}"#, "a"), Some(true));
        // Typos and quoted values never parse as a bool, matching the number helper's strictness.
        assert_eq!(parse_json_bool(r#"{"enabled": tru x}"#, "enabled"), None);
        assert_eq!(parse_json_bool(r#"{"enabled": truex}"#, "enabled"), None);
        assert_eq!(parse_json_bool(r#"{"enabled": falseish}"#, "enabled"), None);
        assert_eq!(parse_json_bool(r#"{"enabled":"true"}"#, "enabled"), None);
        assert_eq!(parse_json_bool(r#"{"a":true}"#, "enabled"), None);
    }

    #[test]
    fn legacy_settings_default_the_global_toggle_to_enabled() {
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
    fn global_toggle_disables_management_and_persists() {
        let base = std::env::temp_dir().join(format!(
            "mss-enabled-toggle-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let settings = test_settings();
        let mut state = build_state(base.clone(), settings);
        // An orphan record whose release is denied (the System process)
        // and no caps in the policy bookkeeping: disabling must still
        // queue the release retry explicitly.
        let mut denied = BackupRecord::new(4, 100, ProcessRole::Renderer, false);
        denied.record_applied_cap(ProcessRole::Renderer, 16, false);
        state.active_caps.insert(4, denied);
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
        assert!(state.active_caps.contains_key(&4));
        // Disabling again is not a new transition: no second restore
        // attempt, no second retry warning, the queued retry stands.
        update_config(&mut state, r#"{"enabled":false}"#)
            .expect("already disabled stays disabled");
        assert_eq!(
            state
                .recent_events
                .iter()
                .filter(|event| event.message.contains("retrying restoration"))
                .count(),
            1,
            "repeated disable must not restore again"
        );
        assert_eq!(state.pending_actions.len(), 1);
        assert!(!state.settings.enabled);
        assert!(public_config(&state.settings).contains("\"enabled\":false"));
        let persisted =
            load_settings(&state.settings_path).expect("disabled setting should persist");
        assert!(!persisted.enabled);
        // A valid body is still rejected while disabled.
        assert!(set_manual_cap(&mut state, r#"{"role":"Renderer","capMB":40}"#).is_err());
        assert!(clear_manual_cap(&mut state, r#"{"role":"Renderer"}"#).is_err());
        assert!(state.settings.manual_role_caps.is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn settings_round_trip_preserves_manual_process_limits() {
        let path = std::env::temp_dir().join(format!(
            "mss-settings-{}-{}.json",
            std::process::id(),
            now_ms()
        ));
        let mut settings = test_settings();
        settings.enabled = false;
        settings.manual_role_caps.insert("Renderer".to_string(), 52);
        write_settings(&path, &settings).expect("settings should be written");
        let loaded = load_settings(&path).expect("settings should load");
        assert_eq!(loaded.manual_role_caps.get("Renderer"), Some(&52));
        assert!(!loaded.enabled);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn status_payload_exposes_the_per_process_fault_rate() {
        let mut settings = test_settings();
        settings.enabled = false;
        let mut state = build_state(std::env::temp_dir().join("mss-status-payload-test"), settings);
        state.root_pid = Some(10);
        let mut row = process_row(10, "spotify.exe");
        row.creation = 5;
        row.cpu_percent = Some(0.0);
        row.working_set_mb = Some(20.0);
        row.page_fault_count = Some(100);
        row.page_faults_delta = Some(30);
        row.page_faults_per_sec = Some(15.5);
        state.snapshot.processes.push(row);
        let payload = status_payload(&state);
        // The debug surface reports the same rate the sampler computed.
        assert!(
            payload.contains("\"pageFaultsPerSec\":15.500"),
            "payload must expose the per-process fault rate: {payload}"
        );
        assert!(
            !payload.contains("demandP95MB") && !payload.contains("adaptive"),
            "payload must not carry adaptive fields: {payload}"
        );
    }
    #[test]
    fn memory_pressure_mapping_fallback_thresholds_and_payload_scale() {
        // Watcher availability maps one-to-one, never inverted: Low is
        // scarce, High is plentiful.
        assert_eq!(
            pressure_from_availability(memleash::MemoryAvailability::Low),
            MemoryPressure::Low
        );
        assert_eq!(
            pressure_from_availability(memleash::MemoryAvailability::Normal),
            MemoryPressure::Normal
        );
        assert_eq!(
            pressure_from_availability(memleash::MemoryAvailability::High),
            MemoryPressure::High
        );
        let memory = |total_mb, available_mb, load_percent| memleash::SystemMemory {
            total_mb,
            available_mb,
            load_percent,
        };
        // Fallback thresholds at their exact boundaries.
        assert_eq!(pressure_from_system_memory(memory(100, 50, 90)), MemoryPressure::Low);
        assert_eq!(pressure_from_system_memory(memory(100, 50, 89)), MemoryPressure::High);
        assert_eq!(pressure_from_system_memory(memory(100, 10, 0)), MemoryPressure::Low);
        assert_eq!(pressure_from_system_memory(memory(100, 11, 0)), MemoryPressure::Normal);
        assert_eq!(pressure_from_system_memory(memory(100, 39, 0)), MemoryPressure::Normal);
        assert_eq!(pressure_from_system_memory(memory(100, 40, 0)), MemoryPressure::High);
        assert_eq!(pressure_from_system_memory(memory(0, 0, 0)), MemoryPressure::High);

        // The payload names the same reading by availability, and a pass
        // records the pressure it acted on.
        let base = std::env::temp_dir().join(format!("mss-pressure-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        for (pressure, label) in [
            (MemoryPressure::Low, "scarce"),
            (MemoryPressure::Normal, "normal"),
            (MemoryPressure::High, "plentiful"),
        ] {
            state.current_pressure = pressure;
            let payload = status_payload(&state);
            assert!(
                payload.contains(&format!("\"pressureLevel\":\"{label}\"")),
                "{pressure:?} must read {label}: {payload}"
            );
        }
        state.current_pressure = MemoryPressure::High;
        maybe_episode_optimize_with(&mut state, 10_000, MemoryPressure::Low, |_, _, _| Ok(()));
        assert_eq!(state.current_pressure, MemoryPressure::Low);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn descendants_stay_inside_the_root_tree() {
        let base = std::env::temp_dir().join(format!("mss-tree-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let row = |pid, ppid, cmd| {
            let mut row = process_row(pid, cmd);
            row.ppid = ppid;
            row
        };
        state.snapshot.processes = vec![
            row(1, 0, "spotify.exe"),
            row(2, 1, "spotify.exe --type=renderer"),
            row(3, 2, "spotify.exe --type=utility"),
            // Another instance and an orphan helper are not this window's
            // tree and must stay untouched.
            row(10, 0, "spotify.exe"),
            row(11, 10, "spotify.exe --type=renderer"),
            row(12, 99, "spotify.exe --type=utility"),
        ];
        state.root_pid = Some(1);
        let targets: Vec<(u32, ProcessRole)> =
            descendants(&state).iter().map(|(p, role)| (p.pid, *role)).collect();
        assert_eq!(
            targets,
            vec![
                (1, ProcessRole::Main),
                (2, ProcessRole::Renderer),
                (3, ProcessRole::Utility)
            ]
        );
        state.root_pid = Some(10);
        let targets: Vec<u32> = descendants(&state).iter().map(|(p, _)| p.pid).collect();
        assert_eq!(targets, vec![10, 11]);
        // No root, no targets, however populated the snapshot is.
        state.root_pid = None;
        assert!(descendants(&state).is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn manual_cap_api_rejects_identity_and_range_and_rolls_back() {
        let base = std::env::temp_dir().join(format!("mss-manual-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let calls = std::cell::RefCell::new(Vec::new());
        // A per-process identity is rejected under either key, never
        // widened to the role; unknown roles and out-of-range values too.
        for body in [
            r#"{"role":"Renderer:#7","capMB":40}"#,
            r#"{"identity":"Renderer:#7","capMB":40}"#,
            r#"{"role":"Browser","capMB":40}"#,
            r#"{"role":"Renderer","capMB":3}"#,
            r#"{"role":"Renderer","capMB":65}"#,
        ] {
            assert!(
                set_manual_cap_with(
                    &mut state,
                    body,
                    |_| {
                        calls.borrow_mut().push("write");
                        Ok(())
                    },
                    |_| calls.borrow_mut().push("reconcile"),
                )
                .is_err(),
                "{body} must be rejected"
            );
        }
        assert!(state.settings.manual_role_caps.is_empty());
        assert!(calls.borrow().is_empty(), "rejection writes and reconciles nothing");

        // Range boundaries are accepted, persisted, then reconciled.
        for cap_mb in [MIN_CAP_MB, MAX_CAP_MB] {
            set_manual_cap_with(
                &mut state,
                &format!(r#"{{"role":"Renderer","capMB":{cap_mb}}}"#),
                |state| {
                    calls.borrow_mut().push("write");
                    assert_eq!(
                        state.settings.manual_role_caps.get("Renderer"),
                        Some(&cap_mb),
                        "the new value is what gets persisted"
                    );
                    Ok(())
                },
                |_| calls.borrow_mut().push("reconcile"),
            )
            .expect("boundary value");
        }
        assert_eq!(*calls.borrow(), vec!["write", "reconcile", "write", "reconcile"]);

        // A failed write rolls the map back to the previous value and
        // never reconciles; with no previous value the entry disappears.
        assert!(set_manual_cap_with(
            &mut state,
            r#"{"role":"Renderer","capMB":40}"#,
            |_| Err("disk full".to_string()),
            |_| calls.borrow_mut().push("reconcile"),
        )
        .is_err());
        assert_eq!(state.settings.manual_role_caps.get("Renderer"), Some(&MAX_CAP_MB));
        assert!(set_manual_cap_with(
            &mut state,
            r#"{"role":"GPU","capMB":40}"#,
            |_| Err("disk full".to_string()),
            |_| calls.borrow_mut().push("reconcile"),
        )
        .is_err());
        assert!(!state.settings.manual_role_caps.contains_key("GPU"));
        assert_eq!(calls.borrow().len(), 4, "failed writes reconcile nothing");

        // Clearing a role with no manual limit is a no-op: no write, no
        // reconcile. Clearing a set one persists the removal, then
        // reconciles; a failed write restores it.
        clear_manual_cap_with(
            &mut state,
            r#"{"role":"GPU"}"#,
            |_| {
                calls.borrow_mut().push("write");
                Ok(())
            },
            |_| calls.borrow_mut().push("reconcile"),
        )
        .expect("clearing an unset role");
        assert_eq!(calls.borrow().len(), 4, "no-op clear writes and reconciles nothing");
        assert!(clear_manual_cap_with(
            &mut state,
            r#"{"role":"Renderer"}"#,
            |_| Err("disk full".to_string()),
            |_| calls.borrow_mut().push("reconcile"),
        )
        .is_err());
        assert_eq!(state.settings.manual_role_caps.get("Renderer"), Some(&MAX_CAP_MB));
        clear_manual_cap_with(
            &mut state,
            r#"{"identity":"Renderer"}"#,
            |state| {
                calls.borrow_mut().push("write");
                assert!(!state.settings.manual_role_caps.contains_key("Renderer"));
                Ok(())
            },
            |_| calls.borrow_mut().push("reconcile"),
        )
        .expect("clearing a set role");
        assert!(state.settings.manual_role_caps.is_empty());
        assert_eq!(calls.borrow().len(), 6);

        // Disabled rejects even a valid body: neither set nor clear may
        // write, reconcile, or touch the stored limit.
        state
            .settings
            .manual_role_caps
            .insert("Renderer".to_string(), 40);
        state.settings.enabled = false;
        assert!(set_manual_cap_with(
            &mut state,
            r#"{"role":"Renderer","capMB":52}"#,
            |_| {
                calls.borrow_mut().push("write");
                Ok(())
            },
            |_| calls.borrow_mut().push("reconcile"),
        )
        .is_err());
        assert!(clear_manual_cap_with(
            &mut state,
            r#"{"role":"Renderer"}"#,
            |_| {
                calls.borrow_mut().push("write");
                Ok(())
            },
            |_| calls.borrow_mut().push("reconcile"),
        )
        .is_err());
        assert_eq!(state.settings.manual_role_caps.get("Renderer"), Some(&40));
        assert_eq!(calls.borrow().len(), 6, "disabled writes and reconciles nothing");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn manual_cap_actions_dispatch_to_set_and_clear() {
        let base = std::env::temp_dir().join(format!("mss-dispatch-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        // setManualCap stores and persists the role limit; swapping the
        // dispatch arms would clear (a no-op here) instead.
        let (status, _, _) = api_action_with(
            &mut state,
            r#"{"action":"setManualCap","role":"Renderer","capMB":40}"#,
            |_| (0, 0),
        );
        assert_eq!(status, 200);
        assert_eq!(state.settings.manual_role_caps.get("Renderer"), Some(&40));
        let persisted = load_settings(&state.settings_path).expect("set should persist");
        assert_eq!(persisted.manual_role_caps.get("Renderer"), Some(&40));
        // clearManualCap removes and persists the removal; the set arm
        // would reject this body for the missing capMB.
        let (status, _, _) = api_action_with(
            &mut state,
            r#"{"action":"clearManualCap","role":"Renderer"}"#,
            |_| (0, 0),
        );
        assert_eq!(status, 200);
        assert!(state.settings.manual_role_caps.is_empty());
        let persisted = load_settings(&state.settings_path).expect("clear should persist");
        assert!(persisted.manual_role_caps.is_empty());
        // A rejected manual action is a 400 with ok:false through the
        // dispatch, never a 200, and it stores nothing.
        for body in [
            r#"{"action":"setManualCap","role":"Renderer:#7","capMB":40}"#,
            r#"{"action":"setManualCap","role":"Renderer","capMB":65}"#,
            r#"{"action":"clearManualCap","role":"Browser"}"#,
        ] {
            let (status, _, payload) = api_action_with(&mut state, body, |_| (0, 0));
            assert_eq!(status, 400, "{body}");
            assert!(payload.contains(r#""ok":false"#), "{body}: {payload}");
            assert!(payload.contains(r#""error":"#), "{body}: {payload}");
        }
        assert!(state.settings.manual_role_caps.is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn update_config_clamps_delay_and_refresh_and_writes_before_assigning() {
        let base = std::env::temp_dir().join(format!("mss-clamps-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        let written = std::cell::RefCell::new(Vec::new());
        // Below the floors: delay 0 would cap the instant Spotify
        // minimizes, refresh 0 would hammer sampling.
        update_config_with(
            &mut state,
            r#"{"hiddenDelaySeconds":0,"refreshIntervalMs":0}"#,
            |state, next| {
                // The live settings still hold the old values while the
                // new ones are written.
                assert_eq!(state.settings.hidden_delay_seconds, DEFAULT_HIDDEN_DELAY_SECONDS);
                assert_eq!(state.settings.refresh_interval_ms, DEFAULT_REFRESH_INTERVAL_MS);
                written
                    .borrow_mut()
                    .push((next.hidden_delay_seconds, next.refresh_interval_ms));
                Ok(())
            },
        )
        .expect("low values clamp");
        assert_eq!(state.settings.hidden_delay_seconds, 0.5);
        assert_eq!(state.settings.refresh_interval_ms, 250);
        // Above the ceilings.
        update_config_with(
            &mut state,
            r#"{"hiddenDelaySeconds":3600,"refreshIntervalMs":60000}"#,
            |_, next| {
                written
                    .borrow_mut()
                    .push((next.hidden_delay_seconds, next.refresh_interval_ms));
                Ok(())
            },
        )
        .expect("high values clamp");
        assert_eq!(state.settings.hidden_delay_seconds, 60.0);
        assert_eq!(state.settings.refresh_interval_ms, 10_000);
        assert_eq!(*written.borrow(), vec![(0.5, 250), (60.0, 10_000)]);
        // A failed write leaves the live settings exactly as they were,
        // never diverged from disk.
        assert!(update_config_with(
            &mut state,
            r#"{"hiddenDelaySeconds":5,"refreshIntervalMs":1000}"#,
            |_, _| Err("disk full".to_string()),
        )
        .is_err());
        assert_eq!(state.settings.hidden_delay_seconds, 60.0);
        assert_eq!(state.settings.refresh_interval_ms, 10_000);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn window_state_beacon_requires_focused_and_visible() {
        let base = std::env::temp_dir().join(format!("mss-beacon-assembly-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        // Only focused AND on-screen is foreground: focused in the tray
        // and visible without focus both read as not foreground, and a
        // missing field defaults to false.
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
            assert_eq!(state.client_state_at_ms, 123_456, "{body} stamps the beacon");
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn window_state_wiring_maps_states_area_floor_and_principal() {
        let base = std::env::temp_dir().join(format!("mss-window-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        // Main window (pid 1) plus a helper (pid 2) that also owns a
        // window: only the principal PID may decide the state.
        let mut main = process_row(1, "spotify.exe");
        main.is_main = true;
        let mut helper = process_row(2, "spotify.exe --type=utility");
        helper.is_main = false;
        state.snapshot.processes = vec![main, helper];
        let candidate = |pid, area| memleash::WindowCandidate {
            pid,
            hwnd: pid as usize,
            title: format!("window {pid}"),
            on_screen: false,
            iconic: false,
            area,
        };
        for (classified, window, label) in [
            (memleash::WindowState::Foreground, episode::WindowState::Foreground, "foreground"),
            (
                memleash::WindowState::BackgroundVisible,
                episode::WindowState::VisibleBackground,
                "background-visible",
            ),
            (memleash::WindowState::Minimized, episode::WindowState::Minimized, "minimized"),
            // Hidden to the tray is its own trigger state, not minimized.
            (memleash::WindowState::Hidden, episode::WindowState::Tray, "hidden"),
            (memleash::WindowState::NotFound, episode::WindowState::Unknown, "window-not-found"),
        ] {
            let (got, got_label, _) = observe_window_state_with(
                &mut state,
                false,
                |pids, main_pids, filter| {
                    assert_eq!(pids, [1, 2]);
                    assert_eq!(main_pids, [1], "only the principal decides");
                    // The area floor is exactly 256: support surfaces
                    // below it are dropped, a real window at it counts.
                    assert!(!filter(&candidate(1, 255)));
                    assert!(filter(&candidate(1, 256)));
                    (classified, Some(candidate(1, 10_000)))
                },
            );
            assert_eq!((got, got_label), (window, label), "{classified:?}");
            assert_eq!(state.root_pid, Some(1));
            assert_eq!(state.window_title, "window 1");
        }
        // No processes: unknown, root cleared, classifier never asked.
        state.snapshot.processes.clear();
        let (window, label, _) = observe_window_state_with(&mut state, false, |_, _, _| {
            panic!("no processes must not enumerate windows")
        });
        assert_eq!((window, label), (episode::WindowState::Unknown, "not-running"));
        assert_eq!(state.root_pid, None);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn monitor_cycle_wires_snapshot_window_refresh_episode_and_shutdown() {
        let base = std::env::temp_dir().join(format!("mss-cycle-{}-{}", std::process::id(), now_ms()));
        let mut state = build_state(base.clone(), test_settings());
        // A failed discovery marks the snapshot not-ok and logs the error
        // once, however often the same failure repeats.
        apply_snapshot_result(&mut state, Err("scan refused".to_string()));
        apply_snapshot_result(&mut state, Err("scan refused".to_string()));
        assert!(!state.snapshot_ok);
        assert_eq!(state.last_error, "Process discovery failed: scan refused");
        assert_eq!(
            state
                .recent_events
                .iter()
                .filter(|event| event.message.contains("Process discovery failed"))
                .count(),
            1
        );
        // A landed snapshot is accepted and clears the failure.
        let mut main = process_row(1, "spotify.exe");
        main.ppid = 0;
        let mut renderer = process_row(2, "spotify.exe --type=renderer");
        renderer.ppid = 1;
        apply_snapshot_result(
            &mut state,
            Ok(windows::Snapshot {
                processes: vec![main, renderer],
                captured_at_ms: 10_000,
            }),
        );
        assert!(state.snapshot_ok);
        assert!(state.last_error.is_empty());
        assert_eq!(state.snapshot.processes.len(), 2);

        // One pass: the foreground PID is matched against the snapshot,
        // the window transition is recorded before the episode pass
        // reads it, memory refreshes when due, and the pass reports the
        // shutdown flag.
        let calls = std::cell::RefCell::new(Vec::new());
        let should_shutdown = monitor_pass_with(
            &mut state,
            10_000,
            || Some(2),
            |_, is_foreground| {
                calls.borrow_mut().push(format!("observe:{is_foreground}"));
                (
                    episode::WindowState::Minimized,
                    "minimized",
                    "iconic-window".to_string(),
                )
            },
            |state, now| {
                calls.borrow_mut().push(format!("refresh:{now}"));
                state.last_memory_sample_at_ms = now;
            },
            |state, now| {
                calls.borrow_mut().push(format!(
                    "optimize:{now}:{:?}:{}",
                    state.window_state, state.window_state_label
                ));
            },
        );
        assert!(!should_shutdown);
        assert_eq!(
            *calls.borrow(),
            vec![
                "observe:true",
                "refresh:10000",
                "optimize:10000:Minimized:minimized"
            ]
        );
        assert_eq!(state.window_state, episode::WindowState::Minimized);
        assert_eq!(state.window_state_label, "minimized");
        assert_eq!(state.window_state_reason, "iconic-window");
        assert_eq!(
            state
                .recent_events
                .iter()
                .filter(|event| event.message.contains("Spotify window state: minimized"))
                .count(),
            1
        );
        // Same state again: no transition log, no refresh before its
        // cadence, and a requested shutdown is reported to the loop.
        state.shutdown_requested = true;
        let should_shutdown = monitor_pass_with(
            &mut state,
            10_500,
            || None,
            |_, is_foreground| {
                assert!(!is_foreground);
                (
                    episode::WindowState::Minimized,
                    "minimized",
                    "iconic-window".to_string(),
                )
            },
            |_, _| panic!("refresh is not due yet"),
            |_, _| {},
        );
        assert!(should_shutdown);
        assert_eq!(
            state
                .recent_events
                .iter()
                .filter(|event| event.message.contains("Spotify window state: minimized"))
                .count(),
            1,
            "an unchanged window state logs no new transition"
        );

        // Startup recovery: no records, no restore; a failed restore
        // queues the selective release retry; a clean one queues nothing.
        let mut state = build_state(base.clone(), test_settings());
        startup_recovery_with(&mut state, 1_000, |_| panic!("nothing to restore"));
        assert!(state.pending_actions.is_empty());
        let mut record = BackupRecord::new(7, 100, ProcessRole::Renderer, false);
        record.record_applied_cap(ProcessRole::Renderer, 16, false);
        state.active_caps.insert(7, record);
        startup_recovery_with(&mut state, 2_000, |_| (0, 1));
        assert_eq!(
            state.pending_actions,
            vec![(episode::Action::ReleaseAll, 2_000 + ACTION_RETRY_DELAY_MS)]
        );
        assert!(state
            .recent_events
            .back()
            .is_some_and(|event| event.message.contains("Startup recovery: 0 restored/gone, 1 pending.")));
        state.pending_actions.clear();
        startup_recovery_with(&mut state, 3_000, |_| (1, 0));
        assert!(state.pending_actions.is_empty());

        // The final restore after the loop runs once and reports pending.
        let restored = std::cell::Cell::new(0);
        shutdown_recovery_with(&mut state, |_| {
            restored.set(restored.get() + 1);
            (0, 1)
        });
        assert_eq!(restored.get(), 1);
        assert!(state
            .recent_events
            .back()
            .is_some_and(|event| event.message.contains("Shutdown recovery: 0 restored/gone, 1 pending.")));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn handlers_reconcile_immediately_without_waiting_for_the_poll() {
        let renderer_id = episode::ProcessId { pid: 2, creation_time: 100 };

        // Beacon: a focused-and-visible report releases the capped
        // episode inside the handler, not on the next monitor poll.
        let base = std::env::temp_dir().join(format!("mss-beacon-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(16));
        apply_window_state(&mut state, r#"{"focused":true,"visible":true}"#, now_ms());
        assert_eq!(state.policy.desired_cap(renderer_id), None);
        assert!(state.active_caps.is_empty(), "release landed in the handler");
        let _ = fs::remove_dir_all(&base);

        // Config: turning the minimized trigger off releases inside the
        // update, before any poll could observe the new settings.
        let base = std::env::temp_dir().join(format!("mss-config-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        update_config(&mut state, r#"{"optimizeWhenMinimized":false}"#)
            .expect("trigger change saves");
        assert_eq!(state.policy.desired_cap(renderer_id), None);
        assert!(state.active_caps.is_empty(), "release landed in the handler");
        let _ = fs::remove_dir_all(&base);

        // Manual set: the response already carries the capped target at
        // the manual value's bookkeeping — the policy desired the new
        // value during the handler (the pin itself is refused for the
        // fake instance, so the previous record stands and the retry is
        // queued, exactly as a refused pin on a real process would).
        let base = std::env::temp_dir().join(format!("mss-manual-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        let (status, _, payload) = api_action_with(
            &mut state,
            r#"{"action":"setManualCap","role":"Renderer","capMB":40}"#,
            |_| (0, 0),
        );
        assert_eq!(status, 200);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(40));
        assert!(
            payload.contains(r#""capped":true"#)
                && payload.contains(r#""manualCapMB":40"#)
                && payload.contains(r#""limitMB":16"#),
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

        // Manual clear: back to the automatic floor inside the handler,
        // and the response says so.
        let base = std::env::temp_dir().join(format!("mss-clear-now-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        state
            .settings
            .manual_role_caps
            .insert("Renderer".to_string(), 40);
        state.snapshot.captured_at_ms = now_ms();
        let now = state.snapshot.captured_at_ms;
        maybe_episode_optimize_with(&mut state, now, MemoryPressure::Normal, |_, _, _| Ok(()));
        assert_eq!(state.policy.desired_cap(renderer_id), Some(40));
        let (status, _, payload) = api_action_with(
            &mut state,
            r#"{"action":"clearManualCap","role":"Renderer"}"#,
            |_| (0, 0),
        );
        assert_eq!(status, 200);
        assert_eq!(state.policy.desired_cap(renderer_id), Some(16));
        assert!(
            payload.contains(r#""capped":true"#)
                && payload.contains(r#""manualCapMB":null"#),
            "response carries the automatic cap: {payload}"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn status_payload_reports_capped_manual_default_and_recycled_records() {
        let base = std::env::temp_dir().join(format!("mss-status-contract-{}-{}", std::process::id(), now_ms()));
        let mut state = capped_episode_state(&base);
        state
            .settings
            .manual_role_caps
            .insert("Renderer".to_string(), 40);
        // A utility row whose record belongs to another instance of the
        // same PID: not capped, and not counted.
        let mut utility = process_row(3, "spotify.exe --type=utility");
        utility.ppid = 1;
        state.snapshot.processes.push(utility);
        let mut recycled = BackupRecord::new(3, 999, ProcessRole::Utility, false);
        recycled.record_applied_cap(ProcessRole::Utility, 8, false);
        state.active_caps.insert(3, recycled);

        let payload = status_payload(&state);
        assert!(
            payload.contains(r#""found":true,"rootPid":1"#)
                && payload.contains(r#""windowState":"minimized""#),
            "spotify block: {payload}"
        );
        // Main: capped at its floor, no manual, default is the floor.
        assert!(
            payload.contains(
                r#""role":"Main""#
            ) && payload.contains(
                r#""capped":true,"manual":false,"included":true,"limitMB":16,"manualCapMB":null,"defaultCapMB":16"#
            ),
            "main target: {payload}"
        );
        // Renderer: capped, manual and default stay distinct fields.
        assert!(
            payload.contains(
                r#""capped":true,"manual":false,"included":true,"limitMB":16,"manualCapMB":40,"defaultCapMB":16"#
            ),
            "renderer target: {payload}"
        );
        // Utility: the recycled record neither caps nor counts.
        assert!(
            payload.contains(
                r#""capped":false,"manual":false,"included":true,"limitMB":null,"manualCapMB":null,"defaultCapMB":8"#
            ),
            "utility target: {payload}"
        );
        assert!(
            payload.contains(r#""cappedCount":2"#)
                && payload.contains(r#""cap":{"active":true,"cappedProcesses":2"#),
            "capped counts exclude the recycled record: {payload}"
        );
        let _ = fs::remove_dir_all(base);
    }
}
