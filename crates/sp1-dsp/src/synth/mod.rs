//! synth — SuperCollider-faithful synthesis primitives for the SP-1 voice ports.
//!
//! Every algorithm here mirrors the exact UGen implementation in the
//! SuperCollider server source (OscUGens/FilterUGens/DelayUGens/sc3-plugins),
//! because the voices being ported were tuned against THOSE implementations,
//! not textbook versions. Deviations from SC behavior:
//! - coefficients update per-sample rather than per-control-block with slopes —
//!   strictly smoother, and SC block boundaries are unreachable anyway
//! - WhiteNoise uses sp1-dsp's deterministic xorshift, not SC's RNG —
//!   noise-driven voice elements cannot bit-match SC by construction

pub mod osc;
pub mod filter;
pub mod delay;
pub mod envelope;
pub mod pan;
