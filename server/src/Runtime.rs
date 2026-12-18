//! Windows server runtime in Rust: adaptive working-set management, recovery, and a loopback-only API.
//! The UI contract intentionally mirrors the legacy Node.js server so the Custom App stays usable.

use memory_sentry_windows as windows;
use memory_sentry_core::{
    MemoryPressure, ProcessRole, DemandHistogram, MAX_CAP_MB, MIN_CAP_MB, pressure_level,
};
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
const MIN_MANUAL_CAP_MB: u32 = 8;
const MAX_MANUAL_CAP_MB: u32 = 512;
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
const TARGET_RETRY_DELAY_MS: u64 = 2500;
const TRIM_COOLDOWN_MS: u64 = 15_000;
const RECOVERY_HEADER: &str = "# Memory Sentry recovery records v2";
const APP_NAME: &str = "MemorySentryForSpicetify";
const LEGACY_APP_NAME: &str = "SpicetifyMemorySentry";
const CURRENT_SCHEMA_VERSION: u32 = 4;

#[derive(Clone, Debug)]
pub(crate) struct Settings {
    port: u16,
    token: String,
    enabled: bool,
    auto_optimize: bool,
    custom_mode: bool,
    hidden_delay_seconds: f64,
    refresh_interval_ms: u64,
    trim_to_cap: bool,
    optimize_when_background: bool,
    optimize_when_minimized: bool,
    optimize_when_hidden: bool,
    manual_role_caps: BTreeMap<String, u32>,
    auto_role_caps: BTreeMap<String, u32>,
    // Cross-session local usage telemetry: a per-identity busy-fraction score (0..=100) kept as an
    // EWMA so a rarely-used identity is already treated as Rare in the first minutes after launch,
    // before this session has its own samples. Keyed by identity (role + sub-label), NEVER a
    // PID. Local-only, never uploaded (see PRIVACY.md).
    usage_scores: BTreeMap<String, u32>,
    // Learned safe edge per identity: the lowest automatic ceiling that did not make the process
    // thrash. A thrash-relief increase records the new ceiling here, and the engine never descends
    // below it again, which is what prevents an 8 -> 16 -> 8 oscillation once the per-role floors are
    // gone. Keyed by identity, NEVER a PID. Local-only.
    safe_floors: BTreeMap<String, u32>,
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

fn win32_code(error: &memleash::Error) -> Option<u32> {
    let source = match error {
        memleash::Error::OpenProcess { source, .. } => source,
        memleash::Error::Win32 { source, .. } => source,
        _ => return None,
    };
    // windows::core::Error carries the Win32 code in the low word of its HRESULT.
    Some(source.code().0 as u32 & 0xFFFF)
}

/// Release a capped process back to the Windows default soft working-set limits.
/// A process that already exited (or whose PID was reused) is not an error: there
/// is nothing left to release, and the new process must not be touched.
pub(crate) fn release_record(record: &BackupRecord) -> Result<ReleaseOutcome, ReleaseError> {
    match memleash::release(process_id(record.pid, record.creation)) {
        Ok(()) => Ok(ReleaseOutcome::Released),
        Err(memleash::Error::PidReused { .. }) => Ok(ReleaseOutcome::PidReused),
        Err(error) if matches!(win32_code(&error), Some(87 | 1168)) => {
            Ok(ReleaseOutcome::ProcessGone)
        }
        Err(error) => Err(ReleaseError {
            access_denied: win32_code(&error) == Some(5),
            message: format!("Could not release PID {}: {error}", record.pid),
        }),
    }
}

#[derive(Clone, Debug)]
struct AdaptiveProfile {
    creation: u64,
    current_cap_mb: u32,
    demand: DemandHistogram,
    cpu_ewma: Option<u32>,
    last_floor_mb: u32,
    last_evaluated_snapshot_at_ms: u64,
    last_adjustment_at_ms: u64,
    last_reason: String,
    last_trim_at_ms: u64,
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
    adaptive_adjustments: u64,
    last_adaptive_adjustment_at: Option<String>,
}

pub(crate) struct AppState {
    settings_path: PathBuf,
    backup_path: PathBuf,
    log_path: PathBuf,
    settings: Settings,
    started_at: String,
    snapshot: windows::Snapshot,
    snapshot_ok: bool,
    snapshot_at_ms: u64,
    root_pid: Option<u32>,
    window_title: String,
    window_state: String,
    window_state_reason: String,
    hidden_since_ms: u64,
    // Last focus/visibility beacon from the dashboard renderer: whether it reported Spotify focused AND
    // on-screen, and when. Drives a foreground restore that outranks a transiently-unknown Win32
    // window_state. See CLIENT_STATE_FRESH_MS.
    client_foreground: bool,
    client_state_at_ms: u64,
    last_restore_attempt_at_ms: u64,
    last_memory_sample_at_ms: u64,
    last_status_request_ms: u64,
    active_caps: BTreeMap<u32, BackupRecord>,
    profiles: BTreeMap<u32, AdaptiveProfile>,
    target_retry_at_ms: BTreeMap<(u32, u64), u64>,
    page_fault_baselines: BTreeMap<(u32, u64), (u64, u64)>,
    cpu_baselines: BTreeMap<(u32, u64), (u64, u64)>,
    telemetry: Telemetry,
    recent_events: VecDeque<Event>,
    last_error: String,
    last_action: Option<LastAction>,
    shutdown_requested: bool,
    current_pressure: Option<MemoryPressure>,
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
        auto_optimize: true,
        custom_mode: false,
        hidden_delay_seconds: DEFAULT_HIDDEN_DELAY_SECONDS,
        refresh_interval_ms: DEFAULT_REFRESH_INTERVAL_MS,
        trim_to_cap: true,
        optimize_when_background: true,
        optimize_when_minimized: true,
        optimize_when_hidden: true,
        manual_role_caps: BTreeMap::new(),
        auto_role_caps: BTreeMap::new(),
        usage_scores: BTreeMap::new(),
        safe_floors: BTreeMap::new(),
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
        let class = spotify_profile().classify(cmd.unwrap_or(""), false, false);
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
            config: *class.config,
            metrics: None,
            is_foreground: false,
            is_audio: false,
        }
    }

    fn process_row(pid: u32, cmd: &str) -> windows::ProcessRow {
        row_from_scanned(scanned(pid, Some(cmd)))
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
        assert!(is_child_process_command("spotify.exe --type=renderer"));
        assert!(is_child_process_command("Spotify.exe --type = gpu-process"));
        assert!(!is_child_process_command("spotify.exe"));
        assert_eq!(spotify_profile().exe_name(), "Spotify.exe");
    }

    #[test]
    fn caps_are_keyed_by_identity_with_role_default_fallback() {
        assert_eq!(process_row(1, "spotify.exe --type=renderer --renderer-client-id=7").identity, "Renderer:#7");
        assert_eq!(process_row(2, "spotify.exe --type=utility --utility-sub-type=network.mojom.NetworkService").identity, "Utility:network");
        assert_eq!(process_row(3, "spotify.exe --type=utility").identity, "Utility");
        let row = process_row;
        let mut settings = test_settings();
        settings.auto_optimize = false;
        settings.manual_role_caps = BTreeMap::from([
            ("Renderer".to_string(), 40),
            ("Renderer:#7".to_string(), 80),
        ]);
        // The individually-pinned renderer keeps its own cap; a sibling falls back to the role default.
        let pinned = row(11, "spotify.exe --type=renderer --renderer-client-id=7");
        let sibling = row(12, "spotify.exe --type=renderer --renderer-client-id=3");
        assert_eq!(manual_cap_for_identity(&settings, &pinned.identity, ProcessRole::Renderer), Some(80));
        assert_eq!(manual_cap_for_identity(&settings, &sibling.identity, ProcessRole::Renderer), Some(40));
    }

    #[test]
    fn custom_pin_requires_exact_identity_match() {
        let row = |cmd: &str| process_row(1, cmd);
        let mut settings = test_settings();
        settings.custom_mode = true;
        settings.manual_role_caps = BTreeMap::from([("Renderer".to_string(), 40), ("Renderer:#7".to_string(), 90)]);
        // Only the exact identity is a pin; a bare-role default must not pin every sibling.
        assert_eq!(identity_pin_cap(&settings, &row("spotify.exe --type=renderer --renderer-client-id=7")), Some(90));
        assert_eq!(identity_pin_cap(&settings, &row("spotify.exe --type=renderer --renderer-client-id=3")), None);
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
    fn manual_defaults_match_each_role() {
        assert_eq!(ProcessRole::Main.manual_default_cap_mb(), 36);
        assert_eq!(ProcessRole::Audio.manual_default_cap_mb(), 36);
        assert_eq!(ProcessRole::Gpu.manual_default_cap_mb(), 28);
        assert_eq!(ProcessRole::Renderer.manual_default_cap_mb(), 28);
        assert_eq!(ProcessRole::Utility.manual_default_cap_mb(), 24);
        assert_eq!(ProcessRole::Helper.manual_default_cap_mb(), 24);
        assert_eq!(ProcessRole::Crashpad.manual_default_cap_mb(), 16);
    }

    #[test]
    fn background_delay_is_shared_by_automatic_and_manual_management() {
        assert!(!background_delay_elapsed(0, 10_000, 2.0));
        assert!(!background_delay_elapsed(10_000, 11_999, 2.0));
        assert!(background_delay_elapsed(10_000, 12_000, 2.0));
        assert!(background_delay_elapsed(10_000, 15_000, 2.0));
        // Sub-second delays are now supported (the dashboard exposes a half-step slider).
        assert!(!background_delay_elapsed(10_000, 10_499, 0.5));
        assert!(background_delay_elapsed(10_000, 10_500, 0.5));
    }

    #[test]
    fn managed_limits_are_active_only_outside_the_foreground() {
        let settings = test_settings();
        assert!(should_manage_limits(&settings, "minimized"));
        assert!(should_manage_limits(&settings, "hidden"));
        assert!(should_manage_limits(&settings, "background-visible"));
        assert!(!should_manage_limits(&settings, "foreground"));
        assert!(!should_manage_limits(&settings, "window-not-found"));
    }

    #[test]
    fn an_unreadable_window_state_never_restarts_the_background_wait() {
        assert!(window_state_is_unknown("window-not-found"));
        assert!(window_state_is_unknown("not-detected"));
        assert!(!window_state_is_unknown("hidden"));
        assert!(!window_state_is_unknown("minimized"));
        assert!(!window_state_is_unknown("foreground"));

        let base = std::env::temp_dir().join(format!(
            "mss-unknown-window-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let mut settings = test_settings();
        settings.optimize_when_background = false;
        settings.optimize_when_minimized = false;
        let mut state = build_state(base.clone(), settings);
        state.window_state = "window-not-found".to_string();
        state.hidden_since_ms = 10_000;
        maybe_auto_optimize(&mut state, 12_000);
        assert_eq!(state.hidden_since_ms, 10_000);

        state.settings.auto_optimize = false;
        maybe_auto_optimize(&mut state, 13_000);
        assert_eq!(state.hidden_since_ms, 10_000);

        state.window_state = "foreground".to_string();
        maybe_auto_optimize(&mut state, 14_000);
        assert_eq!(state.hidden_since_ms, 0);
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
    fn role_cap_parser_keeps_only_known_roles_and_valid_limits() {
        let serialized = r#"{"manualRoleCaps":["Renderer:52","Main:7","Unknown:40","Audio:512"]}"#;
        let caps = parse_manual_role_caps(serialized);
        assert_eq!(caps.len(), 2);
        assert_eq!(caps.get("Renderer"), Some(&52));
        assert_eq!(caps.get("Audio"), Some(&512));
    }

    #[test]
    fn usage_score_parser_keeps_known_identities_and_valid_scores() {
        // Identity may itself contain ':' (e.g. Renderer:#7), so the score is the LAST segment.
        let serialized = r#"{"usageScores":["Main:65","Renderer:#3:12","Unknown:40","GPU:101","Audio:notanumber","Utility:0"]}"#;
        let scores = parse_usage_scores(serialized);
        assert_eq!(scores.get("Main"), Some(&65));
        assert_eq!(scores.get("Renderer:#3"), Some(&12));
        assert_eq!(scores.get("Utility"), Some(&0));
        // Unknown role, a score over 100, and a non-numeric score are all dropped.
        assert!(!scores.contains_key("Unknown"));
        assert!(!scores.contains_key("GPU"));
        assert!(!scores.contains_key("Audio"));
        assert_eq!(scores.len(), 3);
    }

    #[test]
    fn safe_floor_parser_keeps_known_identities_and_valid_caps() {
        // Identity may contain ':' (e.g. Renderer:#7), so the cap is the LAST segment. Values below
        // the absolute floor or above the automatic cap range are dropped.
        let serialized = r#"{"safeFloors":["Main:12","Renderer:#3:20","Unknown:40","GPU:3","Audio:65","Utility:notanumber"]}"#;
        let floors = parse_safe_floors(serialized);
        assert_eq!(floors.get("Main"), Some(&12));
        assert_eq!(floors.get("Renderer:#3"), Some(&20));
        assert!(!floors.contains_key("Unknown"));
        assert!(!floors.contains_key("GPU"));
        assert!(!floors.contains_key("Audio"));
        assert!(!floors.contains_key("Utility"));
        assert_eq!(floors.len(), 2);
    }

    #[test]
    fn role_override_is_reused_when_a_new_pid_replaces_an_old_process() {
        let mut settings = test_settings();
        settings.auto_optimize = false;
        settings.manual_role_caps = BTreeMap::from([("Renderer".to_string(), 52)]);
        let restarted_process = process_row(99, "spotify.exe --type=renderer");

        assert_eq!(
            manual_cap_for_identity(&settings, &restarted_process.identity, ProcessRole::Renderer),
            Some(52)
        );
        settings.manual_role_caps.clear();
        assert_eq!(
            manual_cap_for_identity(&settings, &restarted_process.identity, ProcessRole::Renderer),
            None
        );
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
        update_config(&mut state, r#"{"enabled":false}"#)
            .expect("plugin should disable with no active process caps");
        assert!(!state.settings.enabled);
        assert!(public_config(&state.settings).contains("\"enabled\":false"));
        let persisted =
            load_settings(&state.settings_path).expect("disabled setting should persist");
        assert!(!persisted.enabled);
        assert!(set_manual_cap(&mut state, "{}").is_err());
        assert!(clear_manual_cap(&mut state, "{}").is_err());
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
        settings.auto_optimize = false;
        settings.manual_role_caps.insert("Renderer".to_string(), 52);
        settings.safe_floors.insert("Renderer:#7".to_string(), 20);
        write_settings(&path, &settings).expect("settings should be written");
        let loaded = load_settings(&path).expect("settings should load");
        assert_eq!(loaded.manual_role_caps.get("Renderer"), Some(&52));
        assert_eq!(loaded.safe_floors.get("Renderer:#7"), Some(&20));
        assert!(!loaded.enabled);
        assert!(!loaded.auto_optimize);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn status_payload_exposes_the_per_process_fault_rate() {
        let mut settings = test_settings();
        settings.enabled = false;
        settings.auto_optimize = false;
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
        // The engine consumes the rate, not the delta, so the debug surface must report the same
        // number: this is what a real-machine calibration of the thrash threshold reads.
        assert!(
            payload.contains("\"pageFaultsPerSec\":15.500"),
            "payload must expose the per-process fault rate: {payload}"
        );
        assert!(
            payload.contains("\"demandP95MB\":null"),
            "payload must expose the demand percentile slot: {payload}"
        );
        assert!(
            payload.contains("\"minimumCapMB\":4"),
            "payload must expose the effective floor: {payload}"
        );
    }
}
