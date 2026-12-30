//! Hysteresis gate with ramped open/close — ramps, not switches.
use crate::SR;
use crate::utility::*;

pub struct Gate {
    open_db: f32, close_db: f32, release_coef: f32, env: f32, open: bool, gain: f32,
}

impl Gate {
    pub fn new(open_db: f32, close_db: f32, release_ms: f32) -> Self {
        Gate {
            open_db, close_db,
            release_coef: (-1.0f32 / (release_ms * 0.001 * SR as f32)).exp(),
            env: 0.0, open: false, gain: 0.0,
        }
    }
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        let open_lin = 10f32.powf(self.open_db / 20.0);
        let close_lin = 10f32.powf(self.close_db / 20.0);
        // ramps, not switches: 5ms open, 20ms close — a decaying tail ends
        // in a fade, never a mid-sample chop
        let fade_up = 1.0f32 / (0.002 * SR as f32);
        let fade_dn = 1.0f32 / (0.020 * SR as f32);
        for f in frames.iter_mut() {
            let peak = f[0].abs().max(f[1].abs());
            self.env = if peak > self.env { peak } else { self.release_coef * self.env + (1.0 - self.release_coef) * peak };
            if self.env > open_lin { self.open = true; }
            if self.env < close_lin { self.open = false; }
            let target = if self.open { 1.0f32 } else { 0.0f32 };
            if self.gain < target { self.gain = (self.gain + fade_up).min(target); }
            if self.gain > target { self.gain = (self.gain - fade_dn).max(target); }
            f[0] *= self.gain; f[1] *= self.gain;
        }
    }
}

// RBJ biquad — stereo pair. kinds: highpass / lowpass, Q fixed butterworth 0.707

