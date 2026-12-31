//! mastering — the wired mastering chain. the machines exist; this is the
//! console they plug into. the order is the mastering discipline:
//!   source material
//!     → VT-5 (passive LC tonal shaping — broad strokes first)
//!     → NSEQ-2 (parametric surgery — narrow corrections after broad)
//!     → nvelope (transient sculpting before dynamics)
//!     → SLAM! (optical glue then FET brickwall — loudness)
//!     → CUTTER (the vinyl transfer matrix — width discipline last)
//!   corrective EQ before dynamics, shaping before limiting, width last
//!   because everything upstream affects it

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::machines::vt5::Vt5;
use crate::machines::nseq2::Nseq2;
use crate::machines::nvelope::Nvelope;
use crate::machines::manley_slam::Slam;
use crate::machines::cutter::Cutter;

pub struct MasteringChain {
    pub vt5: Vt5,
    pub nseq: Nseq2,
    pub nvelope: Nvelope,
    pub slam: Slam,
    pub cutter: Cutter,
    pub vt5_on: bool,
    pub nseq_on: bool,
    pub nvelope_on: bool,
    pub slam_on: bool,
    pub cutter_on: bool,
}

impl MasteringChain {
    pub fn new(sr: f32) -> Self {
        MasteringChain {
            vt5: Vt5::new(sr),
            nseq: Nseq2::new(sr),
            nvelope: Nvelope::new(sr),
            slam: Slam::new(sr),
            cutter: Cutter::new(),
            vt5_on: true, nseq_on: true, nvelope_on: true,
            slam_on: true, cutter_on: true,
        }
    }

    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (mut l, mut r) = (l, r);
        if self.vt5_on { let o = self.vt5.tick(l, r); l = o.0; r = o.1; }
        if self.nseq_on { let o = self.nseq.tick(l, r); l = o.0; r = o.1; }
        if self.nvelope_on { let o = self.nvelope.tick(l, r); l = o.0; r = o.1; }
        if self.slam_on { let o = self.slam.tick(l, r); l = o.0; r = o.1; }
        if self.cutter_on {
            let ((cl, cr), _) = self.cutter.tick(l, r);
            l = cl; r = cr;
        }
        (l, r)
    }

    /// process a whole stereo buffer — the offline rendering path
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for f in frames.iter_mut() {
            let (l, r) = self.tick(f[0], f[1]);
            f[0] = l;
            f[1] = r;
        }
    }
}

/// sum the four stems into a master and run the chain — the bridge between
/// the render pipeline and the rack
pub fn master_stems(chain: &mut MasteringChain, stems: &crate::render::Stems) -> alloc::vec::Vec<[f32; 2]> {
    let n = stems.drums.len();
    let mut master = alloc::vec![[0.0f32; 2]; n];
    for i in 0..n {
        master[i][0] = stems.drums[i][0] + stems.bass[i][0] + stems.pads[i][0] + stems.lead[i][0];
        master[i][1] = stems.drums[i][1] + stems.bass[i][1] + stems.pads[i][1] + stems.lead[i][1];
    }
    chain.process(&mut master);
    master
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_is_stable_end_to_end() {
        // the whole rack in series, driven hard for 30 seconds of samples —
        // must neither blow up nor die
        let sr = 48000.0;
        let mut chain = MasteringChain::new(sr);
        chain.vt5.l.set_low_boost(1, 6.0);
        chain.vt5.r.set_low_boost(1, 6.0);
        chain.nvelope.l.attack = 0.5;
        chain.nvelope.r.attack = 0.5;
        let mut peak = 0.0f32;
        let mut late_energy = 0.0f64;
        for i in 0..96000 {
            let t = i as f32 / sr;
            let l = (2.0 * core::f32::consts::PI * 110.0 * t).sin() * 0.5
                + (2.0 * core::f32::consts::PI * 1000.0 * t).sin() * 0.2;
            let r = (2.0 * core::f32::consts::PI * 113.0 * t).sin() * 0.5
                + (2.0 * core::f32::consts::PI * 1010.0 * t).sin() * 0.2;
            let (ol, orr) = chain.tick(l, r);
            peak = peak.max(ol.abs()).max(orr.abs());
            if i > 90000 { late_energy += (ol * ol + orr * orr) as f64; }
        }
        eprintln!("chain: peak {:.3}, late energy {:.2}", peak, late_energy);
        assert!(peak < 2.0, "chain must not explode: {}", peak);
        assert!(late_energy > 0.01, "chain must pass program: {}", late_energy);
    }

    #[test]
    fn bypass_stages_are_transparent() {
        // every stage off = wire. the discipline of the transfer console
        let sr = 48000.0;
        let mut chain = MasteringChain::new(sr);
        chain.vt5_on = false;
        chain.nseq_on = false;
        chain.nvelope_on = false;
        chain.slam_on = false;
        chain.cutter_on = false;
        let (l, r) = chain.tick(0.4, -0.3);
        assert!((l - 0.4).abs() < 1e-6 && (r + 0.3).abs() < 1e-6, "bypassed chain must be a wire");
    }

    #[test]
    fn slam_actually_limits_in_chain_position() {
        // the integration claim that matters: loud input through the full
        // chain comes out pinned — the mastering promise
        let sr = 48000.0;
        let mut chain = MasteringChain::new(sr);
        // corrective stages neutral, slam active
        chain.slam.fet_l.threshold = 0.5;
        chain.slam.fet_r.threshold = 0.5;
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let t = i as f32 / sr;
            let x = (2.0 * core::f32::consts::PI * 220.0 * t).sin() * 0.95;
            let (l, _) = chain.tick(x, x);
            if i > 24000 { peak = peak.max(l.abs()); }
        }
        eprintln!("chained loud-signal peak: {:.3}", peak);
        assert!(peak < 0.9, "the chain must control loudness: {}", peak);
    }
}
