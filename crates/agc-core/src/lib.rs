//! Automatic gain control DSP core.
//!
//! This crate is independent of OBS and OS APIs. The caller provides the
//! sample rate and the OBS layer is responsible for the 1ch/2ch rules.

mod chain;
mod latency;
mod params;
mod smooth;
mod stages;

pub use chain::Agc;
pub use latency::estimated_latency_samples;
pub use params::Params;
