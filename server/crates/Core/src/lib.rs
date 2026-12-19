//! Platform-independent policy for the Memory Sentry server.
//!
//! No Win32 side effects: the episode policy and the small shared helpers
//! are unit-testable on any runner. Role classification comes from the
//! MemLeash application profile the server builds; this crate only decides
//! what limit each classified role gets.

pub mod episode;

/// Hard technical floor for a working-set limit. Below a few megabytes a
/// Chromium process only produces faults, so this keeps limits out of
/// degenerate values.
pub const MIN_CAP_MB: u32 = 4;
/// Upper bound for a manual per-role limit.
pub const MAX_CAP_MB: u32 = 64;

/// Coarse system memory pressure, mirroring the Windows Low/High memory resource notifications:
/// `High` means plenty of free memory, `Low` means the OS is asking applications to shrink, and
/// `Normal` is the band between them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryPressure {
    High,
    Normal,
    Low,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessRole {
    Main,
    Gpu,
    Renderer,
    Utility,
    Crashpad,
    Helper,
    Audio,
}

impl ProcessRole {
    /// Stable machine-readable role name: the persisted manual-limit key and
    /// the label the status API reports, byte-identical across versions.
    pub fn label(self) -> &'static str {
        match self {
            Self::Main => "Main",
            Self::Gpu => "GPU",
            Self::Renderer => "Renderer",
            Self::Utility => "Utility",
            Self::Crashpad => "Crashpad",
            Self::Helper => "Helper",
            Self::Audio => "Audio",
        }
    }

    pub fn from_label(name: &str) -> Option<Self> {
        match name {
            "Main" => Some(Self::Main),
            "GPU" => Some(Self::Gpu),
            "Renderer" => Some(Self::Renderer),
            "Utility" => Some(Self::Utility),
            "Crashpad" => Some(Self::Crashpad),
            "Helper" => Some(Self::Helper),
            "Audio" => Some(Self::Audio),
            _ => None,
        }
    }
}

pub fn estimate_cpu_percent(
    previous_cpu_ms: u64,
    current_cpu_ms: u64,
    elapsed_ms: u64,
) -> Option<f64> {
    if elapsed_ms == 0 || current_cpu_ms < previous_cpu_ms {
        return None;
    }
    let elapsed_cpu = current_cpu_ms.saturating_sub(previous_cpu_ms) as f64;
    Some(((elapsed_cpu / elapsed_ms as f64) * 100.0).clamp(0.0, 100.0))
}

/// Faults counted between two readings of the Windows counter. That counter is a 32-bit DWORD, so a
/// reading smaller than the previous one means it wrapped past its maximum; the delta is reconstructed
/// across that boundary instead of reading as a negative (and therefore huge) drop.
pub fn faults_since(previous_faults: u64, current_faults: u64) -> u64 {
    if current_faults >= previous_faults {
        current_faults - previous_faults
    } else {
        current_faults + (1u64 << 32) - previous_faults
    }
}

/// Faults per second for the window that actually separates two readings. Callers must pass the age of
/// the reading they divided against: the fast memory refresh and the slower process snapshot each
/// advance the shared baseline, so dividing by a nominal window dilutes the reading whenever the other
/// sampler moved the counter in between. `None` when the age is unknown, which callers treat as "no
/// fault pressure" rather than as zero.
pub fn estimate_faults_per_second(
    previous_faults: u64,
    current_faults: u64,
    elapsed_ms: u64,
) -> Option<f64> {
    if elapsed_ms == 0 {
        return None;
    }
    Some(faults_since(previous_faults, current_faults) as f64 * 1000.0 / elapsed_ms as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fault_rate_divides_by_the_age_of_its_own_reading() {
        assert_eq!(estimate_faults_per_second(1_000, 3_000, 2_000), Some(1_000.0));
        assert_eq!(estimate_faults_per_second(0, 500, 1_000), Some(500.0));
        // The counter is 32-bit: a reading that wrapped still yields the faults that actually happened.
        assert_eq!(
            estimate_faults_per_second(u32::MAX as u64 - 99, 400, 1_000),
            Some(500.0)
        );
        assert_eq!(faults_since(7, 3), (1u64 << 32) - 4);
        assert_eq!(estimate_faults_per_second(1_000, 3_000, 0), None);
    }

    #[test]
    fn cpu_estimation_rejects_invalid_intervals_and_caps_at_one_core() {
        assert_eq!(estimate_cpu_percent(10, 20, 0), None);
        assert_eq!(estimate_cpu_percent(20, 10, 100), None);
        assert_eq!(estimate_cpu_percent(0, 4_000, 1_000), Some(100.0));
        assert_eq!(estimate_cpu_percent(1_000, 1_250, 1_000), Some(25.0));
    }

    #[test]
    fn role_labels_are_stable_keys_and_reject_unknown_roles() {
        // The label is the identity/cap key prefix, so it must never drift across versions.
        assert_eq!(ProcessRole::Main.label(), "Main");
        assert_eq!(ProcessRole::Gpu.label(), "GPU");
        assert_eq!(ProcessRole::Renderer.label(), "Renderer");
        assert_eq!(ProcessRole::Utility.label(), "Utility");
        assert_eq!(ProcessRole::Crashpad.label(), "Crashpad");
        assert_eq!(ProcessRole::Helper.label(), "Helper");
        assert_eq!(ProcessRole::Audio.label(), "Audio");
        for role in [
            ProcessRole::Main,
            ProcessRole::Gpu,
            ProcessRole::Renderer,
            ProcessRole::Utility,
            ProcessRole::Crashpad,
            ProcessRole::Helper,
            ProcessRole::Audio,
        ] {
            assert_eq!(ProcessRole::from_label(role.label()), Some(role));
        }
        assert_eq!(ProcessRole::from_label("Browser"), None);
        assert_eq!(ProcessRole::from_label(""), None);
    }
}
