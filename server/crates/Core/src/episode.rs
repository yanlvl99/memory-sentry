
use std::collections::{BTreeMap, BTreeSet};

use crate::{MemoryPressure, ProcessRole, MIN_CAP_MB};

/// Provisional background delay before the episode action, to be calibrated.
pub(crate) const PROVISIONAL_BACKGROUND_DELAY_MS: u64 = 2_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowState {
    Foreground,
    VisibleBackground,
    Minimized,
    Tray,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Triggers {
    on_minimize: bool,
    on_unfocus: bool,
    on_tray: bool,
}

impl Triggers {
    /// `None` when no trigger is selected.
    pub fn new(on_minimize: bool, on_unfocus: bool, on_tray: bool) -> Option<Self> {
        (on_minimize || on_unfocus || on_tray).then_some(Self {
            on_minimize,
            on_unfocus,
            on_tray,
        })
    }


}

impl Default for Triggers {
    fn default() -> Self {
        Self {
            on_minimize: true,
            on_unfocus: false,
            on_tray: true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub triggers: Triggers,
    pub background_delay_ms: u64,
    manual_caps_mb: BTreeMap<(ProcessRole, Option<String>), u32>,
    /// Debug builds only: automatic floor overrides, keyed by
    /// (role, tag, scarce). In-memory; never persisted.
    #[cfg(feature = "debug-tools")]
    automatic_caps_mb: BTreeMap<(ProcessRole, Option<String>, bool), u32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            triggers: Triggers::default(),
            background_delay_ms: PROVISIONAL_BACKGROUND_DELAY_MS,
            manual_caps_mb: BTreeMap::new(),
            #[cfg(feature = "debug-tools")]
            automatic_caps_mb: BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn triggered(&self, window: WindowState) -> bool {
        self.enabled
            && match window {
                WindowState::VisibleBackground => self.triggers.on_unfocus,
                WindowState::Minimized => self.triggers.on_minimize,
                WindowState::Tray => self.triggers.on_tray,
                WindowState::Foreground | WindowState::Unknown => false,
            }
    }

    /// A tag cap wins over the role cap; untagged processes use the role cap.
    pub fn with_manual_cap(mut self, role: ProcessRole, tag: Option<&str>, cap_mb: Option<u32>) -> Self {
        let key = (role, tag.map(str::to_owned));
        match cap_mb {
            Some(cap) => { self.manual_caps_mb.insert(key, cap.max(MIN_CAP_MB)); }
            None => { self.manual_caps_mb.remove(&key); }
        }
        self
    }

    pub(crate) fn manual_cap_mb(&self, role: ProcessRole, tag: Option<&str>) -> Option<u32> {
        tag.and_then(|tag| self.manual_caps_mb.get(&(role, Some(tag.to_owned()))))
            .or_else(|| self.manual_caps_mb.get(&(role, None)))
            .copied()
    }

    #[cfg(feature = "debug-tools")]
    pub fn with_automatic_cap(mut self, role: ProcessRole, tag: Option<&str>, scarce: bool, cap_mb: Option<u32>) -> Self {
        let key = (role, tag.map(str::to_owned), scarce);
        match cap_mb {
            Some(cap) => { self.automatic_caps_mb.insert(key, cap.max(MIN_CAP_MB)); }
            None => { self.automatic_caps_mb.remove(&key); }
        }
        self
    }

    #[cfg(feature = "debug-tools")]
    pub fn automatic_caps(&self) -> &BTreeMap<(ProcessRole, Option<String>, bool), u32> {
        &self.automatic_caps_mb
    }

    fn automatic_cap_mb(&self, role: ProcessRole, tag: Option<&str>, audio_active: bool, pressure: MemoryPressure) -> u32 {
        #[cfg(feature = "debug-tools")]
        {
            let role = if audio_active { ProcessRole::Audio } else { role };
            let scarce = pressure == MemoryPressure::Low;
            if let Some(cap) = tag
                .and_then(|tag| self.automatic_caps_mb.get(&(role, Some(tag.to_owned()), scarce)))
                .or_else(|| self.automatic_caps_mb.get(&(role, None, scarce)))
            {
                return *cap;
            }
        }
        default_cap_mb(role, tag, audio_active, pressure)
    }
}

pub fn provisional_floor_mb(role: ProcessRole, tag: Option<&str>) -> u32 {
    match role {
        ProcessRole::Main | ProcessRole::Gpu => 32,
        ProcessRole::Renderer => 43,
        ProcessRole::Utility if tag == Some("network") => 16,
        ProcessRole::Utility | ProcessRole::Helper => 8,
        ProcessRole::Crashpad => 4,
        ProcessRole::Audio => 46,
    }
}

/// Automatic cap for a process: an active audio session decides the floor,
/// not the role label; scarce memory uses the lower floor.
pub fn default_cap_mb(
    role: ProcessRole,
    tag: Option<&str>,
    audio_active: bool,
    pressure: MemoryPressure,
) -> u32 {
    let role = if audio_active { ProcessRole::Audio } else { role };
    match pressure {
        MemoryPressure::High | MemoryPressure::Normal => provisional_floor_mb(role, tag),
        MemoryPressure::Low => provisional_minimum_floor_mb(role),
    }
}

pub(crate) fn provisional_minimum_floor_mb(role: ProcessRole) -> u32 {
    match role {
        ProcessRole::Main | ProcessRole::Renderer | ProcessRole::Gpu => 8,
        ProcessRole::Utility | ProcessRole::Helper | ProcessRole::Crashpad => 4,
        ProcessRole::Audio => 36,
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ProcessId {
    pub pid: u32,
    pub creation_time: u64,
}


#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Process {
    pub id: ProcessId,
    pub role: ProcessRole,
    pub tag: Option<String>,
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
    TrimAndCap {
        id: ProcessId,
        cap_mb: u32,
    },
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
    level: Option<MemoryPressure>,
    trimmed: BTreeSet<ProcessId>,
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

    pub fn set_config(&mut self, config: Config) {
        self.config = config;
    }

    pub fn desired_cap(&self, id: ProcessId) -> Option<u32> {
        self.episode.capped.get(&id).copied()
    }

    /// Automatic cap to report for a process: the episode's locked pressure
    /// level once an episode is running (it only escalates, never relaxes
    /// mid-episode), otherwise the current pressure as a preview.
    pub fn default_cap_mb(
        &self,
        role: ProcessRole,
        tag: Option<&str>,
        audio_active: bool,
        current: MemoryPressure,
    ) -> u32 {
        self.config.automatic_cap_mb(role, tag, audio_active, self.episode.level.unwrap_or(current))
    }

    pub fn forget_caps(&mut self) {
        self.episode.capped.clear();
    }

    pub fn observe(&mut self, observation: Observation<'_>) -> Vec<Action> {
        let triggered = self.config.triggered(observation.window);
        if !triggered {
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
        if self.episode.level.is_none()
            && observation.now_ms.saturating_sub(since) < self.config.background_delay_ms
        {
            return Vec::new();
        }

        let level = self.episode.level.map_or(observation.pressure, |current| {
            current.max(observation.pressure)
        });
        self.episode.level = Some(level);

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

        let mut ordered: Vec<&Process> = observation.processes.iter().collect();
        if level == MemoryPressure::Low {
            ordered.sort_by_key(|process| process.role as usize);
        }
        for process in ordered {
            let automatic = self.config.automatic_cap_mb(process.role, process.tag.as_deref(), process.audio_active, level);
            let cap_mb = self.config.manual_cap_mb(process.role, process.tag.as_deref()).unwrap_or(automatic);

            if !self.episode.trimmed.contains(&process.id) {
                self.episode.trimmed.insert(process.id);
                self.episode.capped.insert(process.id, cap_mb);
                actions.push(Action::TrimAndCap {
                    id: process.id,
                    cap_mb,
                });
            } else if self.episode.capped.get(&process.id) != Some(&cap_mb) {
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

    fn all_triggers() -> Config {
        Config { triggers: Triggers::new(true, true, true).unwrap(), ..Config::default() }
    }

    fn process(pid: u32, role: ProcessRole) -> Process {
        Process {
            id: id(pid),
            role,
            tag: None,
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
    fn default_triggers_are_minimized_and_tray() {
        let config = Config::default();
        assert!(!config.triggered(WindowState::VisibleBackground));
        assert!(config.triggered(WindowState::Minimized));
        assert!(config.triggered(WindowState::Tray));
    }

    #[test]
    fn delay_gates_the_episode_action() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        assert!(observe(&mut policy, 1_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert!(observe(&mut policy, 2_999, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert_eq!(
            observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn early_return_cancels() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 0, WindowState::Minimized, MemoryPressure::Normal, &processes);
        assert!(observe(&mut policy, 500, WindowState::Foreground, MemoryPressure::Normal, &processes)
        .is_empty());
        assert!(observe(&mut policy, 10_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert!(observe(&mut policy, 11_999, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
    }

    #[test]
    fn one_trim_per_episode() {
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
    fn pressure_modulates_floor() {
        for role in ROLES {
            let processes = [process(1, role)];
            let (_, high) = acted(Config::default(), MemoryPressure::High, &processes);
            assert_eq!(
                high,
                vec![Action::TrimAndCap {
                    id: id(1),
                    cap_mb: provisional_floor_mb(role, None)
                }],
                "{role:?} high"
            );
            let (_, normal) = acted(Config::default(), MemoryPressure::Normal, &processes);
            assert_eq!(
                normal,
                vec![Action::TrimAndCap {
                    id: id(1),
                    cap_mb: provisional_floor_mb(role, None)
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
            assert!(provisional_minimum_floor_mb(role) <= provisional_floor_mb(role, None));
        }
    }

    #[test]
    fn pressure_escalates_without_trim() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, first) = acted(Config::default(), MemoryPressure::High, &processes);
        assert_eq!(
            first,
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 43
            }]
        );
        assert!(observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert_eq!(
            observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Low, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 8 }]
        );
        assert!(observe(&mut policy, 7_000, WindowState::Minimized, MemoryPressure::High, &processes)
        .is_empty());
        // The reported default follows the locked episode level, not the
        // recovered instantaneous pressure.
        assert_eq!(
            policy.default_cap_mb(ProcessRole::Renderer, None, false, MemoryPressure::High),
            8
        );
        assert_eq!(
            policy.default_cap_mb(ProcessRole::Renderer, None, true, MemoryPressure::Normal),
            36
        );
        assert!(observe(&mut policy, 8_000, WindowState::Minimized, MemoryPressure::Low, &processes)
        .is_empty());
    }

    #[test]
    fn visible_background_caps() {
        let processes = [process(1, ProcessRole::Renderer)];
        let config = all_triggers();
        let mut policy = Policy::new(config);
        observe(&mut policy, 0, WindowState::VisibleBackground, MemoryPressure::Low, &processes);
        assert_eq!(
            observe(&mut policy, 2_000, WindowState::VisibleBackground, MemoryPressure::Low, &processes),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 8
            }]
        );
        for (now, window) in [
            (3_000, WindowState::Minimized),
            (4_000, WindowState::VisibleBackground),
            (5_000, WindowState::Tray),
        ] {
            assert!(observe(&mut policy, now, window, MemoryPressure::Low, &processes).is_empty());
        }
    }

    #[test]
    fn every_trigger_caps_when_plentiful() {
        let mut audio = process(2, ProcessRole::Audio);
        audio.audio_active = true;
        let processes = [process(1, ProcessRole::Renderer), audio];
        let config = all_triggers();
        let mut policy = Policy::new(config);
        observe(&mut policy, 0, WindowState::VisibleBackground, MemoryPressure::High, &processes);
        assert_eq!(
            observe(&mut policy, 2_000, WindowState::VisibleBackground, MemoryPressure::High, &processes),
            vec![
                Action::TrimAndCap { id: id(1), cap_mb: 43 },
                Action::TrimAndCap { id: id(2), cap_mb: 46 },
            ]
        );
        for (now, window) in [
            (3_000, WindowState::Minimized),
            (4_000, WindowState::Tray),
            (5_000, WindowState::VisibleBackground),
        ] {
            assert!(observe(&mut policy, now, window, MemoryPressure::High, &processes).is_empty());
        }
        assert_eq!(
            observe(&mut policy, 6_000, WindowState::Foreground, MemoryPressure::High, &processes),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn active_audio_caps_at_audio_floor() {
        let mut audio = process(1, ProcessRole::Audio);
        audio.audio_active = true;
        let processes = [audio, process(2, ProcessRole::Renderer)];
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::Low, &processes);
        assert_eq!(
            actions,
            vec![
                Action::TrimAndCap { id: id(2), cap_mb: 8 },
                Action::TrimAndCap { id: id(1), cap_mb: 36 },
            ]
        );
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Foreground, MemoryPressure::Low, &processes),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn audio_start_raises_cap() {
        let mut root = process(1, ProcessRole::Main);
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, std::slice::from_ref(&root));
        root.role = ProcessRole::Audio;
        root.audio_active = true;
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, std::slice::from_ref(&root)),
            vec![Action::Cap { id: id(1), cap_mb: 46 }]
        );
        assert_eq!(
            observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Low, &[root]),
            vec![Action::Cap { id: id(1), cap_mb: 36 }]
        );
    }

    #[test]
    fn foreground_releases_all() {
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
            assert!(observe(
                &mut policy,
                6_000,
                window,
                MemoryPressure::Normal,
                &processes
            )
            .is_empty());
        }
    }

    #[test]
    fn disable_releases_all() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        policy.set_config(Config {
            enabled: false,
            ..Config::default()
        });
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::ReleaseAll]
        );
        assert!(observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        policy.set_config(Config::default());
        assert!(observe(&mut policy, 10_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert_eq!(
            observe(&mut policy, 12_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn set_config_reconciles() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 0, WindowState::Minimized, MemoryPressure::Normal, &processes);
        policy.set_config(Config::default());
        assert_eq!(
            observe(&mut policy, 2_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
        policy.set_config(Config::default());
        assert!(observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        policy.set_config(Config::default().with_manual_cap(ProcessRole::Renderer, None, Some(48)));
        assert_eq!(
            observe(&mut policy, 4_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 48 }]
        );
        policy.set_config(Config::default().with_manual_cap(ProcessRole::Renderer, None, Some(24)));
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 24 }]
        );
        policy.set_config(Config::default());
        assert_eq!(
            observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 43 }]
        );
        policy.set_config(Config {
            triggers: Triggers::new(false, true, true).unwrap(),
            ..Config::default()
        });
        assert_eq!(
            observe(&mut policy, 7_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn manual_caps_visible_trigger() {
        let config = all_triggers().with_manual_cap(ProcessRole::Renderer, None, Some(48));
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config);
        observe(&mut policy, 0, WindowState::VisibleBackground, MemoryPressure::Normal, &processes);
        assert_eq!(
            observe(&mut policy, 2_000, WindowState::VisibleBackground, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 48
            }]
        );
        for (now, window) in [
            (3_000, WindowState::Minimized),
            (4_000, WindowState::VisibleBackground),
        ] {
            assert!(observe(&mut policy, now, window, MemoryPressure::Normal, &processes).is_empty());
        }
    }

    #[test]
    fn unselected_trigger_releases() {
        let config = Config {
            triggers: Triggers::new(true, false, false).unwrap(),
            ..Config::default()
        };
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config.clone());
        observe(&mut policy, 0, WindowState::VisibleBackground, MemoryPressure::Low, &processes);
        assert!(observe(&mut policy, 10_000, WindowState::VisibleBackground, MemoryPressure::Low, &processes)
        .is_empty());
        observe(&mut policy, 20_000, WindowState::Tray, MemoryPressure::Low, &processes);
        assert!(observe(&mut policy, 30_000, WindowState::Tray, MemoryPressure::Low, &processes)
        .is_empty());

        let (mut policy, _) = acted(config, MemoryPressure::Normal, &processes);
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::VisibleBackground, MemoryPressure::Normal, &processes),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn manual_role_limit_sets_the_cap_value() {
        let config = Config::default().with_manual_cap(ProcessRole::Renderer, None, Some(256));
        let processes = [process(1, ProcessRole::Renderer)];
        for pressure in [
            MemoryPressure::High,
            MemoryPressure::Normal,
            MemoryPressure::Low,
        ] {
            let (_, actions) = acted(config.clone(), pressure, &processes);
            assert_eq!(
                actions,
                vec![Action::TrimAndCap {
                    id: id(1),
                    cap_mb: 256
                }],
                "{pressure:?}"
            );
        }
        let (mut policy, _) = acted(config, MemoryPressure::Normal, &processes);
        assert!(observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Low, &processes)
        .is_empty());
    }

    #[test]
    fn tag_manual_limit_wins_over_role() {
        let config = Config::default()
            .with_manual_cap(ProcessRole::Renderer, None, Some(40))
            .with_manual_cap(ProcessRole::Renderer, Some("#7"), Some(80));
        let mut tagged = process(1, ProcessRole::Renderer);
        tagged.tag = Some("#7".to_owned());
        let other = process(2, ProcessRole::Renderer);
        let mut unmatched = process(3, ProcessRole::Renderer);
        unmatched.tag = Some("#3".to_owned());
        let (_, actions) = acted(config.clone(), MemoryPressure::Normal, &[tagged, other, unmatched]);
        assert_eq!(actions, vec![
            Action::TrimAndCap { id: id(1), cap_mb: 80 },
            Action::TrimAndCap { id: id(2), cap_mb: 40 },
            Action::TrimAndCap { id: id(3), cap_mb: 40 },
        ]);
        let cleared = config.with_manual_cap(ProcessRole::Renderer, Some("#7"), None);
        assert_eq!(cleared.manual_cap_mb(ProcessRole::Renderer, Some("#7")), Some(40));
        assert_eq!(cleared.manual_cap_mb(ProcessRole::Renderer, None), Some(40));
    }

    #[test]
    fn manual_limit_is_per_role_and_clamped() {
        let mut config = Config::default();
        for (index, role) in ROLES.iter().enumerate() {
            config = config.with_manual_cap(*role, None, Some(41 + index as u32));
        }
        for (index, role) in ROLES.iter().enumerate() {
            assert_eq!(
                config.manual_cap_mb(*role, None),
                Some(41 + index as u32),
                "{role:?}"
            );
        }
        let cleared = config.with_manual_cap(ProcessRole::Gpu, None, None);
        for (index, role) in ROLES.iter().enumerate() {
            let expected = (*role != ProcessRole::Gpu).then_some(41 + index as u32);
            assert_eq!(cleared.manual_cap_mb(*role, None), expected, "{role:?}");
        }
        let clamped = Config::default().with_manual_cap(ProcessRole::Renderer, None, Some(1));
        assert_eq!(
            clamped.manual_cap_mb(ProcessRole::Renderer, None),
            Some(MIN_CAP_MB)
        );
    }

    #[test]
    fn recycled_pid_is_new_instance() {
        let old = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &old);
        let recycled = [Process {
            id: ProcessId {
                pid: 1,
                creation_time: 200,
            },
            role: ProcessRole::Renderer,
            tag: None,
            audio_active: false,
        }];
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &recycled),
            vec![
                Action::Release { id: id(1) },
                Action::TrimAndCap {
                    id: recycled[0].id,
                    cap_mb: 43
                },
            ]
        );
    }


    #[test]
    fn forget_caps_recaps() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(policy.desired_cap(id(1)), Some(43));
        policy.forget_caps();
        assert_eq!(policy.desired_cap(id(1)), None);
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 43 }]
        );
        assert_eq!(policy.desired_cap(id(1)), Some(43));
    }

    #[test]
    fn manual_caps_active_audio() {
        let config = Config::default().with_manual_cap(ProcessRole::Audio, None, Some(20));
        let mut audio = process(1, ProcessRole::Audio);
        audio.audio_active = true;
        let (_, actions) = acted(config, MemoryPressure::Low, &[audio]);
        assert_eq!(actions, vec![Action::TrimAndCap { id: id(1), cap_mb: 20 }]);
    }

    #[test]
    fn new_process_acts_once() {
        let first = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &first);
        let both = [
            process(1, ProcessRole::Renderer),
            process(2, ProcessRole::Utility),
        ];
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &both),
            vec![Action::TrimAndCap { id: id(2), cap_mb: 8 }]
        );
        assert!(observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Normal, &both)
        .is_empty());
    }

    #[test]
    fn escalation_cap_only() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, first) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(
            first,
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Low, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 8 }]
        );
        assert!(observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Low, &processes)
        .is_empty());
    }

    #[test]
    fn tray_episode_with_asymmetric_triggers() {
        let config = Config {
            triggers: Triggers::new(false, false, true).unwrap(),
            ..Config::default()
        };
        assert_eq!(config.triggers, Triggers::new(false, false, true).unwrap());
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config);
        for window in [WindowState::Minimized, WindowState::VisibleBackground] {
            observe(&mut policy, 0, window, MemoryPressure::Low, &processes);
            assert!(
                observe(&mut policy, 10_000, window, MemoryPressure::Low, &processes).is_empty(),
                "{window:?}"
            );
        }
        observe(&mut policy, 20_000, WindowState::Tray, MemoryPressure::Normal, &processes);
        assert!(observe(&mut policy, 21_999, WindowState::Tray, MemoryPressure::Normal, &processes)
        .is_empty());
        assert_eq!(
            observe(&mut policy, 22_000, WindowState::Tray, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
        assert_eq!(
            observe(&mut policy, 23_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn audio_stop_keeps_cap() {
        let mut audio = process(1, ProcessRole::Audio);
        audio.audio_active = true;
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::Normal, std::slice::from_ref(&audio));
        assert_eq!(actions, vec![Action::TrimAndCap { id: id(1), cap_mb: 46 }]);
        audio.audio_active = false;
        assert!(observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &[audio]).is_empty());

        let mut root = process(1, ProcessRole::Main);
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, std::slice::from_ref(&root));
        root.audio_active = true;
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, std::slice::from_ref(&root)),
            vec![Action::Cap { id: id(1), cap_mb: 46 }]
        );
        root.audio_active = false;
        assert_eq!(
            observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Normal, &[root]),
            vec![Action::Cap { id: id(1), cap_mb: 32 }]
        );
    }

    #[test]
    fn active_audio_uses_audio_floor() {
        // Session flag decides the automatic floor, not role label.
        let mut renderer = process(1, ProcessRole::Renderer);
        renderer.audio_active = true;
        let processes = [renderer.clone(), process(2, ProcessRole::Utility)];
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::Low, &processes);
        assert_eq!(
            actions,
            vec![
                Action::TrimAndCap { id: id(2), cap_mb: 4 },
                Action::TrimAndCap { id: id(1), cap_mb: 36 },
            ]
        );
        renderer.audio_active = false;
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Low, &[renderer, process(2, ProcessRole::Utility)]),
            vec![Action::Cap { id: id(1), cap_mb: 8 }]
        );
    }

    #[test]
    fn returning_tree_acts_again() {
        let both = [
            process(1, ProcessRole::Renderer),
            process(2, ProcessRole::Utility),
        ];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &both);
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &both[..1]),
            vec![Action::Release { id: id(2) }]
        );
        assert_eq!(
            observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Normal, &both),
            vec![Action::TrimAndCap { id: id(2), cap_mb: 8 }]
        );
    }

    #[test]
    fn custom_delay_including_zero() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config {
            background_delay_ms: 0,
            ..Config::default()
        });
        assert_eq!(
            observe(&mut policy, 1_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
        let mut policy = Policy::new(Config {
            background_delay_ms: 5_000,
            ..Config::default()
        });
        observe(&mut policy, 1_000, WindowState::Minimized, MemoryPressure::Normal, &processes);
        assert!(observe(&mut policy, 5_999, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert_eq!(
            observe(&mut policy, 6_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[cfg(feature = "debug-tools")]
    #[test]
    fn debug_automatic_floor_override() {
        let config = Config::default()
            .with_automatic_cap(ProcessRole::Renderer, None, false, Some(86))
            .with_automatic_cap(ProcessRole::Utility, Some("network"), true, Some(24));
        assert_eq!(config.automatic_cap_mb(ProcessRole::Renderer, Some("#6"), false, MemoryPressure::Normal), 86);
        assert_eq!(config.automatic_cap_mb(ProcessRole::Renderer, None, false, MemoryPressure::Low), 8);
        assert_eq!(config.automatic_cap_mb(ProcessRole::Utility, Some("network"), false, MemoryPressure::Low), 24);
        let config = config.with_manual_cap(ProcessRole::Renderer, None, Some(40));
        let mut policy = Policy::new(config);
        observe(&mut policy, 0, WindowState::Minimized, MemoryPressure::Normal, &[process(1, ProcessRole::Renderer)]);
        let actions = observe(&mut policy, PROVISIONAL_BACKGROUND_DELAY_MS, WindowState::Minimized, MemoryPressure::Normal, &[process(1, ProcessRole::Renderer)]);
        assert_eq!(actions, [Action::TrimAndCap { id: id(1), cap_mb: 40 }]);
    }

    #[test]
    fn floors_literals() {
        // (role, normal floor, scarce floor); Audio is a field observation, not calibration.
        for (role, normal, scarce) in [
            (ProcessRole::Main, 32, 8),
            (ProcessRole::Gpu, 32, 8),
            (ProcessRole::Renderer, 43, 8),
            (ProcessRole::Utility, 8, 4),
            (ProcessRole::Crashpad, 4, 4),
            (ProcessRole::Helper, 8, 4),
            (ProcessRole::Audio, 46, 36),
        ] {
            assert_eq!(provisional_floor_mb(role, None), normal, "{role:?} normal");
            assert_eq!(provisional_minimum_floor_mb(role), scarce, "{role:?} scarce");
        }
        assert_eq!(provisional_floor_mb(ProcessRole::Utility, Some("network")), 16);
        assert_eq!(provisional_floor_mb(ProcessRole::Utility, Some("storage")), 8);
        assert_eq!(default_cap_mb(ProcessRole::Utility, Some("network"), false, MemoryPressure::Low), 4);
        assert_eq!(default_cap_mb(ProcessRole::Utility, Some("network"), true, MemoryPressure::Normal), 46);
        let mut network = process(2, ProcessRole::Utility);
        network.tag = Some("network".to_owned());
        let (_, normal) = acted(Config::default(), MemoryPressure::Normal, std::slice::from_ref(&network));
        assert_eq!(normal, vec![Action::TrimAndCap { id: id(2), cap_mb: 16 }]);
        let (_, scarce) = acted(Config::default(), MemoryPressure::Low, std::slice::from_ref(&network));
        assert_eq!(scarce, vec![Action::TrimAndCap { id: id(2), cap_mb: 4 }]);
        let manual = Config::default()
            .with_manual_cap(ProcessRole::Utility, None, Some(24))
            .with_manual_cap(ProcessRole::Utility, Some("network"), Some(20));
        let (_, manual) = acted(manual, MemoryPressure::Normal, &[network]);
        assert_eq!(manual, vec![Action::TrimAndCap { id: id(2), cap_mb: 20 }]);
        let processes = [process(1, ProcessRole::Audio)];
        let (_, normal) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(
            normal,
            vec![Action::TrimAndCap { id: id(1), cap_mb: 46 }]
        );
        let (_, low) = acted(Config::default(), MemoryPressure::Low, &processes);
        assert_eq!(
            low,
            vec![Action::TrimAndCap { id: id(1), cap_mb: 36 }]
        );
    }

    #[test]
    fn absent_capped_releases() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &[]),
            vec![Action::Release { id: id(1) }]
        );
        assert!(observe(&mut policy, 6_000, WindowState::Foreground, MemoryPressure::Normal, &processes)
        .is_empty());
    }



    #[test]
    fn pressure_resets_per_episode() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Low, &processes);
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Foreground, MemoryPressure::Low, &processes),
            vec![Action::ReleaseAll]
        );
        observe(&mut policy, 10_000, WindowState::Minimized, MemoryPressure::High, &processes);
        assert_eq!(
            observe(&mut policy, 12_000, WindowState::Minimized, MemoryPressure::High, &processes),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 43
            }]
        );
    }

    #[test]
    fn foreground_after_plentiful_cap() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, actions) = acted(Config::default(), MemoryPressure::High, &processes);
        assert_eq!(
            actions,
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 43
            }]
        );
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Foreground, MemoryPressure::High, &processes),
            vec![Action::ReleaseAll]
        );
    }

    #[test]
    fn tray_episode_with_default_config() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 0, WindowState::Tray, MemoryPressure::Normal, &processes);
        assert_eq!(
            observe(&mut policy, 2_000, WindowState::Tray, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn delay_pressure_ignored() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 0, WindowState::Minimized, MemoryPressure::Low, &processes);
        assert_eq!(
            observe(&mut policy, 2_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn delay_change_applies_pending() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 0, WindowState::Minimized, MemoryPressure::Normal, &processes);
        policy.set_config(Config { background_delay_ms: 5_000, ..Config::default() });
        assert!(observe(&mut policy, 2_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert_eq!(
            observe(&mut policy, 5_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn a_new_episode_acts_again() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        observe(&mut policy, 5_000, WindowState::Foreground, MemoryPressure::Normal, &processes);
        observe(&mut policy, 10_000, WindowState::Minimized, MemoryPressure::Normal, &processes);
        assert_eq!(
            observe(&mut policy, 12_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }
    #[test]
    fn plentiful_new_process_caps_at_episode_level() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 0, WindowState::Minimized, MemoryPressure::Low, &[]);
        observe(&mut policy, 2_000, WindowState::Minimized, MemoryPressure::Low, &[]);
        assert_eq!(
            observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::High, &processes),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 8
            }]
        );
        assert!(observe(&mut policy, 4_000, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
    }

    #[test]
    fn audio_caps_at_episode_level() {
        let mut audio = [Process {
            id: id(1),
            role: ProcessRole::Audio,
            tag: None,
            audio_active: true,
        }];
        let (mut policy, first) = acted(Config::default(), MemoryPressure::Low, &audio);
        assert_eq!(first, vec![Action::TrimAndCap { id: id(1), cap_mb: 36 }]);
        audio[0].audio_active = false;
        assert!(observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::High, &audio).is_empty());
    }

    #[test]
    fn plentiful_caps_new_processes_at_episode_level() {
        let processes = [process(1, ProcessRole::Renderer)];
        let config = all_triggers();
        let mut policy = Policy::new(config);
        observe(&mut policy, 0, WindowState::VisibleBackground, MemoryPressure::Low, &processes);
        assert_eq!(
            observe(&mut policy, 2_000, WindowState::VisibleBackground, MemoryPressure::Low, &processes),
            vec![Action::TrimAndCap {
                id: id(1),
                cap_mb: 8
            }]
        );
        assert!(observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::High, &processes)
        .is_empty());

        let both = [
            process(1, ProcessRole::Renderer),
            process(2, ProcessRole::Renderer),
        ];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Low, &both[..1]);
        assert_eq!(
            observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::High, &both),
            vec![Action::TrimAndCap {
                id: id(2),
                cap_mb: 8
            }]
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
    fn clock_back_keeps_delay() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 1_000, WindowState::Minimized, MemoryPressure::Normal, &processes);
        assert!(observe(&mut policy, 500, WindowState::Minimized, MemoryPressure::Normal, &processes)
        .is_empty());
        assert_eq!(
            observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn visible_plentiful_keeps_cap() {
        let processes = [process(1, ProcessRole::Renderer)];
        let config = all_triggers();
        let (mut policy, actions) = acted(config, MemoryPressure::Normal, &processes);
        assert_eq!(
            actions,
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
        assert!(observe(&mut policy, 3_000, WindowState::VisibleBackground, MemoryPressure::High, &processes)
        .is_empty());
    }

    #[test]
    fn config_honors_asymmetric_triggers() {
        let config = Config {
            triggers: Triggers::new(false, false, true).unwrap(),
            background_delay_ms: 0,
            ..Config::default()
        };
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(config);
        for window in [WindowState::Minimized, WindowState::VisibleBackground] {
            assert!(
                observe(&mut policy, 0, window, MemoryPressure::Normal, &processes).is_empty(),
                "{window:?}"
            );
        }
        assert_eq!(
            observe(&mut policy, 0, WindowState::Tray, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn longer_delay_new_process_acts() {
        let processes = [process(1, ProcessRole::Renderer)];
        let mut policy = Policy::new(Config::default());
        observe(&mut policy, 0, WindowState::Minimized, MemoryPressure::Normal, &[]);
        observe(&mut policy, 2_000, WindowState::Minimized, MemoryPressure::Normal, &[]);
        policy.set_config(Config {
            background_delay_ms: 60_000,
            ..Config::default()
        });
        assert_eq!(
            observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::Normal, &processes),
            vec![Action::TrimAndCap { id: id(1), cap_mb: 43 }]
        );
    }

    #[test]
    fn manual_edit_reconciles_cap() {
        let processes = [process(1, ProcessRole::Renderer)];
        let (mut policy, _) = acted(Config::default(), MemoryPressure::Normal, &processes);
        assert!(observe(&mut policy, 3_000, WindowState::Minimized, MemoryPressure::High, &processes)
        .is_empty());
        policy.set_config(Config::default().with_manual_cap(ProcessRole::Renderer, None, Some(48)));
        assert_eq!(
            observe(&mut policy, 4_000, WindowState::Minimized, MemoryPressure::High, &processes),
            vec![Action::Cap { id: id(1), cap_mb: 48 }]
        );
    }
}
