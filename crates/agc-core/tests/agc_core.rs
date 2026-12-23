use std::f32::consts::TAU;

use agc_core::{Agc, Params};

const SR: f32 = 48_000.0;

fn sine(freq: f32, amp: f32, len: usize, sample_rate: f32) -> Vec<f32> {
    (0..len)
        .map(|i| amp * (TAU * freq * i as f32 / sample_rate).sin())
        .collect()
}

fn rms(buf: &[f32]) -> f32 {
    (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt()
}

fn db(value: f32) -> f32 {
    20.0 * value.log10()
}

/// Parameters that isolate the AGC from the compressor and limiter.
fn agc_only() -> Params {
    Params {
        comp_enabled: false,
        limiter_enabled: false,
        ..Params::default()
    }
}

fn tail(buf: &[f32], seconds: f32, sample_rate: f32) -> &[f32] {
    let skip = buf.len().saturating_sub((seconds * sample_rate) as usize);
    &buf[skip..]
}

fn process_blocks(chain: &mut Agc, input: &[f32], block: usize) -> Vec<f32> {
    let mut out = input.to_vec();
    for chunk in out.chunks_mut(block) {
        chain.process(chunk);
    }
    out
}

fn process_stereo_blocks(
    chain: &mut Agc,
    left: &[f32],
    right: &[f32],
    block: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut left_out = left.to_vec();
    let mut right_out = right.to_vec();
    for (l, r) in left_out.chunks_mut(block).zip(right_out.chunks_mut(block)) {
        chain.process_stereo(l, r);
    }
    (left_out, right_out)
}

#[test]
fn boosts_quiet_signal_to_target() {
    let input = sine(1_000.0, 0.05, (SR * 3.0) as usize, SR);
    let mut chain = Agc::new(SR);
    chain.set_params(agc_only());
    let out = process_blocks(&mut chain, &input, 480);

    let level = db(rms(tail(&out, 0.5, SR)));
    assert!((level - (-18.0)).abs() < 0.5, "level = {level}");
    assert!(out.iter().all(|s| s.is_finite()));
}

#[test]
fn cuts_loud_signal_to_target() {
    let input = sine(1_000.0, 0.5, (SR * 2.0) as usize, SR);
    let mut chain = Agc::new(SR);
    chain.set_params(agc_only());
    let out = process_blocks(&mut chain, &input, 480);

    let level = db(rms(tail(&out, 0.5, SR)));
    assert!((level - (-18.0)).abs() < 0.5, "level = {level}");
    assert!(out.iter().all(|s| s.is_finite()));
}

#[test]
fn clamps_gain_to_max_boost() {
    let input = sine(1_000.0, 0.05, (SR * 3.0) as usize, SR);
    let mut chain = Agc::new(SR);
    chain.set_params(Params {
        max_gain_db: 6.0,
        ..agc_only()
    });
    let out = process_blocks(&mut chain, &input, 480);

    let gain = db(rms(tail(&out, 0.5, SR)) / rms(tail(&input, 0.5, SR)));
    assert!((gain - 6.0).abs() < 0.3, "gain = {gain}");
    assert!(
        (chain.gain_db() - 6.0).abs() < 0.1,
        "gain_db = {}",
        chain.gain_db()
    );
}

#[test]
fn clamps_gain_to_max_cut() {
    let input = sine(1_000.0, 0.5, (SR * 2.0) as usize, SR);
    let mut chain = Agc::new(SR);
    chain.set_params(Params {
        min_gain_db: -3.0,
        ..agc_only()
    });
    let out = process_blocks(&mut chain, &input, 480);

    let gain = db(rms(tail(&out, 0.5, SR)) / rms(tail(&input, 0.5, SR)));
    assert!((gain - (-3.0)).abs() < 0.3, "gain = {gain}");
    assert!(
        (chain.gain_db() - (-3.0)).abs() < 0.1,
        "gain_db = {}",
        chain.gain_db()
    );
}

#[test]
fn silence_hold_stops_gain_increase() {
    let mut chain = Agc::new(SR);
    chain.set_params(agc_only());
    let tone = sine(1_000.0, 0.05, (SR * 3.0) as usize, SR);
    let mut tone_buf = tone.clone();
    chain.process(&mut tone_buf);
    let gain_before_silence = chain.gain_db();
    assert!(
        (gain_before_silence - 11.0).abs() < 0.5,
        "gain_before_silence = {gain_before_silence}"
    );

    let mut silence = vec![0.0_f32; (SR * 2.0) as usize];
    chain.process(&mut silence);
    let gain_after_silence = chain.gain_db();

    // The gain may rise slightly while the envelope decays below the
    // threshold, but it must freeze well below the maximum boost.
    assert!(
        gain_after_silence >= gain_before_silence - 0.05,
        "gain_after_silence = {gain_after_silence}"
    );
    assert!(
        gain_after_silence < 16.0,
        "gain_after_silence = {gain_after_silence}"
    );

    let mut more_silence = vec![0.0_f32; (SR * 1.0) as usize];
    chain.process(&mut more_silence);
    assert!(
        (chain.gain_db() - gain_after_silence).abs() < 1e-4,
        "gain moved while held: {} -> {}",
        gain_after_silence,
        chain.gain_db()
    );

    // Once a normal signal returns, gain control resumes.
    let mut resumed = sine(1_000.0, 0.05, (SR * 1.5) as usize, SR);
    chain.process(&mut resumed);
    assert!(
        (chain.gain_db() - 11.0).abs() < 1.0,
        "resumed gain = {}",
        chain.gain_db()
    );
}

#[test]
fn zero_input_stays_silent() {
    let mut chain = Agc::new(SR);
    let mut buf = vec![0.0_f32; (SR * 1.0) as usize];
    chain.process(&mut buf);

    assert!(buf.iter().all(|s| *s == 0.0));
    assert_eq!(chain.gain_db(), 0.0);
    assert_eq!(chain.error_count(), 0);
}

#[test]
fn gain_reduction_is_faster_than_gain_increase() {
    let mut chain = Agc::new(SR);
    chain.set_params(agc_only());

    let mut loud = sine(1_000.0, 0.5, (SR * 0.2) as usize, SR);
    chain.process(&mut loud);
    let gain_after_loud = chain.gain_db();
    assert!(
        gain_after_loud < -5.0,
        "gain_after_loud = {gain_after_loud}"
    );

    let mut quiet = sine(1_000.0, 0.05, (SR * 0.1) as usize, SR);
    chain.process(&mut quiet);
    let gain_after_quiet = chain.gain_db();
    assert!(
        gain_after_quiet > gain_after_loud + 1.0,
        "gain did not move toward target: {gain_after_loud} -> {gain_after_quiet}"
    );
    assert!(
        gain_after_quiet < 0.0,
        "release was too fast: gain = {gain_after_quiet}"
    );
}

#[test]
fn stereo_link_applies_same_gain_and_keeps_balance() {
    let len = (SR * 3.0) as usize;
    let left_in = sine(1_000.0, 0.05, len, SR);
    let right_in = sine(1_000.0, 0.10, len, SR);

    let mut chain = Agc::new(SR);
    chain.set_params(agc_only());
    let (left_out, right_out) = process_stereo_blocks(&mut chain, &left_in, &right_in, 480);

    let left_ratio = rms(tail(&left_out, 0.5, SR)) / rms(tail(&left_in, 0.5, SR));
    let right_ratio = rms(tail(&right_out, 0.5, SR)) / rms(tail(&right_in, 0.5, SR));

    assert!(
        (left_ratio - right_ratio).abs() < 1e-4,
        "left_ratio = {left_ratio}, right_ratio = {right_ratio}"
    );
    let gain = db(left_ratio);
    assert!((gain - 7.05).abs() < 0.5, "gain = {gain}");

    let balance = rms(tail(&right_out, 0.5, SR)) / rms(tail(&left_out, 0.5, SR));
    assert!((balance - 2.0).abs() < 0.01, "balance = {balance}");
}

#[test]
fn nan_and_inf_zero_the_block() {
    let mut chain = Agc::new(SR);
    let mut buf = [
        0.1,
        f32::NAN,
        0.2,
        f32::INFINITY,
        -0.1,
        f32::NEG_INFINITY,
        0.3,
        0.0,
    ];
    chain.process(&mut buf);

    assert!(buf.iter().all(|s| *s == 0.0));
    assert_eq!(chain.error_count(), 1);

    let mut ok = sine(1_000.0, 0.25, 480, SR);
    chain.process(&mut ok);
    assert!(ok.iter().all(|s| s.is_finite()));
    assert_eq!(chain.error_count(), 1);
}

#[test]
fn nan_in_one_stereo_channel_zeroes_both() {
    let mut chain = Agc::new(SR);
    let mut left = [0.1_f32; 8];
    let mut right = [0.2_f32; 8];
    right[3] = f32::NAN;
    chain.process_stereo(&mut left, &mut right);

    assert!(left.iter().all(|s| *s == 0.0));
    assert!(right.iter().all(|s| *s == 0.0));
    assert_eq!(chain.error_count(), 1);
}

#[test]
fn block_size_does_not_change_output() {
    let input = sine(1_000.0, 0.05, (SR * 1.0) as usize, SR);
    let mut one_shot = Agc::new(SR);
    let mut small_blocks = Agc::new(SR);

    let out_one_shot = process_blocks(&mut one_shot, &input, input.len());
    let out_small_blocks = process_blocks(&mut small_blocks, &input, 48);

    for (a, b) in out_one_shot.iter().zip(out_small_blocks.iter()) {
        assert!((a - b).abs() < 1e-6, "a = {a}, b = {b}");
    }
}

#[test]
fn works_at_44k1_and_48k() {
    for sample_rate in [44_100.0_f32, 48_000.0] {
        let input = sine(1_000.0, 0.05, (sample_rate * 3.0) as usize, sample_rate);
        let mut chain = Agc::new(sample_rate);
        chain.set_params(agc_only());
        let out = process_blocks(&mut chain, &input, 480);

        let level = db(rms(tail(&out, 0.5, sample_rate)));
        assert!(
            (level - (-18.0)).abs() < 0.6,
            "sample_rate = {sample_rate}, level = {level}"
        );
        assert!(out.iter().all(|s| s.is_finite()));
    }
}

#[test]
fn bypass_outputs_dry_signal_after_crossfade() {
    let input = sine(1_000.0, 0.25, (SR * 0.5) as usize, SR);
    let mut chain = Agc::new(SR);
    chain.set_params(Params {
        bypass: true,
        ..Params::default()
    });
    let out = process_blocks(&mut chain, &input, 480);

    let out_tail = tail(&out, 0.2, SR);
    let expected = tail(&input, 0.2, SR);
    for (a, b) in out_tail.iter().zip(expected.iter()) {
        assert!((a - b).abs() < 1e-6, "a = {a}, b = {b}");
    }
}

#[test]
fn default_params_enable_compressor_and_limiter() {
    let params = Params::default();
    assert!(params.comp_enabled);
    assert!(params.limiter_enabled);
}

#[test]
fn latency_tracks_limiter_enabled_state() {
    let mut chain = Agc::new(SR);
    assert_eq!(chain.latency_samples(), 96);

    chain.set_params(Params {
        limiter_enabled: false,
        ..Params::default()
    });
    assert_eq!(chain.latency_samples(), 0);

    let chain_44k = Agc::new(44_100.0);
    assert_eq!(chain_44k.latency_samples(), 88);
}

#[test]
fn default_dynamics_keeps_hot_input_under_ceiling() {
    let input = sine(1_000.0, 2.0, (SR * 0.1) as usize, SR);
    let mut chain = Agc::new(SR);
    let out = process_blocks(&mut chain, &input, 480);

    let ceiling = 10.0_f32.powf(-3.0 / 20.0);
    let peak = out.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
    assert!(
        peak <= ceiling * (1.0 + 1e-4),
        "peak = {peak}, ceiling = {ceiling}"
    );
    assert!(out.iter().all(|s| s.is_finite()));
}
