/// Parameters for the automatic gain control chain.
///
/// Values are clamped to the ranges defined in `docs/DESIGN.md`. Non-finite
/// values are replaced with the defaults by [`Params::sanitized`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Target RMS level in dBFS.
    pub target_dbfs: f32,

    /// Maximum boost in dB.
    pub max_gain_db: f32,
    /// Maximum cut in dB.
    pub min_gain_db: f32,

    /// Time constant for reducing gain, in milliseconds.
    pub attack_ms: f32,
    /// Time constant for increasing gain, in milliseconds.
    pub release_ms: f32,

    /// Input RMS level below which gain is not increased.
    pub silence_threshold_dbfs: f32,
    /// Time below the silence threshold before all gain updates stop, in milliseconds.
    pub hold_ms: f32,

    /// Enables the post-AGC compressor.
    pub comp_enabled: bool,
    /// Compressor threshold relative to `target_dbfs`, in dB.
    pub comp_threshold_offset_db: f32,
    /// Compressor ratio (1.0 = no compression).
    pub comp_ratio: f32,
    /// Compressor attack time in milliseconds.
    pub comp_attack_ms: f32,
    /// Compressor release time in milliseconds.
    pub comp_release_ms: f32,
    /// Soft-knee width in dB (0 = hard knee).
    pub comp_knee_db: f32,
    /// Parallel mix: 100% = fully compressed, 0% = dry.
    pub comp_mix_percent: f32,

    /// Enables the look-ahead output limiter.
    pub limiter_enabled: bool,
    /// Limiter ceiling in dBFS (sample peak).
    pub limiter_ceiling_dbfs: f32,
    /// Limiter release time in milliseconds.
    pub limiter_release_ms: f32,

    /// Outputs the dry signal while keeping the detector and gain running.
    pub bypass: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            target_dbfs: -18.0,
            max_gain_db: 20.0,
            min_gain_db: -12.0,
            attack_ms: 10.0,
            release_ms: 300.0,
            silence_threshold_dbfs: -50.0,
            hold_ms: 250.0,
            comp_enabled: true,
            comp_threshold_offset_db: 6.0,
            comp_ratio: 2.5,
            comp_attack_ms: 10.0,
            comp_release_ms: 150.0,
            comp_knee_db: 6.0,
            comp_mix_percent: 100.0,
            limiter_enabled: true,
            limiter_ceiling_dbfs: -3.0,
            limiter_release_ms: 60.0,
            bypass: false,
        }
    }
}

impl Params {
    /// Returns a copy with non-finite values replaced by defaults and all
    /// values clamped to their valid ranges.
    ///
    /// Values are not quantized: the UI's 0.01 dB input precision is kept.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        Self {
            target_dbfs: clamp(finite_or(self.target_dbfs, d.target_dbfs), -30.0, -6.0),
            max_gain_db: clamp(finite_or(self.max_gain_db, d.max_gain_db), 0.0, 30.0),
            min_gain_db: clamp(finite_or(self.min_gain_db, d.min_gain_db), -20.0, 0.0),
            attack_ms: clamp(finite_or(self.attack_ms, d.attack_ms), 1.0, 100.0),
            release_ms: clamp(finite_or(self.release_ms, d.release_ms), 50.0, 2000.0),
            silence_threshold_dbfs: clamp(
                finite_or(self.silence_threshold_dbfs, d.silence_threshold_dbfs),
                -70.0,
                -30.0,
            ),
            hold_ms: clamp(finite_or(self.hold_ms, d.hold_ms), 50.0, 1000.0),
            comp_enabled: self.comp_enabled,
            comp_threshold_offset_db: clamp(
                finite_or(self.comp_threshold_offset_db, d.comp_threshold_offset_db),
                0.0,
                12.0,
            ),
            comp_ratio: clamp(finite_or(self.comp_ratio, d.comp_ratio), 1.0, 10.0),
            comp_attack_ms: clamp(finite_or(self.comp_attack_ms, d.comp_attack_ms), 1.0, 100.0),
            comp_release_ms: clamp(
                finite_or(self.comp_release_ms, d.comp_release_ms),
                20.0,
                1000.0,
            ),
            comp_knee_db: clamp(finite_or(self.comp_knee_db, d.comp_knee_db), 0.0, 12.0),
            comp_mix_percent: clamp(
                finite_or(self.comp_mix_percent, d.comp_mix_percent),
                0.0,
                100.0,
            ),
            limiter_enabled: self.limiter_enabled,
            limiter_ceiling_dbfs: clamp(
                finite_or(self.limiter_ceiling_dbfs, d.limiter_ceiling_dbfs),
                -6.0,
                0.0,
            ),
            limiter_release_ms: clamp(
                finite_or(self.limiter_release_ms, d.limiter_release_ms),
                1.0,
                1000.0,
            ),
            bypass: self.bypass,
        }
    }
}

fn finite_or(value: f32, default: f32) -> f32 {
    if value.is_finite() { value } else { default }
}

fn clamp(value: f32, min: f32, max: f32) -> f32 {
    value.max(min).min(max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let p = Params::default();
        assert_eq!(p.target_dbfs, -18.0);
        assert_eq!(p.max_gain_db, 20.0);
        assert_eq!(p.min_gain_db, -12.0);
        assert_eq!(p.attack_ms, 10.0);
        assert_eq!(p.release_ms, 300.0);
        assert_eq!(p.silence_threshold_dbfs, -50.0);
        assert_eq!(p.hold_ms, 250.0);
        assert!(p.comp_enabled);
        assert_eq!(p.comp_threshold_offset_db, 6.0);
        assert_eq!(p.comp_ratio, 2.5);
        assert_eq!(p.comp_attack_ms, 10.0);
        assert_eq!(p.comp_release_ms, 150.0);
        assert_eq!(p.comp_knee_db, 6.0);
        assert_eq!(p.comp_mix_percent, 100.0);
        assert!(p.limiter_enabled);
        assert_eq!(p.limiter_ceiling_dbfs, -3.0);
        assert_eq!(p.limiter_release_ms, 60.0);
        assert!(!p.bypass);
    }

    #[test]
    fn clamps_out_of_range_values() {
        let p = Params {
            target_dbfs: 0.0,
            max_gain_db: 100.0,
            min_gain_db: -100.0,
            attack_ms: 0.0,
            release_ms: 5000.0,
            silence_threshold_dbfs: -10.0,
            hold_ms: 10.0,
            comp_threshold_offset_db: -5.0,
            comp_ratio: 100.0,
            comp_attack_ms: 0.0,
            comp_release_ms: 5000.0,
            comp_knee_db: 50.0,
            comp_mix_percent: 150.0,
            limiter_ceiling_dbfs: 3.0,
            limiter_release_ms: 0.0,
            ..Params::default()
        }
        .sanitized();

        assert_eq!(p.target_dbfs, -6.0);
        assert_eq!(p.max_gain_db, 30.0);
        assert_eq!(p.min_gain_db, -20.0);
        assert_eq!(p.attack_ms, 1.0);
        assert_eq!(p.release_ms, 2000.0);
        assert_eq!(p.silence_threshold_dbfs, -30.0);
        assert_eq!(p.hold_ms, 50.0);
        assert_eq!(p.comp_threshold_offset_db, 0.0);
        assert_eq!(p.comp_ratio, 10.0);
        assert_eq!(p.comp_attack_ms, 1.0);
        assert_eq!(p.comp_release_ms, 1000.0);
        assert_eq!(p.comp_knee_db, 12.0);
        assert_eq!(p.comp_mix_percent, 100.0);
        assert_eq!(p.limiter_ceiling_dbfs, 0.0);
        assert_eq!(p.limiter_release_ms, 1.0);
    }

    #[test]
    fn replaces_non_finite_values_with_defaults() {
        let p = Params {
            target_dbfs: f32::NAN,
            max_gain_db: f32::INFINITY,
            min_gain_db: f32::NEG_INFINITY,
            attack_ms: f32::NAN,
            release_ms: f32::INFINITY,
            silence_threshold_dbfs: f32::NEG_INFINITY,
            hold_ms: f32::NAN,
            comp_threshold_offset_db: f32::NAN,
            comp_ratio: f32::INFINITY,
            comp_attack_ms: f32::NEG_INFINITY,
            comp_release_ms: f32::NAN,
            comp_knee_db: f32::INFINITY,
            comp_mix_percent: f32::NAN,
            limiter_ceiling_dbfs: f32::NEG_INFINITY,
            limiter_release_ms: f32::NAN,
            ..Params::default()
        }
        .sanitized();

        assert_eq!(p.target_dbfs, -18.0);
        assert_eq!(p.max_gain_db, 20.0);
        assert_eq!(p.min_gain_db, -12.0);
        assert_eq!(p.attack_ms, 10.0);
        assert_eq!(p.release_ms, 300.0);
        assert_eq!(p.silence_threshold_dbfs, -50.0);
        assert_eq!(p.hold_ms, 250.0);
        assert_eq!(p.comp_threshold_offset_db, 6.0);
        assert_eq!(p.comp_ratio, 2.5);
        assert_eq!(p.comp_attack_ms, 10.0);
        assert_eq!(p.comp_release_ms, 150.0);
        assert_eq!(p.comp_knee_db, 6.0);
        assert_eq!(p.comp_mix_percent, 100.0);
        assert_eq!(p.limiter_ceiling_dbfs, -3.0);
        assert_eq!(p.limiter_release_ms, 60.0);
    }

    #[test]
    fn keeps_hundredth_db_precision() {
        let p = Params {
            target_dbfs: -18.03,
            max_gain_db: 19.97,
            min_gain_db: -11.98,
            silence_threshold_dbfs: -50.01,
            comp_threshold_offset_db: 6.03,
            comp_knee_db: 5.97,
            limiter_ceiling_dbfs: -1.03,
            ..Params::default()
        }
        .sanitized();

        assert_eq!(p.target_dbfs, -18.03);
        assert_eq!(p.max_gain_db, 19.97);
        assert_eq!(p.min_gain_db, -11.98);
        assert_eq!(p.silence_threshold_dbfs, -50.01);
        assert_eq!(p.comp_threshold_offset_db, 6.03);
        assert_eq!(p.comp_knee_db, 5.97);
        assert_eq!(p.limiter_ceiling_dbfs, -1.03);
    }
}
