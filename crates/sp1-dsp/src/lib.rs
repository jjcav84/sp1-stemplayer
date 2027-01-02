//! sp1-dsp — zero-dependency DSP core for the SP-1 stem player.
//!
//! Invariants (the wire contract):
//! - reference sample rate 48000 (SR); sample-rate agnostic processors come later
//! - denormal flushing (< 1e-20) in every recursive state
//! - compositional silence is sacred — dynamics never fill the gaps

#![cfg_attr(not(feature = "std"), no_std)]

#[macro_use]
extern crate alloc;

pub mod ftz;
pub mod math;

pub const SR: usize = 48000;

#[cfg(feature = "std")]
pub mod wav;
pub mod utility;
pub mod effects;
pub mod synth;
pub mod instruments;
pub mod machines;
pub mod swing;
pub mod mastering;
pub mod composition;
pub mod frontend;
#[cfg(feature = "std")]
pub mod render;
pub mod lonely;
pub mod render_lonely;
