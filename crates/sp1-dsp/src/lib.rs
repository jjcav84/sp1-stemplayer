//! sp1-dsp — zero-dependency DSP core for the SP-1 stem player.
//!
//! Invariants (the wire contract):
//! - reference sample rate 48000 (SR); sample-rate agnostic processors come later
//! - denormal flushing (< 1e-20) in every recursive state
//! - compositional silence is sacred — dynamics never fill the gaps
pub const SR: usize = 48000;

pub mod wav;
pub mod utility;
pub mod effects;
pub mod synth;
pub mod instruments;
pub mod machines;
pub mod composition;
pub mod frontend;
pub mod render;
