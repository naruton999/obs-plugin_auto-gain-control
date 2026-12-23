use std::f32::consts::{FRAC_1_SQRT_2, TAU};

use crate::params::Params;

/// Detector-only high-pass cutoff. The audio output is never filtered.
const DETECTOR_HPF_HZ: f32 = 80.0;
const MIN_ENV: f32 = 1e-20;

/// Stereo-linked soft-knee peak compressor.
///
/// The threshold is relative to the AGC target level so no per-microphone
/// calibration is needed. The detector runs through a high-pass filter so
/// low-frequency plosives do not trigger gain reduction. The dry/wet mix
/// provides parallel compression.
pub(crate) struct Compressor {
    sample_rate: f32,
    enabled: bool,

    threshold_db: f32,
    slope: f32,
    knee_db: f32,
    mix: f32,

    attack_ms: f32,
    release_ms: f32,
    attack_coef: f32,
    release_coef: f32,

    hpf: DetectorHpf,
    envelope: f32,
}

impl Compressor {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let defaults = Params::default();
        let mut compressor = Self {
            sample_rate,
            enabled: false,
            threshold_db: 0.0,
            slope: 0.0,
            knee_db: 0.0,
            mix: 1.0,
            attack_ms: defaults.comp_attack_ms,
            release_ms: defaults.comp_release_ms,
            attack_coef: envelope_coefficient(defaults.comp_attack_ms, sample_rate),
            release_coef: envelope_coefficient(defaults.comp_release_ms, sample_rate),
            hpf: DetectorHpf::new(sample_rate),
            envelope: 0.0,
        };
        compressor.configure(&defaults);
        compressor
    }

    pub(crate) fn configure(&mut self, params: &Params) {
        if !params.comp_enabled {
            self.enabled = false;
            self.reset();
            return;
        }
        if !self.enabled {
            self.enabled = true;
            self.reset();
        }

        self.threshold_db = params.target_dbfs + params.comp_threshold_offset_db;
        self.slope = 1.0 - 1.0 / params.comp_ratio.max(1.0);
        self.knee_db = params.comp_knee_db;
        self.mix = (params.comp_mix_percent * 0.01).clamp(0.0, 1.0);

        if self.attack_ms != params.comp_attack_ms {
            self.attack_ms = params.comp_attack_ms;
            self.attack_coef = envelope_coefficient(self.attack_ms, self.sample_rate);
        }
        if self.release_ms != params.comp_release_ms {
            self.release_ms = params.comp_release_ms;
            self.release_coef = envelope_coefficient(self.release_ms, self.sample_rate);
        }
    }

    pub(crate) fn process_mono(&mut self, x: f32) -> f32 {
        if !self.enabled {
            return x;
        }
        let gain = self.process_gain(x, None);
        x * (1.0 - self.mix + self.mix * gain)
    }

    pub(crate) fn process_stereo(&mut self, left: f32, right: f32) -> (f32, f32) {
        if !self.enabled {
            return (left, right);
        }
        let gain = self.process_gain(left, Some(right));
        let factor = 1.0 - self.mix + self.mix * gain;
        (left * factor, right * factor)
    }

    fn process_gain(&mut self, left: f32, right: Option<f32>) -> f32 {
        let filtered_left = self.hpf.process(0, left);
        let peak = match right {
            Some(right) => {
                let filtered_right = self.hpf.process(1, right);
                filtered_left.abs().max(filtered_right.abs())
            }
            None => filtered_left.abs(),
        };

        let coef = if peak > self.envelope {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.envelope += (peak - self.envelope) * coef;

        let env_db = 20.0 * self.envelope.max(MIN_ENV).log10();
        let reduction_db = gain_reduction_db(env_db - self.threshold_db, self.slope, self.knee_db);
        if reduction_db <= 0.0 {
            1.0
        } else {
            10.0_f32.powf(-reduction_db / 20.0)
        }
    }

    fn reset(&mut self) {
        self.hpf.reset();
        self.envelope = 0.0;
    }
}

/// Returns gain reduction in dB for an input overshoot above the threshold.
fn gain_reduction_db(over_db: f32, slope: f32, knee_db: f32) -> f32 {
    if knee_db <= 0.0 {
        if over_db > 0.0 { slope * over_db } else { 0.0 }
    } else {
        let half = knee_db * 0.5;
        if over_db <= -half {
            0.0
        } else if over_db >= half {
            slope * over_db
        } else {
            let shifted = over_db + half;
            slope * shifted * shifted / (2.0 * knee_db)
        }
    }
}

fn envelope_coefficient(tau_ms: f32, sample_rate: f32) -> f32 {
    let tau_samples = (tau_ms * 0.001) * sample_rate;
    (1.0 - (-1.0 / tau_samples).exp()).clamp(0.0, 1.0)
}

#[derive(Clone, Copy)]
struct HighPassCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

struct DetectorHpf {
    coeffs: HighPassCoeffs,
    z1: [f32; 2],
    z2: [f32; 2],
}

impl DetectorHpf {
    fn new(sample_rate: f32) -> Self {
        let w0 = TAU * DETECTOR_HPF_HZ / sample_rate;
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 / (2.0 * FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let coeffs = HighPassCoeffs {
            b0: (1.0 + cos_w0) * 0.5 / a0,
            b1: -(1.0 + cos_w0) / a0,
            b2: (1.0 + cos_w0) * 0.5 / a0,
            a1: -2.0 * cos_w0 / a0,
            a2: (1.0 - alpha) / a0,
        };
        Self {
            coeffs,
            z1: [0.0; 2],
            z2: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }

    fn process(&mut self, channel: usize, x: f32) -> f32 {
        let y = self.coeffs.b0 * x + self.z1[channel];
        self.z1[channel] = self.coeffs.b1 * x - self.coeffs.a1 * y + self.z2[channel];
        self.z2[channel] = self.coeffs.b2 * x - self.coeffs.a2 * y;

        if self.z1[channel].abs() < 1e-30 {
            self.z1[channel] = 0.0;
        }
        if self.z2[channel].abs() < 1e-30 {
            self.z2[channel] = 0.0;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| amp * (TAU * freq * i as f32 / SR).sin())
            .collect()
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt()
    }

    fn db(value: f32) -> f32 {
        20.0 * value.log10()
    }

    fn process_mono(compressor: &mut Compressor, input: &[f32]) -> Vec<f32> {
        input.iter().map(|&x| compressor.process_mono(x)).collect()
    }

    #[test]
    fn gain_reduction_curve_is_continuous_at_knee_edges() {
        let slope = 0.6;
        assert!((gain_reduction_db(6.0, slope, 0.0) - 3.6).abs() < 1e-5);
        assert!((gain_reduction_db(6.0, slope, 6.0) - 3.6).abs() < 1e-5);
        assert_eq!(gain_reduction_db(-3.0, slope, 6.0), 0.0);
        assert!((gain_reduction_db(0.0, slope, 6.0) - 0.45).abs() < 1e-5);
        assert!((gain_reduction_db(3.0, slope, 6.0) - 1.8).abs() < 1e-5);
        assert_eq!(gain_reduction_db(-0.1, slope, 0.0), 0.0);
        assert_eq!(gain_reduction_db(5.0, 0.0, 0.0), 0.0);
    }

    #[test]
    fn disabled_compressor_passes_input_unchanged() {
        let params = Params {
            comp_enabled: false,
            ..Params::default()
        }
        .sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);

        for &x in &[0.1_f32, -0.25, 0.5, 0.0, -0.33] {
            assert_eq!(compressor.process_mono(x), x);
        }
        assert_eq!(compressor.process_stereo(0.25, -0.5), (0.25, -0.5));
    }

    #[test]
    fn below_threshold_is_transparent() {
        let params = Params {
            comp_threshold_offset_db: 6.0,
            comp_knee_db: 6.0,
            ..Params::default()
        }
        .sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);

        let input = sine(1_000.0, 0.1, 4_800);
        let out = process_mono(&mut compressor, &input);
        for (a, b) in out.iter().zip(input.iter()) {
            assert!((a - b).abs() < 1e-7, "a = {a}, b = {b}");
        }
    }

    #[test]
    fn compresses_above_threshold_with_hard_knee_ratio() {
        let params = Params {
            target_dbfs: -18.0,
            comp_threshold_offset_db: 6.0,
            comp_ratio: 2.0,
            comp_attack_ms: 1.0,
            comp_release_ms: 200.0,
            comp_knee_db: 0.0,
            comp_mix_percent: 100.0,
            ..Params::default()
        }
        .sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);

        let input = sine(1_000.0, 0.5, 24_000);
        let out = process_mono(&mut compressor, &input);
        let tail = 12_000;
        let ratio_db = db(rms(&out[tail..]) / rms(&input[tail..]));
        // Peak is -6.02 dBFS; threshold is -12 dBFS; over = 5.98 dB.
        // slope = 1 - 1/2 = 0.5 -> about -2.99 dB.
        assert!((ratio_db - (-2.99)).abs() < 0.5, "ratio_db = {ratio_db}");
    }

    #[test]
    fn zero_mix_returns_dry_signal() {
        let params = Params {
            target_dbfs: -18.0,
            comp_threshold_offset_db: 0.0,
            comp_ratio: 10.0,
            comp_mix_percent: 0.0,
            ..Params::default()
        }
        .sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);

        let input = sine(1_000.0, 0.5, 4_800);
        let out = process_mono(&mut compressor, &input);
        for (a, b) in out.iter().zip(input.iter()) {
            assert_eq!(a, b);
        }
    }

    #[test]
    fn detector_hpf_prevents_low_frequency_gain_reduction() {
        let params = Params {
            target_dbfs: -18.0,
            comp_threshold_offset_db: 6.0,
            comp_ratio: 4.0,
            comp_attack_ms: 1.0,
            comp_release_ms: 200.0,
            comp_knee_db: 0.0,
            comp_mix_percent: 100.0,
            ..Params::default()
        }
        .sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);

        // 40 Hz is attenuated by the detector HPF below the threshold, so the
        // gain stays at unity even though the raw peak is above threshold.
        let input = sine(40.0, 0.5, 48_000);
        let out = process_mono(&mut compressor, &input);
        let tail = 24_000;
        let ratio = rms(&out[tail..]) / rms(&input[tail..]);
        assert!((ratio - 1.0).abs() < 0.01, "ratio = {ratio}");
    }

    #[test]
    fn stereo_link_applies_the_louder_channel_gain_to_both() {
        let params = Params {
            target_dbfs: -18.0,
            comp_threshold_offset_db: 6.0,
            comp_ratio: 2.0,
            comp_attack_ms: 1.0,
            comp_release_ms: 200.0,
            comp_knee_db: 0.0,
            comp_mix_percent: 100.0,
            ..Params::default()
        }
        .sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);

        let len = 24_000;
        let left_in = sine(1_000.0, 0.1, len);
        let right_in = sine(1_000.0, 0.5, len);
        let mut left_out = Vec::with_capacity(len);
        let mut right_out = Vec::with_capacity(len);
        for (&l, &r) in left_in.iter().zip(right_in.iter()) {
            let (l, r) = compressor.process_stereo(l, r);
            left_out.push(l);
            right_out.push(r);
        }

        let tail = 12_000;
        let left_ratio = rms(&left_out[tail..]) / rms(&left_in[tail..]);
        let right_ratio = rms(&right_out[tail..]) / rms(&right_in[tail..]);
        assert!(
            (left_ratio - right_ratio).abs() < 1e-3,
            "left_ratio = {left_ratio}, right_ratio = {right_ratio}"
        );
        assert!(right_ratio < 0.85, "right_ratio = {right_ratio}");
    }

    #[test]
    fn attack_time_controls_onset_of_compression() {
        let fast = Params {
            comp_attack_ms: 1.0,
            comp_ratio: 4.0,
            comp_knee_db: 0.0,
            ..Params::default()
        }
        .sanitized();
        let slow = Params {
            comp_attack_ms: 100.0,
            ..fast
        }
        .sanitized();

        let input = sine(1_000.0, 0.5, 2_400);
        let mut fast_comp = Compressor::new(SR);
        fast_comp.configure(&fast);
        let fast_out = process_mono(&mut fast_comp, &input);
        let mut slow_comp = Compressor::new(SR);
        slow_comp.configure(&slow);
        let slow_out = process_mono(&mut slow_comp, &input);

        let within_block = |buf: &[f32]| rms(&buf[480..]);
        assert!(
            within_block(&fast_out) < within_block(&slow_out) * 0.97,
            "fast = {}, slow = {}",
            within_block(&fast_out),
            within_block(&slow_out)
        );
    }

    #[test]
    fn release_returns_toward_unity_after_a_loud_burst() {
        let params = Params {
            comp_threshold_offset_db: 6.0,
            comp_ratio: 4.0,
            comp_attack_ms: 1.0,
            comp_release_ms: 20.0,
            comp_knee_db: 0.0,
            comp_mix_percent: 100.0,
            ..Params::default()
        }
        .sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);

        let mut input = sine(1_000.0, 0.5, 9_600);
        input.extend(sine(1_000.0, 0.05, 14_400));
        let out = process_mono(&mut compressor, &input);
        let tail = input.len() - 2_400;
        let ratio = rms(&out[tail..]) / rms(&input[tail..]);
        assert!(ratio > 0.98, "ratio after release = {ratio}");
        assert!(rms(&out[8_000..9_600]) < rms(&input[8_000..9_600]) * 0.8);
    }

    #[test]
    fn processes_stereo_above_threshold() {
        let params = Params::default().sanitized();
        let mut compressor = Compressor::new(SR);
        compressor.configure(&params);
        let (l, r) = compressor.process_stereo(0.25, -0.25);
        assert!(l.is_finite() && r.is_finite());
    }
}
