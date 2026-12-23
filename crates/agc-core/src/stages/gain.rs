use crate::params::Params;

/// Gain computation with attack/release smoothing and silence hold.
pub(crate) struct GainStage {
    sample_rate: f32,
    gain_db: f32,

    attack_ms: f32,
    release_ms: f32,
    attack_coef: f32,
    release_coef: f32,

    silence_threshold_dbfs: f32,
    hold_samples: u64,
    silence_samples: u64,
    holding: bool,
}

impl GainStage {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let defaults = Params::default();
        let mut stage = Self {
            sample_rate,
            gain_db: 0.0,
            attack_ms: defaults.attack_ms,
            release_ms: defaults.release_ms,
            attack_coef: time_coefficient(defaults.attack_ms, sample_rate),
            release_coef: time_coefficient(defaults.release_ms, sample_rate),
            silence_threshold_dbfs: defaults.silence_threshold_dbfs,
            hold_samples: 1,
            silence_samples: 0,
            holding: false,
        };
        stage.configure(&defaults);
        stage
    }

    pub(crate) fn configure(&mut self, params: &Params) {
        if self.attack_ms != params.attack_ms {
            self.attack_ms = params.attack_ms;
            self.attack_coef = time_coefficient(params.attack_ms, self.sample_rate);
        }
        if self.release_ms != params.release_ms {
            self.release_ms = params.release_ms;
            self.release_coef = time_coefficient(params.release_ms, self.sample_rate);
        }
        self.silence_threshold_dbfs = params.silence_threshold_dbfs;
        self.hold_samples = ((params.hold_ms * 0.001 * self.sample_rate).round() as u64).max(1);
    }

    /// Returns the smoothed gain in dB for this sample.
    pub(crate) fn process(&mut self, level_dbfs: f32, params: &Params) -> f32 {
        let below_threshold = level_dbfs < self.silence_threshold_dbfs;
        if below_threshold {
            self.silence_samples = self.silence_samples.saturating_add(1);
            if self.silence_samples >= self.hold_samples {
                self.holding = true;
            }
        } else {
            self.silence_samples = 0;
            self.holding = false;
        }

        if self.holding {
            return self.gain_db;
        }

        let target =
            (params.target_dbfs - level_dbfs).clamp(params.min_gain_db, params.max_gain_db);

        // Do not raise the gain while the input is below the silence
        // threshold. This also prevents boosting noise from startup silence.
        if below_threshold && target > self.gain_db {
            return self.gain_db;
        }

        let coef = if target < self.gain_db {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.gain_db += (target - self.gain_db) * coef;
        self.gain_db
    }

    pub(crate) fn gain_db(&self) -> f32 {
        self.gain_db
    }
}

/// One-pole exponential smoothing coefficient for a time constant in ms.
fn time_coefficient(tau_ms: f32, sample_rate: f32) -> f32 {
    let tau_samples = (tau_ms * 0.001) * sample_rate;
    (1.0 - (-1.0 / tau_samples).exp()).clamp(0.0, 1.0)
}
