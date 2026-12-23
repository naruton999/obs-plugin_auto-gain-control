use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use agc_core::Params;

/// Lock-free parameter store shared between the OBS main thread and the audio
/// thread.
///
/// `update` writes and `filter_audio` reads once per block. Each field is
/// independent, so a block can observe a mix of old and new values. This is
/// acceptable because `agc-core` ramps gain changes and arbitrary parameter
/// jumps are smoothed by the gain stage and bypass crossfade.
pub(crate) struct AtomicParams {
    target_dbfs: AtomicU32,

    max_gain_db: AtomicU32,
    min_gain_db: AtomicU32,

    attack_ms: AtomicU32,
    release_ms: AtomicU32,

    silence_threshold_dbfs: AtomicU32,
    hold_ms: AtomicU32,

    comp_enabled: AtomicBool,
    comp_threshold_offset_db: AtomicU32,
    comp_ratio: AtomicU32,
    comp_attack_ms: AtomicU32,
    comp_release_ms: AtomicU32,
    comp_knee_db: AtomicU32,
    comp_mix_percent: AtomicU32,

    limiter_enabled: AtomicBool,
    limiter_ceiling_dbfs: AtomicU32,
    limiter_release_ms: AtomicU32,

    bypass: AtomicBool,
}

impl AtomicParams {
    pub(crate) fn new(params: Params) -> Self {
        let store = Self {
            target_dbfs: AtomicU32::new(0),
            max_gain_db: AtomicU32::new(0),
            min_gain_db: AtomicU32::new(0),
            attack_ms: AtomicU32::new(0),
            release_ms: AtomicU32::new(0),
            silence_threshold_dbfs: AtomicU32::new(0),
            hold_ms: AtomicU32::new(0),
            comp_enabled: AtomicBool::new(false),
            comp_threshold_offset_db: AtomicU32::new(0),
            comp_ratio: AtomicU32::new(0),
            comp_attack_ms: AtomicU32::new(0),
            comp_release_ms: AtomicU32::new(0),
            comp_knee_db: AtomicU32::new(0),
            comp_mix_percent: AtomicU32::new(0),
            limiter_enabled: AtomicBool::new(false),
            limiter_ceiling_dbfs: AtomicU32::new(0),
            limiter_release_ms: AtomicU32::new(0),
            bypass: AtomicBool::new(false),
        };
        store.store(params);
        store
    }

    pub(crate) fn store(&self, params: Params) {
        self.target_dbfs
            .store(params.target_dbfs.to_bits(), Ordering::Relaxed);

        self.max_gain_db
            .store(params.max_gain_db.to_bits(), Ordering::Relaxed);
        self.min_gain_db
            .store(params.min_gain_db.to_bits(), Ordering::Relaxed);

        self.attack_ms
            .store(params.attack_ms.to_bits(), Ordering::Relaxed);
        self.release_ms
            .store(params.release_ms.to_bits(), Ordering::Relaxed);

        self.silence_threshold_dbfs
            .store(params.silence_threshold_dbfs.to_bits(), Ordering::Relaxed);
        self.hold_ms
            .store(params.hold_ms.to_bits(), Ordering::Relaxed);

        self.comp_enabled
            .store(params.comp_enabled, Ordering::Relaxed);
        self.comp_threshold_offset_db
            .store(params.comp_threshold_offset_db.to_bits(), Ordering::Relaxed);
        self.comp_ratio
            .store(params.comp_ratio.to_bits(), Ordering::Relaxed);
        self.comp_attack_ms
            .store(params.comp_attack_ms.to_bits(), Ordering::Relaxed);
        self.comp_release_ms
            .store(params.comp_release_ms.to_bits(), Ordering::Relaxed);
        self.comp_knee_db
            .store(params.comp_knee_db.to_bits(), Ordering::Relaxed);
        self.comp_mix_percent
            .store(params.comp_mix_percent.to_bits(), Ordering::Relaxed);

        self.limiter_enabled
            .store(params.limiter_enabled, Ordering::Relaxed);
        self.limiter_ceiling_dbfs
            .store(params.limiter_ceiling_dbfs.to_bits(), Ordering::Relaxed);
        self.limiter_release_ms
            .store(params.limiter_release_ms.to_bits(), Ordering::Relaxed);

        self.bypass.store(params.bypass, Ordering::Relaxed);
    }

    pub(crate) fn load(&self) -> Params {
        Params {
            target_dbfs: f32::from_bits(self.target_dbfs.load(Ordering::Relaxed)),
            max_gain_db: f32::from_bits(self.max_gain_db.load(Ordering::Relaxed)),
            min_gain_db: f32::from_bits(self.min_gain_db.load(Ordering::Relaxed)),
            attack_ms: f32::from_bits(self.attack_ms.load(Ordering::Relaxed)),
            release_ms: f32::from_bits(self.release_ms.load(Ordering::Relaxed)),
            silence_threshold_dbfs: f32::from_bits(
                self.silence_threshold_dbfs.load(Ordering::Relaxed),
            ),
            hold_ms: f32::from_bits(self.hold_ms.load(Ordering::Relaxed)),
            comp_enabled: self.comp_enabled.load(Ordering::Relaxed),
            comp_threshold_offset_db: f32::from_bits(
                self.comp_threshold_offset_db.load(Ordering::Relaxed),
            ),
            comp_ratio: f32::from_bits(self.comp_ratio.load(Ordering::Relaxed)),
            comp_attack_ms: f32::from_bits(self.comp_attack_ms.load(Ordering::Relaxed)),
            comp_release_ms: f32::from_bits(self.comp_release_ms.load(Ordering::Relaxed)),
            comp_knee_db: f32::from_bits(self.comp_knee_db.load(Ordering::Relaxed)),
            comp_mix_percent: f32::from_bits(self.comp_mix_percent.load(Ordering::Relaxed)),
            limiter_enabled: self.limiter_enabled.load(Ordering::Relaxed),
            limiter_ceiling_dbfs: f32::from_bits(self.limiter_ceiling_dbfs.load(Ordering::Relaxed)),
            limiter_release_ms: f32::from_bits(self.limiter_release_ms.load(Ordering::Relaxed)),
            bypass: self.bypass.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn non_default_params() -> Params {
        Params {
            target_dbfs: -16.5,
            max_gain_db: 25.25,
            min_gain_db: -8.75,
            attack_ms: 5.0,
            release_ms: 450.0,
            silence_threshold_dbfs: -55.5,
            hold_ms: 400.0,
            comp_enabled: false,
            comp_threshold_offset_db: 4.5,
            comp_ratio: 3.25,
            comp_attack_ms: 7.0,
            comp_release_ms: 180.0,
            comp_knee_db: 4.5,
            comp_mix_percent: 75.0,
            limiter_enabled: true,
            limiter_ceiling_dbfs: -0.75,
            limiter_release_ms: 80.0,
            bypass: true,
        }
    }

    #[test]
    fn round_trips_parameters() {
        let params = non_default_params();
        let store = AtomicParams::new(params);
        assert_eq!(store.load(), params);
    }

    #[test]
    fn store_replaces_all_fields() {
        let store = AtomicParams::new(Params::default());
        store.store(non_default_params());
        assert_eq!(store.load(), non_default_params());
    }
}
