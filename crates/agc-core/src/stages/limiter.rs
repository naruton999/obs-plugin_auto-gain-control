use crate::params::Params;

/// Fixed look-ahead time in seconds.
const LOOKAHEAD_SECONDS: f64 = 0.002;
/// Number of time constants used by the look-ahead attack ramp.
const ATTACK_TIME_CONSTANTS: f32 = 6.0;

/// Look-ahead length in samples for a sample rate.
pub(crate) fn lookahead_samples(sample_rate: f32) -> usize {
    ((LOOKAHEAD_SECONDS * sample_rate as f64).round() as usize).max(1)
}

/// Stereo-linked look-ahead peak limiter.
///
/// Audio is delayed by `lookahead` samples. The gain envelope sees the
/// required gain over the look-ahead window and starts reducing early, then
/// clamps at the required gain of the sample being output so the sample peak
/// never exceeds the ceiling. Release is exponential with `release_ms`.
pub(crate) struct Limiter {
    sample_rate: f32,
    lookahead: usize,
    enabled: bool,

    ceiling_linear: f32,
    release_ms: f32,
    release_coef: f32,
    attack_coef: f32,

    delay: [Vec<f32>; 2],
    delay_pos: usize,

    peaks: Vec<f32>,
    ring_pos: usize,

    gain: f32,
}

impl Limiter {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let lookahead = lookahead_samples(sample_rate);
        let defaults = Params::default();
        let mut limiter = Self {
            sample_rate,
            lookahead,
            enabled: false,
            ceiling_linear: 1.0,
            release_ms: defaults.limiter_release_ms,
            release_coef: release_coefficient(defaults.limiter_release_ms, sample_rate),
            attack_coef: 1.0 - (-ATTACK_TIME_CONSTANTS / lookahead as f32).exp(),
            delay: [vec![0.0; lookahead], vec![0.0; lookahead]],
            delay_pos: 0,
            peaks: vec![0.0; lookahead + 1],
            ring_pos: 0,
            gain: 1.0,
        };
        limiter.configure(&defaults);
        limiter
    }

    pub(crate) fn configure(&mut self, params: &Params) {
        if !params.limiter_enabled {
            self.enabled = false;
            self.reset();
            return;
        }
        if !self.enabled {
            self.enabled = true;
            self.reset();
        }

        self.ceiling_linear = 10.0_f32.powf(params.limiter_ceiling_dbfs / 20.0);
        if self.release_ms != params.limiter_release_ms {
            self.release_ms = params.limiter_release_ms;
            self.release_coef = release_coefficient(self.release_ms, self.sample_rate);
        }
    }

    #[cfg(test)]
    pub(crate) fn latency_samples(&self) -> usize {
        if self.enabled { self.lookahead } else { 0 }
    }

    pub(crate) fn process_mono(&mut self, x: f32) -> f32 {
        self.process_frame(x, None).0
    }

    pub(crate) fn process_stereo(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (left, right) = self.process_frame(left, Some(right));
        (left, right.unwrap_or(0.0))
    }

    fn process_frame(&mut self, left: f32, right: Option<f32>) -> (f32, Option<f32>) {
        if !self.enabled {
            return (left, right);
        }

        // Delay the dry audio by the look-ahead length.
        let delay_pos = self.delay_pos;
        let delayed_left = self.delay[0][delay_pos];
        self.delay[0][delay_pos] = left;
        let delayed_right = if let Some(right) = right {
            let delayed_right = self.delay[1][delay_pos];
            self.delay[1][delay_pos] = right;
            Some(delayed_right)
        } else {
            None
        };
        self.delay_pos = (delay_pos + 1) % self.lookahead;

        let peak = match right {
            Some(right) => left.abs().max(right.abs()),
            None => left.abs(),
        };

        // `peaks` keeps the last look-ahead + 1 input peaks. After writing
        // the current peak, `(ring_pos + 1) % len` is the peak that is being
        // output right now (delayed by `lookahead` samples).
        let slot = self.ring_pos;
        self.peaks[slot] = peak;
        let next = (slot + 1) % self.peaks.len();
        let required_peak = self.peaks[next];
        self.ring_pos = next;

        let window_peak = self
            .peaks
            .iter()
            .fold(0.0_f32, |acc, &value| acc.max(value));
        let lookahead_gain = gain_for_peak(window_peak, self.ceiling_linear);
        let required_gain = gain_for_peak(required_peak, self.ceiling_linear);

        if lookahead_gain < self.gain {
            self.gain += (lookahead_gain - self.gain) * self.attack_coef;
        } else {
            self.gain += (lookahead_gain - self.gain) * self.release_coef;
        }

        // Guarantee the sample peak of the delayed output never exceeds the
        // ceiling, even while the smooth attack ramp is still converging.
        let out_gain = self.gain.min(required_gain);
        self.gain = out_gain;

        (
            delayed_left * out_gain,
            delayed_right.map(|value| value * out_gain),
        )
    }

    fn reset(&mut self) {
        self.delay[0].fill(0.0);
        self.delay[1].fill(0.0);
        self.delay_pos = 0;
        self.peaks.fill(0.0);
        self.ring_pos = 0;
        self.gain = 1.0;
    }
}

fn gain_for_peak(peak: f32, ceiling: f32) -> f32 {
    if peak > ceiling { ceiling / peak } else { 1.0 }
}

fn release_coefficient(tau_ms: f32, sample_rate: f32) -> f32 {
    let tau_samples = (tau_ms * 0.001) * sample_rate;
    (1.0 - (-1.0 / tau_samples).exp()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| amp * (TAU * freq * i as f32 / SR).sin())
            .collect()
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt()
    }

    fn process_mono(limiter: &mut Limiter, input: &[f32]) -> Vec<f32> {
        input.iter().map(|&x| limiter.process_mono(x)).collect()
    }

    #[test]
    fn disabled_limiter_passes_through_without_latency() {
        let params = Params {
            limiter_enabled: false,
            ..Params::default()
        }
        .sanitized();
        let mut limiter = Limiter::new(SR);
        limiter.configure(&params);

        assert_eq!(limiter.latency_samples(), 0);
        for &x in &[0.1_f32, -0.25, 2.0, 0.0, -1.5] {
            assert_eq!(limiter.process_mono(x), x);
        }
    }

    #[test]
    fn lookahead_delays_signal_and_reports_latency() {
        let params = Params {
            limiter_enabled: true,
            limiter_ceiling_dbfs: 0.0,
            ..Params::default()
        }
        .sanitized();
        let mut limiter = Limiter::new(SR);
        limiter.configure(&params);
        let latency = limiter.latency_samples();
        assert_eq!(latency, 96);

        let input: Vec<f32> = (0..latency + 4).map(|i| 0.001 * (i as f32 + 1.0)).collect();
        let out = process_mono(&mut limiter, &input);
        assert!(out[..latency].iter().all(|s| *s == 0.0));
        for i in 0..input.len() - latency {
            assert!(
                (out[latency + i] - input[i]).abs() < 1e-7,
                "i = {i}, out = {}, input = {}",
                out[latency + i],
                input[i]
            );
        }
    }

    #[test]
    fn limits_peaks_to_ceiling() {
        let params = Params {
            limiter_enabled: true,
            limiter_ceiling_dbfs: -1.0,
            limiter_release_ms: 60.0,
            ..Params::default()
        }
        .sanitized();
        let mut limiter = Limiter::new(SR);
        limiter.configure(&params);
        let ceiling = 10.0_f32.powf(-1.0 / 20.0);

        let input = sine(1_000.0, 2.0, 24_000);
        let out = process_mono(&mut limiter, &input);
        let peak = out.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        assert!(
            peak <= ceiling * (1.0 + 1e-5),
            "peak = {peak}, ceiling = {ceiling}"
        );
        assert!(peak > ceiling * 0.95, "peak = {peak}");
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn stereo_link_uses_the_louder_channel_for_both() {
        let params = Params {
            limiter_enabled: true,
            limiter_ceiling_dbfs: -1.0,
            limiter_release_ms: 60.0,
            ..Params::default()
        }
        .sanitized();
        let mut limiter = Limiter::new(SR);
        limiter.configure(&params);

        let len = 24_000;
        let left_in = sine(1_000.0, 0.5, len);
        let right_in = sine(1_000.0, 1.5, len);
        let mut left_out = Vec::with_capacity(len);
        let mut right_out = Vec::with_capacity(len);
        for (&l, &r) in left_in.iter().zip(right_in.iter()) {
            let (l, r) = limiter.process_stereo(l, r);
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
        assert!(right_ratio < 0.8, "right_ratio = {right_ratio}");
    }

    #[test]
    fn release_recovers_gain_after_a_loud_burst() {
        let params = Params {
            limiter_enabled: true,
            limiter_ceiling_dbfs: -1.0,
            limiter_release_ms: 20.0,
            ..Params::default()
        }
        .sanitized();
        let mut limiter = Limiter::new(SR);
        limiter.configure(&params);

        let mut input = sine(1_000.0, 1.5, 4_800);
        input.extend(sine(1_000.0, 0.1, 14_400));
        let out = process_mono(&mut limiter, &input);
        let tail = input.len() - 4_800;
        let ratio = rms(&out[tail..]) / rms(&input[tail..]);
        assert!(ratio > 0.98, "ratio after release = {ratio}");
    }
}
