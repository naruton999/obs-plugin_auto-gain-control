use crate::params::Params;
use crate::smooth::LinearSmoother;
use crate::stages::compressor::Compressor;
use crate::stages::detector::Detector;
use crate::stages::gain::GainStage;
use crate::stages::limiter::{self, Limiter};

/// Crossfade time for bypass transitions.
const BYPASS_FADE_SECONDS: f32 = 0.010;

/// Automatic gain control, compressor and limiter processing chain.
///
/// The caller is responsible for the OBS 1ch/2ch rules. [`Agc::process`] is
/// for mono and [`Agc::process_stereo`] applies one linked gain to both
/// channels so the stereo image is preserved. Processing does not allocate.
pub struct Agc {
    sample_rate: f32,
    params: Params,
    detector: Detector,
    gain: GainStage,
    compressor: Compressor,
    limiter: Limiter,
    bypass_mix: LinearSmoother,
    error_count: u64,
}

impl Agc {
    /// Creates a processing chain.
    ///
    /// # Panics
    ///
    /// Panics if `sample_rate` is not finite and positive. The OBS layer must
    /// validate the value before calling.
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        assert!(
            sample_rate.is_finite() && sample_rate > 0.0,
            "sample_rate must be finite and positive"
        );
        let bypass_ramp = (BYPASS_FADE_SECONDS * sample_rate).round().max(1.0) as u32;
        Self {
            sample_rate,
            params: Params::default(),
            detector: Detector::new(sample_rate),
            gain: GainStage::new(sample_rate),
            compressor: Compressor::new(sample_rate),
            limiter: Limiter::new(sample_rate),
            bypass_mix: LinearSmoother::new(0.0, bypass_ramp),
            error_count: 0,
        }
    }

    /// Stores new parameters. They are applied at the start of the next block.
    pub fn set_params(&mut self, params: Params) {
        let params = params.sanitized();
        if params == self.params {
            return;
        }
        self.params = params;
    }

    #[must_use]
    pub fn params(&self) -> Params {
        self.params
    }

    #[must_use]
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Current AGC gain in dB. Intended for tests and diagnostics.
    #[must_use]
    pub fn gain_db(&self) -> f32 {
        self.gain.gain_db()
    }

    /// Current processing latency in samples.
    ///
    /// This is zero when the limiter is disabled and the fixed 2 ms
    /// look-ahead length when the limiter is enabled.
    #[must_use]
    pub fn latency_samples(&self) -> usize {
        if self.params.limiter_enabled {
            limiter::lookahead_samples(self.sample_rate)
        } else {
            0
        }
    }

    /// Number of blocks zeroed because of NaN/Inf.
    #[must_use]
    pub fn error_count(&self) -> u64 {
        self.error_count
    }

    /// Processes a mono block in place. Any length is accepted.
    pub fn process(&mut self, buf: &mut [f32]) {
        if buf.is_empty() {
            return;
        }
        if !buf.iter().all(|s| s.is_finite()) {
            buf.fill(0.0);
            self.error_count += 1;
            return;
        }

        self.apply_params();
        for sample in buf.iter_mut() {
            let dry = *sample;
            let level_dbfs = self.detector.push_frame(dry, None);
            let gain_db = self.gain.process(level_dbfs, &self.params);
            let agc_wet = dry * 10.0_f32.powf(gain_db * 0.05);
            let comp_wet = self.compressor.process_mono(agc_wet);
            let wet = self.limiter.process_mono(comp_wet);
            let mix = self.bypass_mix.next();
            *sample = dry * mix + wet * (1.0 - mix);
        }
    }

    /// Processes a stereo block in place with one linked gain for both channels.
    ///
    /// Both slices must normally have the same length; the shorter length is
    /// processed if they differ.
    pub fn process_stereo(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }

        let left_slice = &mut left[..frames];
        let right_slice = &mut right[..frames];
        if !left_slice.iter().all(|s| s.is_finite()) || !right_slice.iter().all(|s| s.is_finite()) {
            left_slice.fill(0.0);
            right_slice.fill(0.0);
            self.error_count += 1;
            return;
        }

        self.apply_params();
        for i in 0..frames {
            let dry_l = left_slice[i];
            let dry_r = right_slice[i];
            let level_dbfs = self.detector.push_frame(dry_l, Some(dry_r));
            let gain_db = self.gain.process(level_dbfs, &self.params);
            let agc_gain = 10.0_f32.powf(gain_db * 0.05);
            let (comp_l, comp_r) = self
                .compressor
                .process_stereo(dry_l * agc_gain, dry_r * agc_gain);
            let (wet_l, wet_r) = self.limiter.process_stereo(comp_l, comp_r);
            let mix = self.bypass_mix.next();
            left_slice[i] = dry_l * mix + wet_l * (1.0 - mix);
            right_slice[i] = dry_r * mix + wet_r * (1.0 - mix);
        }
    }

    fn apply_params(&mut self) {
        self.gain.configure(&self.params);
        self.compressor.configure(&self.params);
        self.limiter.configure(&self.params);
        self.bypass_mix
            .set_target(if self.params.bypass { 1.0 } else { 0.0 });
    }
}
