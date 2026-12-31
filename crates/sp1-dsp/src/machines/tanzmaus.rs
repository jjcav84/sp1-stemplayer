//! tanzmaus — MFB Tanzmaus analog drums: BD/SD/TT are transistor circuits.
//! The Tanzmaus kick is famously aggressive — deep body under a clicky,
//! drive-able attack. Snare is twin resonant peaks + noise, toms are
//! sine-with-pitch-fall. Hats/cymbals on the real unit are digital —
//! modeled with our metallic cluster in the same spirit.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::synth::envelope::EnvGen;
use crate::synth::filter::{Bpf, Hpf};
use crate::synth::osc::{Noise, SinOsc};
use crate::synth::pan::pan2;

/// Tanzmaus BD — analog kick: sine body + fast pitch fall + click + drive.
/// tune = base pitch in Hz (the machine's sweepable core),
/// attack = click level, decay = note length, drive = post-drive.
pub struct TanzKick {
    env: EnvGen, penv: EnvGen, cenv: EnvGen,
    body: SinOsc, click_hpf: Hpf, noise: Noise,
    freq: f32, click: f32, drive: f32,
    pub done: bool,
}

impl TanzKick {
    pub fn new(sr: f32, freq: f32, amp: f32, decay: f32, click: f32, drive: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.001, decay, -3.0);
        env.scale = amp;
        TanzKick {
            env,
            penv: EnvGen::perc(sr, 0.0005, 0.03, -5.0),
            cenv: EnvGen::perc(sr, 0.0005, 0.008, -4.0),
            body: SinOsc::new(sr),
            click_hpf: Hpf::new(sr, 2500.0),
            noise: Noise::new(0x7117),
            freq, click, drive: drive.clamp(1.0, 8.0),
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let penv = self.penv.tick();
        let body = self.body.tick(self.freq * (1.0 + penv * 5.0));
        let click = self.click_hpf.tick(self.noise.tick()) * self.cenv.tick() * self.click;
        let sig = ((body * 1.4 + click * 0.6) * self.drive).tanh();
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        let o = sig * env;
        [o, o]
    }
}

/// Tanzmaus SD — twin-T resonant peaks (the analog "shell" frequencies)
/// plus bandpassed noise — no sample playback involved.
pub struct TanzSnare {
    env: EnvGen, benv: EnvGen,
    r1: SinOsc, r2: SinOsc,
    noise_bpf: Bpf, noise: Noise,
    snap: f32,
    pub done: bool,
}

impl TanzSnare {
    /// shell_lo/shell_hi are the drum's tuned resonances (~180/340 Hz zone)
    pub fn new(sr: f32, amp: f32, decay: f32, shell_lo: f32, shell_hi: f32, snap: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.001, decay, -4.0);
        env.scale = amp;
        TanzSnare {
            env,
            benv: EnvGen::perc(sr, 0.001, 0.1, -4.0),
            r1: SinOsc::new(sr),
            r2: SinOsc::new(sr),
            noise_bpf: Bpf::new(sr, 3200.0, 0.9),
            noise: Noise::new(0x5eed),
            snap,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let b = (self.r1.tick(190.0) * 0.8 + self.r2.tick(330.0) * 0.5) * self.benv.tick();
        let s = self.noise_bpf.tick(self.noise.tick()) * self.snap;
        let sig = (b + s * 0.9).tanh() * 1.2;
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        let o = sig * env;
        [o, o]
    }
}

/// Tanzmaus TT — analog tom: sine with a slower, shallower pitch fall and
/// a longer ring than the kick.
pub struct TanzTom {
    env: EnvGen, penv: EnvGen,
    body: SinOsc,
    freq: f32,
    pub done: bool,
}

impl TanzTom {
    pub fn new(sr: f32, freq: f32, amp: f32, decay: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.001, decay, -3.0);
        env.scale = amp;
        TanzTom {
            env,
            penv: EnvGen::perc(sr, 0.0005, 0.05, -4.0),
            body: SinOsc::new(sr),
            freq, done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let penv = self.penv.tick();
        let sig = (self.body.tick(self.freq * (1.0 + penv * 2.0)) * 1.6).tanh();
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        let o = sig * env;
        [o, o]
    }
}

/// Tanzmaus hats are digital on the real unit — metallic cluster in spirit.
pub struct TanzHat {
    env: EnvGen,
    noise: Noise, hpf: Hpf, bpf: Bpf,
    pan: f32,
    pub done: bool,
}

impl TanzHat {
    pub fn new(sr: f32, amp: f32, decay: f32, open: bool, pan: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.0005, if open { decay * 4.0 } else { decay }, -4.0);
        env.scale = amp;
        TanzHat {
            env,
            noise: Noise::new(0xba77),
            hpf: Hpf::new(sr, 7000.0),
            bpf: Bpf::new(sr, 10_000.0, 0.5),
            pan, done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let n = self.noise.tick();
        let sig = self.hpf.tick(n) * 0.7 + self.bpf.tick(n) * 0.5;
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        pan2(sig * env, self.pan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tanzkick_body_at_tune() {
        // the machine's pitch-swept body must ring at `freq`
        let mut k = TanzKick::new(48000.0, 60.0, 0.9, 0.9, 0.0, 1.0);
        for _ in 0..(0.3 * 48000.0) as usize { k.tick(); }
        let period = (48000.0 / 60.0) as usize;
        let n = period * 3;
        let mut buf = Vec::with_capacity(n + period);
        for _ in 0..(n + period) { buf.push(k.tick()[0]); }
        let (mut num, mut den) = (0.0f64, 0.0f64);
        for i in 0..n {
            num += buf[i] as f64 * buf[i + period] as f64;
            den += buf[i] as f64 * buf[i] as f64;
        }
        assert!(num / den > 0.8, "tanzmaus body not at tune: {}", num / den);
    }
}
