use std::f32::consts::{FRAC_1_SQRT_2, TAU};

/// Time constant of the RMS envelope follower.
const ENVELOPE_TAU_SECONDS: f64 = 0.050;
/// Detector-only high-pass cutoff. The audio output is never filtered.
const DETECTOR_HPF_HZ: f32 = 80.0;
const MIN_MEAN_SQUARE: f32 = 1e-20;

/// Stereo-linked RMS detector with a DC / rumble high-pass filter.
///
/// The high-pass filter only applies to the detector path; the output signal
/// is not filtered. Channel 0 is mono/L, channel 1 is R.
pub(crate) struct Detector {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: [f32; 2],
    z2: [f32; 2],
    envelope_coef: f32,
    mean_square: f32,
}

impl Detector {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let coeffs = HighPassCoeffs::new(DETECTOR_HPF_HZ, sample_rate);
        let envelope_coef = (-1.0 / (ENVELOPE_TAU_SECONDS * sample_rate as f64)).exp() as f32;
        Self {
            b0: coeffs.b0,
            b1: coeffs.b1,
            b2: coeffs.b2,
            a1: coeffs.a1,
            a2: coeffs.a2,
            z1: [0.0; 2],
            z2: [0.0; 2],
            envelope_coef,
            mean_square: 0.0,
        }
    }

    /// Feeds one frame and returns the smoothed RMS level in dBFS.
    ///
    /// When `right` is `Some`, both channels are high-passed and their mean
    /// power drives the shared envelope.
    pub(crate) fn push_frame(&mut self, left: f32, right: Option<f32>) -> f32 {
        let l = self.highpass(0, left);
        let power = match right {
            Some(right) => {
                let r = self.highpass(1, right);
                0.5 * (l * l + r * r)
            }
            None => l * l,
        };

        self.mean_square =
            self.envelope_coef * self.mean_square + (1.0 - self.envelope_coef) * power;
        if !self.mean_square.is_finite() {
            self.mean_square = f32::MAX.sqrt();
        }
        10.0 * self.mean_square.max(MIN_MEAN_SQUARE).log10()
    }

    fn highpass(&mut self, channel: usize, x: f32) -> f32 {
        let y = self.b0 * x + self.z1[channel];
        self.z1[channel] = self.b1 * x - self.a1 * y + self.z2[channel];
        self.z2[channel] = self.b2 * x - self.a2 * y;

        if self.z1[channel].abs() < 1e-30 {
            self.z1[channel] = 0.0;
        }
        if self.z2[channel].abs() < 1e-30 {
            self.z2[channel] = 0.0;
        }
        y
    }
}

#[derive(Clone, Copy)]
struct HighPassCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl HighPassCoeffs {
    fn new(cutoff_hz: f32, sample_rate: f32) -> Self {
        let w0 = TAU * cutoff_hz / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;

        Self {
            b0: (1.0 + cos_w0) * 0.5 / a0,
            b1: -(1.0 + cos_w0) / a0,
            b2: (1.0 + cos_w0) * 0.5 / a0,
            a1: -2.0 * cos_w0 / a0,
            a2: (1.0 - alpha) / a0,
        }
    }
}
