//! ds404 — Drawmer DS404 quad noise gate. the Drawmer signature is
//! frequency-conscious gating: variable key filters in the sidechain mean
//! the gate opens for the INSTRUMENT you tuned it to, not whatever is
//! loudest. kick drum gates that ignore cymbal bleed, snare gates that
//! ignore the hi-hat.
//!   - state machine: closed → attack → open → hold → release → closed
//!   - key filter: HP + LP in the detector path
//!   - duck mode: inverted logic — loud key ATTENUATES (broadcast ducking)

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

pub struct Ds404Channel {
    env: f32,
    state: u8, // 0 closed 1 attack 2 open 3 hold 4 release
    hold_count: usize,
    gain: f32,
    pub threshold: f32,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub release_ms: f32,
    pub duck: bool,
    // key filter state — the Drawmer frequency-conscious part
    hp_x1: f32, hp_y1: f32,
    lp_y1: f32,
    pub key_hp_hz: f32,
    pub key_lp_hz: f32,
    sr: f32,
}

impl Ds404Channel {
    pub fn new(sr: f32) -> Self {
        Ds404Channel {
            env: 0.0, state: 0, hold_count: 0, gain: 0.0,
            threshold: 0.1,
            attack_ms: 0.5, hold_ms: 50.0, release_ms: 200.0,
            duck: false,
            hp_x1: 0.0, hp_y1: 0.0, lp_y1: 0.0,
            key_hp_hz: 20.0, key_lp_hz: 20000.0,
            sr,
        }
    }

    fn key_filter(&mut self, x: f32) -> f32 {
        // HP
        let rc = 1.0 / (2.0 * core::f32::consts::PI * self.key_hp_hz.max(10.0));
        let dt = 1.0 / self.sr;
        let a = rc / (rc + dt);
        let hp = a * (self.hp_y1 + x - self.hp_x1);
        self.hp_x1 = x;
        self.hp_y1 = hp;
        // LP
        let rc2 = 1.0 / (2.0 * core::f32::consts::PI * self.key_lp_hz.min(self.sr * 0.4));
        let a2 = dt / (rc2 + dt);
        self.lp_y1 += a2 * (hp - self.lp_y1);
        self.lp_y1
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let key = self.key_filter(x).abs();
        // fast detector
        self.env = if key > self.env { key } else { self.env * 0.9995 };
        let open_now = self.env > self.threshold;

        // state machine
        let target = match self.state {
            0 => if open_now { self.state = 1; 1.0 } else { 0.0 },
            1 => {
                if self.gain >= 0.99 { self.state = 2; }
                if !open_now && self.gain < 0.05 { self.state = 0; }
                1.0
            }
            2 => {
                if !open_now {
                    self.state = 3;
                    self.hold_count = (self.hold_ms * 0.001 * self.sr) as usize;
                }
                1.0
            }
            3 => {
                if open_now { self.state = 2; 1.0 }
                else if self.hold_count == 0 { self.state = 4; 0.0 }
                else { self.hold_count -= 1; 1.0 }
            }
            4 => {
                if open_now { self.state = 1; 1.0 }
                else if self.gain < 0.01 { self.state = 0; 0.0 }
                else { 0.0 }
            }
            _ => 0.0,
        };

        let atk = 1.0 - (-1.0 / (self.attack_ms * 0.001 * self.sr)).exp();
        let rel = 1.0 - (-1.0 / (self.release_ms * 0.001 * self.sr)).exp();
        if target > self.gain {
            self.gain += (target - self.gain) * atk;
        } else {
            self.gain -= self.gain * rel;
        }

        if self.duck {
            // duck mode inverts: open gate = attenuated output (broadcasting:
            // the DJ's voice ducks the music)
            x * (1.0 - self.gain * 0.9)
        } else {
            x * self.gain
        }
    }
}

pub struct Ds404 {
    pub ch: alloc::vec::Vec<Ds404Channel>,
}

impl Ds404 {
    /// the DS404 is a QUAD gate — four independent channels in one box
    pub fn new(sr: f32) -> Self {
        Ds404 { ch: (0..4).map(|_| Ds404Channel::new(sr)).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_attenuates_silence_passes_signal() {
        let sr = 48000.0;
        let mut g = Ds404Channel::new(sr);
        g.threshold = 0.1;
        // noise floor then a loud burst then noise again
        let mut noise_out = 0.0f32;
        let mut burst_out = 0.0f32;
        for i in 0..48000 {
            let loud = i > 12000 && i < 24000;
            let x = if loud {
                (2.0 * core::f32::consts::PI * 100.0 * i as f32 / sr).sin() * 0.5
            } else {
                (i as f32 * 12.9898).sin() * 0.01 // noise floor hash-ish
            };
            let y = g.tick(x);
            if i > 2000 && i < 11000 { noise_out = noise_out.max(y.abs()); }
            if i > 14000 && i < 23000 { burst_out = burst_out.max(y.abs()); }
        }
        eprintln!("gate: noise passes at {:.4}, burst at {:.3}", noise_out, burst_out);
        assert!(burst_out > 0.3, "burst must pass: {}", burst_out);
        assert!(noise_out < 0.005, "noise floor must be gated: {}", noise_out);
    }

    #[test]
    fn key_filter_frequency_consciousness() {
        // THE Drawmer signature: with the key filter tuned low, a hi-hat
        // burst must NOT open the gate while a kick burst must
        let sr = 48000.0;
        let gate_response = |freq: f32| -> f32 {
            let mut g = Ds404Channel::new(sr);
            g.threshold = 0.08;
            g.key_hp_hz = 30.0;
            g.key_lp_hz = 150.0; // tuned for kick
            let mut out = 0.0f32;
            for i in 0..24000 {
                let x = (2.0 * core::f32::consts::PI * freq * i as f32 / sr).sin() * 0.4;
                let y = g.tick(x);
                if i > 10000 { out = out.max(y.abs()); }
            }
            out
        };
        let kick = gate_response(60.0);
        let hat = gate_response(8000.0);
        eprintln!("frequency consciousness: kick {:.3} vs hat {:.3}", kick, hat);
        assert!(kick > 0.2, "kick must open the low-tuned gate: {}", kick);
        assert!(hat < kick * 0.3, "hat must NOT open it: {} vs {}", hat, kick);
    }

    #[test]
    fn hold_keeps_gate_open_through_dips() {
        // between drum hits the envelope dips below threshold — hold time
        // keeps the gate open so the decay isn't chopped
        let sr = 48000.0;
        let mut g = Ds404Channel::new(sr);
        g.threshold = 0.1;
        g.hold_ms = 100.0;
        g.release_ms = 100.0;
        // decaying burst: envelope crosses threshold during decay
        let mut late_gain = 0.0f32;
        for i in 0..48000 {
            let t = i as f32 / sr;
            let x = if i < 2400 {
                (2.0 * core::f32::consts::PI * 100.0 * t).sin() * 0.6 * (-t * 8.0).exp()
            } else { 0.0 };
            let y = g.tick(x);
            // 60ms after the burst ends — inside hold — output should still pass
            if i > 2400 + 2880 && i < 2400 + 3800 && x == 0.0 {
                late_gain = g.gain;
            }
        }
        eprintln!("gain during hold window: {:.2}", late_gain);
        assert!(late_gain > 0.5, "hold must keep the gate open: {}", late_gain);
    }

    #[test]
    fn duck_mode_attenuates_when_open() {
        let sr = 48000.0;
        let mut g = Ds404Channel::new(sr);
        g.duck = true;
        g.threshold = 0.1;
        let mut quiet_level = 0.0f32;
        let mut loud_level = 0.0f32;
        for i in 0..24000 {
            let x = (2.0 * core::f32::consts::PI * 200.0 * i as f32 / sr).sin()
                * if i < 12000 { 0.02 } else { 0.5 };
            let y = g.tick(x);
            if i > 4000 && i < 11000 { quiet_level = quiet_level.max(y.abs()); }
            if i > 16000 { loud_level = loud_level.max(y.abs() / 0.5); } // normalized
        }
        eprintln!("duck: quiet passes {:.3}, loud ducked to {:.3} relative", quiet_level, loud_level);
        assert!(loud_level < 0.3, "loud key must duck the output: {}", loud_level);
    }
}
