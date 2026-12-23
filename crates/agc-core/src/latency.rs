use crate::params::Params;
use crate::stages::limiter::lookahead_samples;

/// Estimates the processing latency in samples for the given parameters.
///
/// The only latency is the limiter look-ahead. It is zero when the limiter is
/// disabled and 2 ms worth of samples when enabled.
#[must_use]
pub fn estimated_latency_samples(sample_rate: f32, params: &Params) -> usize {
    let params = params.sanitized();
    let sample_rate = if sample_rate.is_finite() && sample_rate > 0.0 {
        sample_rate
    } else {
        48_000.0
    };
    if params.limiter_enabled {
        lookahead_samples(sample_rate)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_limiter_adds_two_milliseconds_of_latency() {
        let params = Params::default();
        assert_eq!(estimated_latency_samples(48_000.0, &params), 96);
        assert_eq!(estimated_latency_samples(44_100.0, &params), 88);
    }

    #[test]
    fn disabled_limiter_has_zero_latency() {
        let params = Params {
            limiter_enabled: false,
            ..Params::default()
        };
        assert_eq!(estimated_latency_samples(48_000.0, &params), 0);
    }

    #[test]
    fn invalid_sample_rate_falls_back_to_48k() {
        let params = Params::default();
        assert_eq!(estimated_latency_samples(0.0, &params), 96);
        assert_eq!(estimated_latency_samples(f32::NAN, &params), 96);
    }
}
