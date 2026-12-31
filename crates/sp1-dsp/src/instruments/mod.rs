//! instruments — Rust ports of the SP-1 SuperCollider voice library.
//! Each voice is a per-trigger struct: instantiate with its parameters,
//! tick per sample, drop when `done` (SC doneAction:2 semantics).
//! Algorithms mirror instruments.scd exactly; the primitives mirror the SC
//! UGens they were tuned against.

pub mod brk;
pub mod apxperc;
pub mod pulseplus;
pub mod juno;
pub mod jupiter;
pub mod bell;
pub mod xbasekick;
pub mod xsnare;
pub mod xhat;
pub mod mbase;
pub mod matriarch;
