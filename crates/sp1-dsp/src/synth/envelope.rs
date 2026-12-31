//! Envelopes: SC EnvGen segment machine (linen/perc shapes with curve support)
//! and XLine. Voices instantiate one per trigger; `done` maps to doneAction:2.

/// One segment of an envelope.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
#[derive(Clone, Copy)]
pub struct Seg {
    pub target: f32,
    pub dur: f32,
    /// curve value — 0.0 means linear; negative = exponential-decay-shaped
    pub curve: f32,
}

/// EnvGen state machine, audio-rate evaluation. Curved segments use the exact
/// SC iteration: a1 = (end-start)/(1-exp(curve)), a2 = start+a1, b1 = a1,
/// grow = exp(curve/nsmps); per sample level = a2 - b1; b1 *= grow.
pub struct EnvGen {
    segs: Vec<Seg>,
    seg_idx: usize,
    sample_idx: u32,
    seg_nsmps: u32,
    level: f32,
    start_level: f32,
    sr: f32,
    // curve-segment iteration state
    a2: f32, b1: f32, grow: f32, linear_grow: f32, curved: bool,
    pub done: bool,
    /// peak scale — SC passes `levelScale` = amp (or amp*voice) into the envgen
    pub scale: f32,
}

impl EnvGen {
    /// linen(attack, sustain, release) — levels 0,1,1,0, linear
    pub fn linen(sr: f32, attack: f32, sustain: f32, release: f32) -> Self {
        Self::linen_curve(sr, attack, sustain, release, 0.0)
    }
    /// SC Env.linen(at, sus, rel, level, curve) — curve applies to every segment
    pub fn linen_curve(sr: f32, attack: f32, sustain: f32, release: f32, curve: f32) -> Self {
        EnvGen::new(sr, &[
            Seg { target: 1.0, dur: attack, curve },
            Seg { target: 1.0, dur: sustain, curve },
            Seg { target: 0.0, dur: release, curve },
        ])
    }
    /// perc(attack, release, curve) — levels 0,1,0, curve on both segments
    /// (SC Env.perc applies the curve argument to each segment)
    pub fn perc(sr: f32, attack: f32, release: f32, curve: f32) -> Self {
        EnvGen::new(sr, &[
            Seg { target: 1.0, dur: attack, curve },
            Seg { target: 0.0, dur: release, curve },
        ])
    }
    pub fn new(sr: f32, segs: &[Seg]) -> Self {
        let mut e = EnvGen {
            segs: segs.to_vec(),
            seg_idx: 0, sample_idx: 0, seg_nsmps: 1,
            level: 0.0, start_level: 0.0, sr,
            a2: 0.0, b1: 0.0, grow: 1.0, linear_grow: 0.0, curved: false,
            done: false, scale: 1.0,
        };
        e.enter_segment();
        e
    }
    fn enter_segment(&mut self) {
        if self.seg_idx >= self.segs.len() {
            self.done = true;
            return;
        }
        let seg = self.segs[self.seg_idx];
        self.sample_idx = 0;
        self.seg_nsmps = (seg.dur * self.sr).max(1.0) as u32;
        self.start_level = self.level;
        if seg.curve.abs() < 0.001 {
            self.curved = false;
            self.linear_grow = (seg.target - self.start_level) / self.seg_nsmps as f32;
        } else {
            self.curved = true;
            let curve = seg.curve;
            let a1 = (seg.target - self.start_level) / (1.0 - curve.exp());
            self.a2 = self.start_level + a1;
            self.b1 = a1;
            self.grow = (curve / self.seg_nsmps as f32).exp();
        }
    }
    pub fn tick(&mut self) -> f32 {
        if self.done {
            return self.level * self.scale;
        }
        let out = if self.curved {
            self.a2 - self.b1
        } else {
            self.level
        };
        // advance one sample
        if self.curved {
            self.level = out;
            self.b1 *= self.grow;
        } else {
            self.level += self.linear_grow;
        }
        self.sample_idx += 1;
        if self.sample_idx >= self.seg_nsmps {
            // land exactly on target, then advance
            self.level = self.segs[self.seg_idx].target;
            self.seg_idx += 1;
            self.enter_segment();
        }
        out * self.scale
    }
}

/// XLine — exponential line, used for the pulseplus pitch slide.
/// x = start * (end/start)^(t/dur); holds end after dur.
pub struct XLine {
    cur: f32,
    mul: f32,
    end: f32,
    remaining: u32,
}

impl XLine {
    pub fn new(sr: f32, start: f32, end: f32, dur: f32) -> Self {
        let nsmps = (dur * sr).max(1.0) as u32;
        let mul = if start != 0.0 { (end / start).powf(1.0 / nsmps as f32) } else { 1.0 };
        XLine { cur: start, mul, end, remaining: nsmps }
    }
    pub fn tick(&mut self) -> f32 {
        let out = self.cur;
        if self.remaining > 0 {
            self.cur *= self.mul;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.cur = self.end;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linen_shape() {
        let sr = 48000.0;
        let mut e = EnvGen::linen(sr, 0.01, 0.02, 0.01);
        // after attack+sustain+release samples it should be done at 0
        let mut peak = 0.0f32;
        for _ in 0..(0.045 * sr) as usize {
            peak = peak.max(e.tick());
        }
        assert!(peak > 0.9, "peak {}", peak);
        assert!(e.done);
    }

    #[test]
    fn perc_curve_decays_fast() {
        let sr = 48000.0;
        let mut e = EnvGen::perc(sr, 0.001, 0.1, -6.0);
        // with curve -6 the level should fall fast: after 20% of release, well below half
        for _ in 0..(0.001 * sr) as usize { e.tick(); }
        for _ in 0..(0.02 * sr) as usize { e.tick(); }
        let l = e.tick();
        // exact math: a2 - a1*e^(-6*0.2) with a1 = -1/(1-e^-6), a2 = 1+a1 ≈ 0.2995
        assert!((l - 0.2995).abs() < 0.01, "curve -6 level after 20% release: {}", l);
    }

    #[test]
    fn xline_exponential() {
        let mut x = XLine::new(48000.0, 2.0, 1.0, 0.06);
        let mut last = 0.0;
        for _ in 0..(0.07 * 48000.0) as usize { last = x.tick(); }
        assert!((last - 1.0).abs() < 0.01, "xline end {}", last);
    }
}
