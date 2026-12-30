//! Sie-Q: passive-style presence/air EQ.
use crate::SR;
use crate::utility::*;

pub fn sieq(frames: &mut [[f32; 2]]) {
    eq_chain(frames, &[
        (2, 900.0, 0.9, 2.2),     // wide musical presence bell
        (2, 10000.0, 0.71, 1.8),  // high shelf-ish air
    ]);
}

// ---- Crystallizer: granular reverse echo with pitch shift ----

