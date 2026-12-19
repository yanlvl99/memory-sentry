//! Pure episode policy: one trim per background episode, no learning. The
//! cap reconciles inside the episode (pressure escalation, state change, a
//! manual limit edited mid-episode) without ever trimming twice.
//!
//! The caller feeds observations (window state, memory pressure, classified
//! processes, current time) and executes the returned actions. This module
//! does no I/O and owns no clock, so every invariant is unit-testable.
//!
//! Design: after the background delay, each process is trimmed once and, when
//! pressure calls for it, capped at its role floor. Pressure only ever
//! tightens the cap inside an episode (a cap-only escalation, never a second
//! trim); returning to the foreground, an unknown window state, or disabling
//! the product releases everything; at server startup the caller emits
//! `Action::ReleaseAll` the same way, so no cap survives a restart. A
//! process with an active audio session is never trimmed or capped, and is
//! released if audio starts mid-episode. A manual per-role limit only sets
//! the cap value when the trigger and pressure already call for a cap; it
//! is never a reason to cap outside that rule, so a visible window and
//! plentiful memory stay trim-only even for a pinned role.
//!
//! Execution failures do not come back here: the policy advances its
//! bookkeeping when it emits an action and never re-emits it, so retrying a
//! failed trim, cap, or release — and keeping the recovery records that make
//! that possible — is the caller's job.
//!
//! Role floors are provisional starting points for pilot calibration, not
//! measured values. The audio floor follows the field observation that
//! roughly 36 MB keeps playback intact and only slows track preload.

use std::collections::{BTreeMap, BTreeSet};

use crate::{MemoryPressure, ProcessRole, MIN_CAP_MB};

/// Provisional background delay before the episode action, to be calibrated.
pub(crate) const PROVISIONAL_BACKGROUND_DELAY_MS: u64 = 2_000;

/// Window state as observed by the caller. `VisibleBackground` is the
/// unfocused-but-visible window; minimized and tray are their own states.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowState {
    Foreground,
    VisibleBackground,
    Minimized,
    Tray,
    Unknown,
}

/// Which background states start an episode. At least one must be selected;
/// there is no aggressiveness mode or slider on top of this. The triggers are
/// not interchangeable: unfocus means the window is still visible, so the
/// automatic action there is trim-only, while minimize and tray mean the
/// window is hidden and the role-floor cap applies. Fields are private so
/// the at-least-one invariant cannot be broken after construction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Triggers {
    on_minimize: bool,
    on_unfocus: bool,
    on_tray: bool,
}

impl Triggers {
    /// `None` when nothing is selected: an episode policy with no trigger is
    /// invalid configuration, and the caller decides the fallback.
    pub fn new(on_minimize: bool, on_unfocus: bool, on_tray: bool) -> Option<Self> {
        (on_minimize || on_unfocus || on_tray).then_some(Self {
            on_minimize,
            on_unfocus,
            on_tray,
        })
    }

    /// Minimized window: hidden, so trim plus the role-floor cap.
    #[cfg(test)]
    fn on_minimize(self) -> bool {
        self.on_minimize
    }

    /// Visible but unfocused window: automatic action is trim-only.
    #[cfg(test)]
    fn on_unfocus(self) -> bool {
        self.on_unfocus
    }

    /// Hidden in the tray: trim plus the role-floor cap.
    #[cfg(test)]
    fn on_tray(self) -> bool {
        self.on_tray
    }

    pub fn includes(self, state: WindowState) -> bool {
        match state {
            WindowState::VisibleBackground => self.on_unfocus,
            WindowState::Minimized => self.on_minimize,
            WindowState::Tray => self.on_tray,
            WindowState::Foreground | WindowState::Unknown => false,
        }
    }
}

impl Default for Triggers {
    fn default() -> Self {
        Self {
            on_minimize: true,
            on_unfocus: true,
            on_tray: true,
        }
    }
}

/// User configuration. Manual limits are per role, never per process: roles
/// are stable across restarts, process identities are not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub triggers: Triggers,
    pub background_delay_ms: u64,
    manual_caps_mb: [Option<u32>; 7],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            triggers: Triggers::default(),
            background_delay_ms: PROVISIONAL_BACKGROUND_DELAY_MS,
            manual_caps_mb: [None; 7],
        }
    }
}

impl Config {
    /// Builds a configuration without manual limits; add them with
    /// `with_manual_cap`. Exists so callers outside the crate never need
    /// struct-update syntax over the private manual-limit storage.
    pub fn new(enabled: bool, triggers: Triggers, background_delay_ms: u64) -> Self {
        Self {
            enabled,
            triggers,
            background_delay_ms,
            manual_caps_mb: [None; 7],
        }
    }

    /// Whether this configuration starts an episode in `window`.
    pub fn triggered(&self, window: WindowState) -> bool {
        self.enabled && self.triggers.includes(window)
    }

    /// Sets or clears the manual limit for a role. Values below the technical
    /// floor are raised to it, so a manual limit can never be degenerate. The
    /// manual value replaces the automatic floor whenever a cap applies; it
    /// never makes a cap apply where the rule says trim-only.
    pub fn with_manual_cap(mut self, role: ProcessRole, cap_mb: Option<u32>) -> Self {
        self.manual_caps_mb[role_index(role)] = cap_mb.map(|cap| cap.max(MIN_CAP_MB));
        self
    }

    pub(crate) fn manual_cap_mb(&self, role: ProcessRole) -> Option<u32> {
        self.manual_caps_mb[role_index(role)]
    }
}

fn role_index(role: ProcessRole) -> usize {
    match role {
        ProcessRole::Main => 0,
        ProcessRole::Gpu => 1,
        ProcessRole::Renderer => 2,
        ProcessRole::Utility => 3,
        ProcessRole::Crashpad => 4,
        ProcessRole::Helper => 5,
        ProcessRole::Audio => 6,
    }
}

/// Provisional automatic floor per role under normal pressure.
pub fn provisional_floor_mb(role: ProcessRole) -> u32 {
    match role {
        ProcessRole::Main | ProcessRole::Renderer => 16,
        ProcessRole::Gpu => 12,
        ProcessRole::Utility | ProcessRole::Helper => 8,
        ProcessRole::Crashpad => 4,
        ProcessRole::Audio => 36,
    }
}

/// Provisional minimum floor per role when memory is scarce. Housekeeping
/// roles drop furthest; audio keeps enough for playback preload.
pub(crate) fn provisional_minimum_floor_mb(role: ProcessRole) -> u32 {
    match role {
        ProcessRole::Main | ProcessRole::Renderer | ProcessRole::Gpu => 8,
        ProcessRole::Utility | ProcessRole::Helper | ProcessRole::Crashpad => 4,
        ProcessRole::Audio => 25,
    }
}

/// How tight automatic caps are in this episode. Only ever moves toward
/// `Minimum` while the episode lasts, so pressure flapping cannot cycle caps.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum CapLevel {
    None,
    Floor,
    Minimum,
}

fn cap_level(pressure: MemoryPressure) -> CapLevel {
    match pressure {
        // Plenty of memory: trim once, no hard cap to refault against.
        MemoryPressure::High => CapLevel::None,
        MemoryPressure::Normal => CapLevel::Floor,
        MemoryPressure::Low => CapLevel::Minimum,
    }
}

fn automatic_cap_mb(role: ProcessRole, level: CapLevel) -> Option<u32> {
    match level {
        CapLevel::None => None,
        CapLevel::Floor => Some(provisional_floor_mb(role)),
        CapLevel::Minimum => Some(provisional_minimum_floor_mb(role)),
    }
}

/// Action order when memory is scarce: housekeeping roles first, so if the
/// caller stops or fails mid-batch, the expendable processes were already
/// acted on and audio is last.
fn housekeeping_order(role: ProcessRole) -> usize {
    match role {
        ProcessRole::Crashpad => 0,
        ProcessRole::Helper => 1,
        ProcessRole::Utility => 2,
        ProcessRole::Gpu => 3,
        ProcessRole::Renderer => 4,
        ProcessRole::Main => 5,
        ProcessRole::Audio => 6,
    }
}

/// One process instance: PID plus creation time. Mirrors the shape the
/// caller already validates before mutating a process, without the Core
/// depending on the platform library. A recycled PID with a different
/// creation time is a different instance.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ProcessId {
    pub pid: u32,
    pub creation_time: u64,
}

/// One classified process in an observation. `id` is the episode
/// bookkeeping key and must not repeat within an observation.
/// Configuration never keys on it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Process {
    pub id: ProcessId,
    pub role: ProcessRole,
    pub audio_active: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Observation<'a> {
    pub now_ms: u64,
    pub window: WindowState,
    pub pressure: MemoryPressure,
    pub processes: &'a [Process],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Trim {
        id: ProcessId,
    },
    TrimAndCap {
        id: ProcessId,
        cap_mb: u32,
    },
    /// Cap without trimming: pressure escalation or a state change after the
    /// episode's single trim already happened.
    Cap {
        id: ProcessId,
        cap_mb: u32,
    },
    Release {
        id: ProcessId,
    },
    ReleaseAll,
}

#[derive(Default)]
struct Episode {
    pending_since_ms: Option<u64>,
    level: Option<CapLevel>,
    trimmed: BTreeSet<ProcessId>,
    /// Cap currently applied per process, so a desired-cap change (pressure
    /// escalation, manual limit edited mid-episode) reconciles exactly.
    capped: BTreeMap<ProcessId, u32>,
}

pub struct Policy {
    config: Config,
    episode: Episode,
}

impl Policy {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            episode: Episode::default(),
        }
    }

    /// Replaces the configuration without disturbing a running episode: the
    /// pending delay, the single trim, and applied caps all carry over. The
    /// new configuration reconciles on the next observation — disabling, or
    /// deselecting the trigger for the current window state, releases
    /// everything then; a manual limit added, changed, or cleared moves
    /// already-capped processes to the newly desired cap (or releases them
    /// when none applies anymore), never with a second trim and never
    /// leaving the old value behind. A changed delay applies to the pending
    /// episode's original start time.
    pub fn set_config(&mut self, config: Config) {
        self.config = config;
    }

    /// Cap this episode currently wants on `id`, if any. The caller uses it
    /// to retry a failed cap only while the same value is still desired;
    /// a changed desire reconciles through `observe` instead.
    pub fn desired_cap(&self, id: ProcessId) -> Option<u32> {
        self.episode.capped.get(&id).copied()
    }

    /// Release caps on processes now playing audio without a full
    /// observation, for passes where the caller's process list is too
    /// stale to feed as targets but a release can only lift a limit.
    /// Bookkeeping drops the released caps, so a later observation does
    /// not re-emit them and a stopped session can cap again.
    pub fn release_active_audio(&mut self, processes: &[Process]) -> Vec<Action> {
        processes
            .iter()
            .filter(|process| process.audio_active)
            .filter(|process| self.episode.capped.remove(&process.id).is_some())
            .map(|process| Action::Release { id: process.id })
            .collect()
    }

    /// Forget every applied cap after the caller released them outside the
    /// policy (an installer shutdown request that only partly succeeded and
    /// left the server running). The episode and its single trim stand, so
    /// the next observation re-applies a still-desired cap as `Cap`, never
    /// a second trim, instead of believing a released cap is still on.
    pub fn forget_caps(&mut self) {
        self.episode.capped.clear();
    }

    pub fn observe(&mut self, observation: Observation<'_>) -> Vec<Action> {
        let triggered = self.config.enabled && self.config.triggers.includes(observation.window);
        if !triggered {
            // Foreground, unknown, unselected state, or disabled: release
            // whatever this episode capped and forget the episode.
            let had_caps = !self.episode.capped.is_empty();
            self.episode = Episode::default();
            return if had_caps {
                vec![Action::ReleaseAll]
            } else {
                Vec::new()
            };
        }

        let since = *self
            .episode
            .pending_since_ms
            .get_or_insert(observation.now_ms);
        // The delay gates only the first action. Once the episode has acted,
        // a lengthened delay or a clock stepping backwards must not block
        // releasing active audio or reconciling caps.
        if self.episode.level.is_none()
            && observation.now_ms.saturating_sub(since) < self.config.background_delay_ms
        {
            return Vec::new();
        }

        // Tighten-only pressure level for the whole episode.
        let level = self
            .episode
            .level
            .map_or(cap_level(observation.pressure), |current| {
                current.max(cap_level(observation.pressure))
            });
        self.episode.level = Some(level);

        // A capped process absent from the observation is released, not
        // forgotten: the policy applied that cap, and silently dropping the
        // bookkeeping would strand it with no later release. Trimmed-only
        // processes leave no residue and are simply forgotten; a recycled
        // id returning later is a different instance and acts again.
        let present: BTreeSet<ProcessId> = observation.processes.iter().map(|p| p.id).collect();
        let mut actions = Vec::new();
        self.episode.capped.retain(|id, _| {
            let keep = present.contains(id);
            if !keep {
                actions.push(Action::Release { id: *id });
            }
            keep
        });
        self.episode.trimmed.retain(|id| present.contains(id));

        let visible = observation.window == WindowState::VisibleBackground;
        // Under scarcity the action order is part of the contract:
        // housekeeping first. Otherwise observation order stands.
        let mut ordered: Vec<&Process> = observation.processes.iter().collect();
        if level == CapLevel::Minimum {
            ordered.sort_by_key(|process| housekeeping_order(process.role));
        }
        for process in ordered {
            if process.audio_active {
                // Active audio is untouchable; if it started after a cap,
                // that cap comes off now.
                if self.episode.capped.remove(&process.id).is_some() {
                    actions.push(Action::Release { id: process.id });
                }
                continue;
            }

            // A new cap applies only when the rule calls for one right now:
            // hidden window and current pressure below plentiful. The
            // episode level alone never births a cap into plentiful memory
            // (it may be stale, or set while the tree was empty). A cap
            // already applied keeps or tightens by the episode level and
            // does not loosen when pressure recovers. A manual limit only
            // sets the value; it never caps a visible window or plentiful
            // memory.
            let already_capped = self.episode.capped.contains_key(&process.id);
            let desired_cap = if visible
                || (!already_capped && observation.pressure == MemoryPressure::High)
            {
                None
            } else {
                automatic_cap_mb(process.role, level)
                    .map(|automatic| self.config.manual_cap_mb(process.role).unwrap_or(automatic))
            };

            if !self.episode.trimmed.contains(&process.id) {
                self.episode.trimmed.insert(process.id);
                match desired_cap {
                    Some(cap_mb) => {
                        self.episode.capped.insert(process.id, cap_mb);
                        actions.push(Action::TrimAndCap {
                            id: process.id,
                            cap_mb,
                        });
                    }
                    None => actions.push(Action::Trim { id: process.id }),
                }
            } else if let Some(&applied_mb) = self.episode.capped.get(&process.id) {
                match desired_cap {
                    // Became visible, or the manual limit was cleared where
                    // no automatic cap applies: the cap comes off, trim stands.
                    None => {
                        self.episode.capped.remove(&process.id);
                        actions.push(Action::Release { id: process.id });
                    }
                    // Desired cap moved — pressure escalation, or a manual
                    // limit edited mid-episode: reconcile to the new value,
                    // never trim again, never leave the old value behind.
                    // Automatic pressure alone can only tighten this, since
                    // the episode level never loosens.
                    Some(cap_mb) if cap_mb != applied_mb => {
                        self.episode.capped.insert(process.id, cap_mb);
                        actions.push(Action::Cap {
                            id: process.id,
                            cap_mb,
                        });
                    }
                    Some(_) => {}
                }
            } else if let Some(cap_mb) = desired_cap {
                // Trimmed earlier without a cap (plenty of memory, or
                // visible); now a cap applies. Cap only, no second trim.
                self.episode.capped.insert(process.id, cap_mb);
                actions.push(Action::Cap {
                    id: process.id,
                    cap_mb,
                });
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLES: [ProcessRole; 7] = [
        ProcessRole::Main,
        ProcessRole::Gpu,
        ProcessRole::Renderer,
        ProcessRole::Utility,
        ProcessRole::Crashpad,
        ProcessRole::Helper,
        ProcessRole::Audio,
    ];

    fn id(pid: u32) -> ProcessId {
        ProcessId {
            pid,
            creation_time: 100,
        }
    }

    fn process(pid: u32, role: ProcessRole) -> Process {
        Process {
            id: id(pid),
            role,
            audio_active: false,
        }
    }

    fn observe(
        policy: &mut Policy,
        now_ms: u64,
        window: WindowState,
        pressure: MemoryPressure,
        processes: &[Process],
    ) -> Vec<Action> {
        policy.observe(Observation {
            now_ms,
            window,
            pressure,
            processes,
        })
    }

    /// Policy already past the delay in a minimized episode.
    fn acted(
        config: Config,
        pressure: MemoryPressure,
        processes: &[Process],
    ) -> (Policy, Vec<Action>) {
        let mut policy = Policy::new(config);
        assert!(observe(&mut policy, 0, WindowState::Minimized, pressure, processes).is_empty());
        let actions = observe(
            &mut policy,
            PROVISIONAL_BACKGROUND_DELAY_MS,
            WindowState::Minimized,
            pressure,
            processes,
        );
        (policy, actions)
    }

    #[test]
    fn no_trigger_selected_is_invalid() {
        assert_eq!(Triggers::new(false, false, false), None);
        assert!(Triggers::new(true, false, false).is_some());
        assert!(Triggers::new(false, true, false).is_some());
        assert!(Triggers::new(false, false, true).is_some());
    }

    #[test]
    fn delay_gates_the_episode_action() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        assert!(observe(
            &mut policy,
            1_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert!(observe(
            &mut policy,
            2_999,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn returning_before_the_delay_cancels_the_episode() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            0,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes,
        );
        assert!(observe(
            &mut policy,
            500,
            WindowState::Foreground,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        // A later episode starts its own delay from scratch.
        assert!(observe(
            &mut policy,
            10_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert!(observe(
            &mut policy,
            11_999,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn one_trim_per_episode_and_no_repeated_actions() {
        let processes = [
            process(1, ProcessRole::Renderer),
            process(2, ProcessRole::Gpu),
        ];
        let (mut policy, first) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(first.len(), 2);
        for now in [3_000, 10_000, 60_000] {
            assert!(observe(
                &mut policy,
                now,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            )
            .is_empty());
        }
    }

    #[test]
    fn pressure_modulates_the_floor_monotonically() {
        for role in ROLES {
            let processes = [process(1, role)];
            let (_, high) = acted(Config::default(), MemoryPressure::High, &processes);
            assert_eq!(high, vec![Action::Trim { id: id(1) }], "{role:?} high");
            let (_, normal) = acted(Config::default(), MemoryPressure::Normal, &processes);
            assert_eq!(
                normal,
                vec![Action::TrimAndCap {
                    id: id(1),
                    cap_mb: provisional_floor_mb(role)
                }],
                "{role:?} normal"
            );
            let (_, low) = acted(Config::default(), MemoryPressure::Low, &processes);
            assert_eq!(
                low,
                vec![Action::TrimAndCap {
                    id: id(1),
                    cap_mb: provisional_minimum_floor_mb(role)
                }],
                "{role:?} low"
            );
            assert!(provisional_minimum_floor_mb(role) <= provisional_floor_mb(role));
        }
    }

    #[test]
    fn pressure_worsening_escalates_the_cap_without_retrimming() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, first) = acted(Config::default(), MemoryPressure::High, &processes);
        assert_eq!(first, vec![Action::Trim { id: id(1) }]);
        // Plenty -> normal: cap appears, no second trim.
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 16
            }]
        );
        // Normal -> scarce: cap tightens to the minimum floor.
        assert_eq!(
            observe(
                &mut policy,
                6_000,
                WindowState::Minimized,
                MemoryPressure::Low,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 8
            }]
        );
        // Pressure recovering does not loosen or cycle inside the episode.
        assert!(observe(
            &mut policy,
            7_000,
            WindowState::Minimized,
            MemoryPressure::High,
            &processes
        )
        .is_empty());
        assert!(observe(
            &mut policy,
            8_000,
            WindowState::Minimized,
            MemoryPressure::Low,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn visible_background_trims_only() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            0,
            WindowState::VisibleBackground,
            MemoryPressure::Low,
            &processes,
        );
        assert_eq!(
            observe(
                &mut policy,
                2_000,
                WindowState::VisibleBackground,
                MemoryPressure::Low,
                &processes
            ),
            vec![Action::Trim { id: id(1) }]
        );
        // Minimizing later in the same episode adds the cap, no second trim.
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::Low,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 8
            }]
        );
        // Back to visible: the automatic cap comes off.
        assert_eq!(
            observe(
                &mut policy,
                4_000,
                WindowState::VisibleBackground,
                MemoryPressure::Low,
                &processes
            ),
            vec![Action::Release { id: id(1) }]
        );
        // The release is not repeated, and minimizing again reapplies the
        // cap without a second trim.
        assert!(observe(
            &mut policy,
            5_000,
            WindowState::VisibleBackground,
            MemoryPressure::Low,
            &processes
        )
        .is_empty());
        assert_eq!(
            observe(
                &mut policy,
                6_000,
                WindowState::Minimized,
                MemoryPressure::Low,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 8
            }]
        );
    }

    #[test]
    fn active_audio_is_never_touched() {
        let mut audio = process(1, ProcessRole::Audio);
        audio.audio_active = true;
        let processes = [audio, process(2, ProcessRole::Renderer)];
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::Low, &processes);
        assert_eq!(
            actions,
            vec![Action::TrimAndCap {
                id: id(2),
                cap_mb: 8
            }]
        );
        // Still nothing while it keeps playing, in any pressure.
        assert!(observe(
            &mut policy,
            5_000,
            WindowState::Minimized,
            MemoryPressure::Low,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn audio_starting_mid_episode_releases_its_cap() {
        let mut root = process(1, ProcessRole::Main);
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &[root]);
        root.role = ProcessRole::Audio;
        root.audio_active = true;
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[root]
            ),
            vec![Action::Release { id: id(1) }]
        );
        // And it stays untouched while playing.
        assert!(observe(
            &mut policy,
            6_000,
            WindowState::Minimized,
            MemoryPressure::Low,
            &[root]
        )
        .is_empty());
    }

    #[test]
    fn foreground_unknown_and_disabled_release_everything() {
        let processes = [process(1, ProcessRole::Renderer)];
        for window in [WindowState::Foreground, WindowState::Unknown] {
            let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
            assert_eq!(
                observe(
                    &mut policy,
                    5_000,
                    window,
                    MemoryPressure::Normal,
                    &processes
                ),
                vec![Action::ReleaseAll],
                "{window:?}"
            );
            // No residual cap: repeating the state releases nothing more.
            assert!(observe(
                &mut policy,
                6_000,
                window,
                MemoryPressure::Normal,
                &processes
            )
            .is_empty());
        }

        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        policy.set_config(Config {
            enabled: false,
            ..Config::default()
        });
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::ReleaseAll]
        );
        // Disabled stays quiet, and re-enabling starts a fresh episode.
        assert!(observe(
            &mut policy,
            6_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        policy.set_config(Config::default());
        assert!(observe(
            &mut policy,
            10_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert_eq!(
            observe(
                &mut policy,
                12_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn set_config_preserves_the_episode_and_reconciles() {
        let processes = [process(1, ProcessRole::Renderer)];
        // Pending delay is not restarted by a configuration change.
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            0,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes,
        );
        policy.set_config(Config::default());
        assert_eq!(
            observe(
                &mut policy,
                2_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
        // Same configuration again: no repeated trim, no cap churn.
        policy.set_config(Config::default());
        assert!(observe(
            &mut policy,
            3_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        // Manual limit added mid-episode moves the applied cap, no re-trim.
        policy.set_config(Config::default().with_manual_cap(ProcessRole::Renderer, Some(48)));
        assert_eq!(
            observe(
                &mut policy,
                4_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 48
            }]
        );
        // Changed manual value reconciles the same way.
        policy.set_config(Config::default().with_manual_cap(ProcessRole::Renderer, Some(24)));
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 24
            }]
        );
        // Cleared manual limit falls back to the automatic floor, leaving
        // no residual manual value behind.
        policy.set_config(Config::default());
        assert_eq!(
            observe(
                &mut policy,
                6_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 16
            }]
        );
        // Deselecting the trigger for the current state releases everything.
        policy.set_config(Config {
            triggers: Triggers::new(false, true, true).unwrap(),
            ..Config::default()
        });
        assert_eq!(
            observe(
                &mut policy,
                7_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn manual_limit_never_caps_a_visible_window() {
        let config = Config::default().with_manual_cap(ProcessRole::Renderer, Some(48));
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config);
        observe(
            &mut policy,
            0,
            WindowState::VisibleBackground,
            MemoryPressure::Normal,
            &processes,
        );
        // Visible is trim-only even for a manually pinned role.
        assert_eq!(
            observe(
                &mut policy,
                2_000,
                WindowState::VisibleBackground,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Trim { id: id(1) }]
        );
        // Minimizing caps at the manual value, no second trim.
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 48
            }]
        );
        // Back to visible releases the manual cap too.
        assert_eq!(
            observe(
                &mut policy,
                4_000,
                WindowState::VisibleBackground,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Release { id: id(1) }]
        );
        assert!(observe(
            &mut policy,
            5_000,
            WindowState::VisibleBackground,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn unselected_trigger_never_acts_and_releases() {
        let config = Config {
            triggers: Triggers::new(true, false, false).unwrap(),
            ..Config::default()
        };
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config);
        observe(
            &mut policy,
            0,
            WindowState::VisibleBackground,
            MemoryPressure::Low,
            &processes,
        );
        assert!(observe(
            &mut policy,
            10_000,
            WindowState::VisibleBackground,
            MemoryPressure::Low,
            &processes
        )
        .is_empty());
        observe(
            &mut policy,
            20_000,
            WindowState::Tray,
            MemoryPressure::Low,
            &processes,
        );
        assert!(observe(
            &mut policy,
            30_000,
            WindowState::Tray,
            MemoryPressure::Low,
            &processes
        )
        .is_empty());

        let (mut policy, _) = acted(config, MemoryPressure::Normal, &processes);
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::VisibleBackground,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn manual_role_limit_sets_the_cap_value() {
        let config = Config::default().with_manual_cap(ProcessRole::Renderer, Some(48));
        let processes = [process(1, ProcessRole::Renderer)];
        // Plentiful memory is trim-only even for a manually pinned role:
        // the manual limit is the cap value, never a reason to cap.
        let (_, actions) = acted(config, MemoryPressure::High, &processes);
        assert_eq!(actions, vec![Action::Trim { id: id(1) }]);
        // When a cap applies, the manual value replaces the automatic floor
        // at normal and scarce pressure alike.
        for pressure in [MemoryPressure::Normal, MemoryPressure::Low] {
            let (_, actions) = acted(config, pressure, &processes);
            assert_eq!(
                actions,
                vec![Action::TrimAndCap {
                    id: id(1),
                    cap_mb: 48
                }],
                "{pressure:?}"
            );
        }
        // Escalation never tightens a manual cap.
        let (mut policy, _) = acted(config, MemoryPressure::Normal, &processes);
        assert!(observe(
            &mut policy,
            5_000,
            WindowState::Minimized,
            MemoryPressure::Low,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn manual_limit_is_per_role_and_clamped() {
        // Distinct value per role: a swapped table index cannot pass.
        let mut config = Config::default();
        for (index, role) in ROLES.iter().enumerate() {
            config = config.with_manual_cap(*role, Some(41 + index as u32));
        }
        for (index, role) in ROLES.iter().enumerate() {
            assert_eq!(
                config.manual_cap_mb(*role),
                Some(41 + index as u32),
                "{role:?}"
            );
        }
        // Clearing one role leaves every other role's limit standing.
        let cleared = config.with_manual_cap(ProcessRole::Gpu, None);
        for (index, role) in ROLES.iter().enumerate() {
            let expected = (*role != ProcessRole::Gpu).then_some(41 + index as u32);
            assert_eq!(cleared.manual_cap_mb(*role), expected, "{role:?}");
        }
        // Below the technical floor clamps up to it.
        let clamped = Config::default().with_manual_cap(ProcessRole::Renderer, Some(1));
        assert_eq!(
            clamped.manual_cap_mb(ProcessRole::Renderer),
            Some(MIN_CAP_MB)
        );
    }

    #[test]
    fn same_pid_with_a_new_creation_time_is_a_new_instance() {
        let old = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &old);
        // The PID was recycled: same pid, different creation time. The old
        // instance's cap is released and the new one gets its own action.
        let recycled = [Process {
            id: ProcessId {
                pid: 1,
                creation_time: 200,
            },
            role: ProcessRole::Renderer,
            audio_active: false,
        }];
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &recycled
            ),
            vec![
                Action::Release { id: id(1) },
                Action::TrimAndCap {
                    id: recycled[0].id,
                    cap_mb: 16
                },
            ]
        );
    }

    #[test]
    fn release_active_audio_without_observation_drops_the_cap() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(policy.desired_cap(id(1)), Some(16));
        // Inactive audio releases nothing and keeps the desired cap.
        assert!(policy.release_active_audio(&processes).is_empty());
        assert_eq!(policy.desired_cap(id(1)), Some(16));
        let mut audio = processes[0];
        audio.audio_active = true;
        assert_eq!(
            policy.release_active_audio(&[audio]),
            vec![Action::Release { id: id(1) }]
        );
        assert_eq!(policy.desired_cap(id(1)), None);
        // Not re-emitted, and the stopped session caps again without a trim.
        assert!(policy.release_active_audio(&[audio]).is_empty());
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 16 }]
        );
    }

    #[test]
    fn forget_caps_recaps_without_a_second_trim() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(policy.desired_cap(id(1)), Some(16));
        // Released outside the policy: desire drops, the trim stands, and
        // the next observation re-applies the cap alone.
        policy.forget_caps();
        assert_eq!(policy.desired_cap(id(1)), None);
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 16 }]
        );
        assert_eq!(policy.desired_cap(id(1)), Some(16));
    }

    #[test]
    fn manual_limit_still_never_touches_active_audio() {
        let config = Config::default().with_manual_cap(ProcessRole::Audio, Some(36));
        let mut audio = process(1, ProcessRole::Audio);
        audio.audio_active = true;
        let (_, actions) = acted(config, MemoryPressure::Low, &[audio]);
        assert!(actions.is_empty());
    }

    #[test]
    fn new_process_mid_episode_gets_its_one_action() {
        let first = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &first);
        let both = [
            process(1, ProcessRole::Renderer),
            process(2, ProcessRole::Utility),
        ];
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &both
            ),
            vec![Action::TrimAndCap {
                id: id(2),
                cap_mb: 8
            }]
        );
        assert!(observe(
            &mut policy,
            6_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &both
        )
        .is_empty());
    }

    #[test]
    fn escalation_from_an_automatic_cap_is_cap_only() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, first) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(
            first,
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
        // Normal -> scarce over an existing automatic cap: tighten to the
        // minimum floor with Cap alone, never a second trim.
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Low,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 8
            }]
        );
        assert!(observe(
            &mut policy,
            6_000,
            WindowState::Minimized,
            MemoryPressure::Low,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn tray_episode_with_asymmetric_triggers() {
        // Only tray selected: minimize and unfocus never act, tray does.
        let config = Config {
            triggers: Triggers::new(false, false, true).unwrap(),
            ..Config::default()
        };
        assert!(!config.triggers.on_minimize());
        assert!(!config.triggers.on_unfocus());
        assert!(config.triggers.on_tray());
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config);
        for window in [WindowState::Minimized, WindowState::VisibleBackground] {
            observe(&mut policy, 0, window, MemoryPressure::Low, &processes);
            assert!(
                observe(&mut policy, 10_000, window, MemoryPressure::Low, &processes).is_empty(),
                "{window:?}"
            );
        }
        observe(
            &mut policy,
            20_000,
            WindowState::Tray,
            MemoryPressure::Normal,
            &processes,
        );
        assert!(observe(
            &mut policy,
            21_999,
            WindowState::Tray,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert_eq!(
            observe(
                &mut policy,
                22_000,
                WindowState::Tray,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
        // Leaving the tray for an unselected state releases the cap.
        assert_eq!(
            observe(
                &mut policy,
                23_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn audio_stopping_lets_the_episode_act() {
        // Form one: active from the start, never touched; when it stops,
        // the process gets its one episode action at the audio floor.
        let mut audio = process(1, ProcessRole::Audio);
        audio.audio_active = true;
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::Normal, &[audio]);
        assert!(actions.is_empty());
        audio.audio_active = false;
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[audio]
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 36
            }]
        );

        // Form two: capped, released when audio started, and when audio
        // stops the cap returns without a second trim.
        let mut root = process(1, ProcessRole::Main);
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &[root]);
        root.role = ProcessRole::Audio;
        root.audio_active = true;
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[root]
            ),
            vec![Action::Release { id: id(1) }]
        );
        root.role = ProcessRole::Main;
        root.audio_active = false;
        assert_eq!(
            observe(
                &mut policy,
                6_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[root]
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn active_audio_in_a_non_audio_role_is_untouched() {
        // The session flag decides, not the role label: a renderer holding
        // the active session is as untouchable as the Audio role, even with
        // a manual limit on its role.
        let config = Config::default().with_manual_cap(ProcessRole::Renderer, Some(48));
        let mut renderer = process(1, ProcessRole::Renderer);
        renderer.audio_active = true;
        let processes = [renderer, process(2, ProcessRole::Utility)];
        let (mut policy, actions) = acted(config, MemoryPressure::Low, &processes);
        assert_eq!(
            actions,
            vec![Action::TrimAndCap {
                id: id(2),
                cap_mb: 4
            }]
        );
        renderer.audio_active = false;
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Low,
                &[renderer, process(2, ProcessRole::Utility)]
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 48
            }]
        );
    }

    #[test]
    fn leaving_and_returning_to_the_tree_acts_again() {
        let both = [
            process(1, ProcessRole::Renderer),
            process(2, ProcessRole::Utility),
        ];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &both);
        // Process 2 leaves while capped: its cap is released, not stranded.
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &both[..1]
            ),
            vec![Action::Release { id: id(2) }]
        );
        // The same id returning is treated as a new instance and gets its
        // one action; the one that stayed is not re-trimmed.
        assert_eq!(
            observe(
                &mut policy,
                6_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &both
            ),
            vec![Action::TrimAndCap {
                id: id(2),
                cap_mb: 8
            }]
        );
    }

    #[test]
    fn custom_delay_including_zero() {
        let processes = [process(1, ProcessRole::Renderer)];
        // Zero delay acts on the first triggered observation.
        let mut policy = Policy::new(Config {
            background_delay_ms: 0,
            ..Config::default()
        });
        assert_eq!(
            observe(
                &mut policy,
                1_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
        // A longer custom delay gates from the first triggered observation.
        let mut policy = Policy::new(Config {
            background_delay_ms: 5_000,
            ..Config::default()
        });
        observe(
            &mut policy,
            1_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes,
        );
        assert!(observe(
            &mut policy,
            5_999,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert_eq!(
            observe(
                &mut policy,
                6_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn audio_floors_are_the_field_observation_literals() {
        // Pinned literals, not the functions under test: roughly 36 MB keeps
        // playback intact, 25 MB is the scarce-pressure minimum.
        assert_eq!(provisional_floor_mb(ProcessRole::Audio), 36);
        assert_eq!(provisional_minimum_floor_mb(ProcessRole::Audio), 25);
        let processes = [process(1, ProcessRole::Audio)];
        let (_, normal) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(
            normal,
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 36
            }]
        );
        let (_, low) = acted(Config::default(), MemoryPressure::Low, &processes);
        assert_eq!(
            low,
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 25
            }]
        );
    }

    #[test]
    fn capped_process_absent_from_observation_is_released() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        // Absent while capped: released now, so no residual cap can survive
        // into the foreground.
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[]
            ),
            vec![Action::Release { id: id(1) }]
        );
        // Back in the foreground afterwards: nothing left to release.
        assert!(observe(
            &mut policy,
            6_000,
            WindowState::Foreground,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn lengthened_delay_after_acting_does_not_block_audio_release() {
        let mut root = process(1, ProcessRole::Main);
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &[root]);
        policy.set_config(Config {
            background_delay_ms: 60_000,
            ..Config::default()
        });
        root.role = ProcessRole::Audio;
        root.audio_active = true;
        // The episode already acted: the new delay cannot hold the cap on
        // a process with active audio.
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[root]
            ),
            vec![Action::Release { id: id(1) }]
        );
    }

    #[test]
    fn clock_stepping_backwards_after_acting_does_not_block_audio_release() {
        let mut root = process(1, ProcessRole::Main);
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            100_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &[root],
        );
        assert_eq!(
            observe(
                &mut policy,
                102_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[root]
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
        root.role = ProcessRole::Audio;
        root.audio_active = true;
        assert_eq!(
            observe(
                &mut policy,
                50_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &[root]
            ),
            vec![Action::Release { id: id(1) }]
        );
    }

    #[test]
    fn pressure_level_does_not_survive_between_episodes() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Low, &processes);
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Foreground,
                MemoryPressure::Low,
                &processes
            ),
            vec![Action::ReleaseAll]
        );
        // A new episode with plentiful memory only trims; the scarce level
        // of the previous episode must not leak into it.
        observe(
            &mut policy,
            10_000,
            WindowState::Minimized,
            MemoryPressure::High,
            &processes,
        );
        assert_eq!(
            observe(
                &mut policy,
                12_000,
                WindowState::Minimized,
                MemoryPressure::High,
                &processes
            ),
            vec![Action::Trim { id: id(1) }]
        );
    }

    #[test]
    fn foreground_after_trim_only_releases_nothing() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::High, &processes);
        assert_eq!(actions, vec![Action::Trim { id: id(1) }]);
        assert!(observe(
            &mut policy,
            5_000,
            WindowState::Foreground,
            MemoryPressure::High,
            &processes
        )
        .is_empty());
    }

    #[test]
    fn tray_episode_with_default_config() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            0,
            WindowState::Tray,
            MemoryPressure::Normal,
            &processes,
        );
        assert_eq!(
            observe(
                &mut policy,
                2_000,
                WindowState::Tray,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn pressure_during_the_delay_does_not_set_the_level() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        // Scarce while pending, normal when the episode acts: the cap is
        // the normal floor, not the minimum.
        observe(
            &mut policy,
            0,
            WindowState::Minimized,
            MemoryPressure::Low,
            &processes,
        );
        assert_eq!(
            observe(
                &mut policy,
                2_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn set_config_delay_change_applies_to_the_pending_episode() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            0,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes,
        );
        // Lengthened mid-pending: the original start plus the new delay.
        policy.set_config(Config::new(true, Triggers::default(), 5_000));
        assert!(observe(
            &mut policy,
            2_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert_eq!(
            observe(
                &mut policy,
                5_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn a_new_episode_acts_again() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        observe(
            &mut policy,
            5_000,
            WindowState::Foreground,
            MemoryPressure::Normal,
            &processes,
        );
        observe(
            &mut policy,
            10_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes,
        );
        assert_eq!(
            observe(
                &mut policy,
                12_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }
    #[test]
    fn a_new_cap_is_never_born_into_plentiful_memory() {
        // Level set to Minimum while the tree was empty; a process appearing
        // under plentiful memory only trims, and caps once pressure drops.
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            0,
            WindowState::Minimized,
            MemoryPressure::Low,
            &[],
        );
        observe(
            &mut policy,
            2_000,
            WindowState::Minimized,
            MemoryPressure::Low,
            &[],
        );
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::High,
                &processes
            ),
            vec![Action::Trim { id: id(1) }]
        );
        assert_eq!(
            observe(
                &mut policy,
                4_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 8
            }]
        );

        // Audio stopping under plentiful memory only trims.
        let mut audio = [Process {
            id: id(1),
            role: ProcessRole::Audio,
            audio_active: true,
        }];
        let (mut policy, first) = acted(Config::default(), MemoryPressure::Low, &audio);
        assert!(first.is_empty());
        audio[0].audio_active = false;
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::High,
                &audio
            ),
            vec![Action::Trim { id: id(1) }]
        );

        // Visible under scarcity, then minimized under plentiful: trim only.
        let (mut policy, _) = {
            let mut policy = Policy::new(Config::default());
            observe(
                &mut policy,
                0,
                WindowState::VisibleBackground,
                MemoryPressure::Low,
                &processes,
            );
            let first = observe(
                &mut policy,
                2_000,
                WindowState::VisibleBackground,
                MemoryPressure::Low,
                &processes,
            );
            (policy, first)
        };
        assert!(observe(
            &mut policy,
            3_000,
            WindowState::Minimized,
            MemoryPressure::High,
            &processes
        )
        .is_empty());

        // Escalation then recovery: the applied cap stands, a new process
        // only trims while memory is plentiful.
        let both = [
            process(1, ProcessRole::Renderer),
            process(2, ProcessRole::Renderer),
        ];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Low, &both[..1]);
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::High,
                &both
            ),
            vec![Action::Trim { id: id(2) }]
        );
    }

    #[test]
    fn scarcity_acts_housekeeping_first() {
        let processes = [
            process(1, ProcessRole::Audio),
            process(2, ProcessRole::Main),
            process(3, ProcessRole::Renderer),
            process(4, ProcessRole::Gpu),
            process(5, ProcessRole::Utility),
            process(6, ProcessRole::Helper),
            process(7, ProcessRole::Crashpad),
        ];
        let (_, actions) = acted(Config::default(), MemoryPressure::Low, &processes);
        let ids: Vec<ProcessId> = actions
            .iter()
            .map(|action| match action {
                Action::TrimAndCap { id, .. } => *id,
                other => panic!("expected TrimAndCap, got {other:?}"),
            })
            .collect();
        assert_eq!(ids, [7, 6, 5, 4, 3, 2, 1].map(id));
    }

    #[test]
    fn clock_stepping_backwards_before_acting_keeps_the_delay() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            1_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes,
        );
        assert!(observe(
            &mut policy,
            500,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &processes
        )
        .is_empty());
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn config_constructs_without_struct_update() {
        let config = Config::new(false, Triggers::default(), 123);
        assert!(!config.enabled);
        assert_eq!(config.background_delay_ms, 123);
        assert_eq!(config.manual_cap_mb(ProcessRole::Renderer), None);
    }

    #[test]
    fn visible_under_plentiful_memory_releases_a_normal_cap() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(
            actions,
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::VisibleBackground,
                MemoryPressure::High,
                &processes
            ),
            vec![Action::Release { id: id(1) }]
        );
    }

    #[test]
    fn config_new_honors_asymmetric_triggers() {
        let config = Config::new(true, Triggers::new(false, false, true).unwrap(), 0);
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config);
        for window in [WindowState::Minimized, WindowState::VisibleBackground] {
            assert!(
                observe(&mut policy, 0, window, MemoryPressure::Normal, &processes).is_empty(),
                "{window:?}"
            );
        }
        assert_eq!(
            observe(
                &mut policy,
                0,
                WindowState::Tray,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn lengthened_delay_after_empty_episode_acted_does_not_trap_new_process() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(
            &mut policy,
            0,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &[],
        );
        observe(
            &mut policy,
            2_000,
            WindowState::Minimized,
            MemoryPressure::Normal,
            &[],
        );
        policy.set_config(Config {
            background_delay_ms: 60_000,
            ..Config::default()
        });
        assert_eq!(
            observe(
                &mut policy,
                3_000,
                WindowState::Minimized,
                MemoryPressure::Normal,
                &processes
            ),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 16
            }]
        );
    }

    #[test]
    fn manual_edit_reconciles_an_applied_cap_under_plentiful_memory() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert!(observe(
            &mut policy,
            3_000,
            WindowState::Minimized,
            MemoryPressure::High,
            &processes
        )
        .is_empty());
        policy.set_config(Config::default().with_manual_cap(ProcessRole::Renderer, Some(48)));
        assert_eq!(
            observe(
                &mut policy,
                4_000,
                WindowState::Minimized,
                MemoryPressure::High,
                &processes
            ),
            vec![Action::Cap {
                id: id(1),
                cap_mb: 48
            }]
        );
    }
}
