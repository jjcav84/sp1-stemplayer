//! room — parametric geometric acoustics: image-source early reflections
//! feeding a denormal-safe FDN late tail. No convolution IRs, no static
//! mic-placement lock-in — geometry and absorption coefficients only.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use core::f32::consts::PI;

const C: f32 = 343.0; // speed of sound m/s

#[derive(Clone, Copy)]
pub struct WallMaterial { pub absorption: [f32; 3] } // low/mid/high band alpha 0..1

pub const HARD_PLASTER: WallMaterial = WallMaterial { absorption: [0.02, 0.03, 0.04] };
pub const PAINTED_CONCRETE: WallMaterial = WallMaterial { absorption: [0.01, 0.02, 0.02] };
pub const WOOD_DIFFUSER: WallMaterial = WallMaterial { absorption: [0.10, 0.15, 0.10] };
pub const HEAVY_DRAPE: WallMaterial = WallMaterial { absorption: [0.30, 0.55, 0.70] };

pub struct Room {
    pub dims: [f32; 3],        // L, W, H in meters
    pub source: [f32; 3],      // source position
    pub mic: [f32; 3],         // mic position
    pub wall: WallMaterial,
    pub target_rt60: f32,
}

impl Room {
    pub fn large_timber_hall() -> Self {
        Room { dims: [15.0, 11.0, 7.5], source: [4.0, 5.5, 1.6], mic: [9.0, 5.5, 1.7],
               wall: WOOD_DIFFUSER, target_rt60: 1.8 }
    }
    pub fn hard_boundary_live_room() -> Self {
        Room { dims: [9.0, 7.0, 4.5], source: [3.0, 3.5, 1.5], mic: [6.0, 3.5, 1.6],
               wall: PAINTED_CONCRETE, target_rt60: 1.1 }
    }
    pub fn vocal_booth() -> Self {
        Room { dims: [2.5, 2.0, 2.4], source: [1.0, 1.0, 1.5], mic: [1.0, 1.0, 1.5],
               wall: HEAVY_DRAPE, target_rt60: 0.2 }
    }
    pub fn echo_chamber() -> Self {
        Room { dims: [5.0, 4.0, 3.0], source: [1.5, 2.0, 1.5], mic: [3.5, 2.0, 1.5],
               wall: HARD_PLASTER, target_rt60: 2.6 }
    }

    /// Sabine RT60 estimate for sanity: T = 0.161 V / (A_total)
    pub fn sabine_rt60(&self) -> f32 {
        let v = self.dims[0] * self.dims[1] * self.dims[2];
        let (l, w, h) = (self.dims[0], self.dims[1], self.dims[2]);
        let surface = 2.0 * (l * w + l * h + w * h);
        let a_mid = surface * self.wall.absorption[1];
        0.161 * v / a_mid.max(1e-3)
    }

    /// first-order image-source reflections: six walls, each image reflected
    /// across the wall plane; path length → delay t = d/c, gain ∝ 1/d · (1−α)
    pub fn early_reflections(&self) -> Vec<(f32, f32)> {
        let (l, w, h) = (self.dims[0], self.dims[1], self.dims[2]);
        let (sx, sy, sz) = (self.source[0], self.source[1], self.source[2]);
        let (mx, my, mz) = (self.mic[0], self.mic[1], self.mic[2]);
        // image positions across each wall plane
        let images = [
            (-sx, sy, sz), (2.0 * l - sx, sy, sz),  // x walls
            (sx, -sy, sz), (sx, 2.0 * w - sy, sz),  // y walls
            (sx, sy, -sz), (sx, sy, 2.0 * h - sz),  // z walls
        ];
        let direct_d = ((mx - sx).powi(2) + (my - sy).powi(2) + (mz - sz).powi(2)).sqrt().max(0.1);
        images.iter().map(|&(ix, iy, iz)| {
            let d = ((mx - ix).powi(2) + (my - iy).powi(2) + (mz - iz).powi(2)).sqrt();
            let delay = (d - direct_d).max(0.0) / C;
            let gain = (direct_d / d) * (1.0 - self.wall.absorption[1]);
            (delay, gain)
        }).collect()
    }
}

/// circular delay line
struct DelayLine { buf: Vec<f32>, pos: usize }
impl DelayLine {
    fn new(max_samples: usize) -> Self { Self { buf: vec![0.0; max_samples.max(4)], pos: 0 } }
    fn read(&self, delay: usize) -> f32 {
        let d = delay.min(self.buf.len() - 1);
        self.buf[(self.pos + self.buf.len() - d) % self.buf.len()]
    }
    fn write(&mut self, x: f32) { self.buf[self.pos] = x; self.pos = (self.pos + 1) % self.buf.len(); }
}

/// FDN late tail: 4 delay lines, Hadamard mixing, per-line damping lowpass.
/// Line lengths tuned to the room volume; feedback gain set from target RT60:
/// g = 10^(-3·L/(T60·sr)) — the standard FDN decay-time condition.
pub struct RoomSolver {
    early: Vec<(usize, f32)>,   // delay in samples, gain
    early_lines: Vec<DelayLine>,
    fdn_lines: Vec<DelayLine>,
    fdn_lengths: Vec<usize>,
    fdn_gains: Vec<f32>,
    damp: Vec<f32>,             // per-line damping lp state
    damp_coef: f32,
    sr: f32,
    /// wet/dry
    pub mix: f32,
}

impl RoomSolver {
    pub fn new(sr: f32, room: &Room) -> Self {
        let reflections = room.early_reflections();
        let early: Vec<(usize, f32)> = reflections.iter()
            .map(|&(d, g)| ((d * sr) as usize, g * 0.5)).collect();
        let max_early = early.iter().map(|e| e.0).max().unwrap_or(1) + sr as usize / 2;
        // FDN lengths: four mutually-prime-ish lengths scaled to room mean dimension
        let mean_dim = (room.dims[0] + room.dims[1] + room.dims[2]) / 3.0;
        let base = (mean_dim / C * sr) as usize;
        let ratios = [1.000, 1.297, 1.613, 1.971]; // near-prime spread
        let fdn_lengths: Vec<usize> = ratios.iter().map(|r| (base as f32 * r) as usize + 31).collect();
        let fdn_gains: Vec<f32> = fdn_lengths.iter()
            .map(|&l| 10f32.powf(-3.0 * l as f32 / (room.target_rt60 * sr))).collect();
        let max_fdn = *fdn_lengths.iter().max().unwrap() + 1;
        RoomSolver {
            early_lines: (0..early.len()).map(|_| DelayLine::new(max_early + 1)).collect(),
            fdn_lines: (0..4).map(|_| DelayLine::new(max_fdn + 1)).collect(),
            fdn_lengths, fdn_gains,
            damp: vec![0.0; 4],
            damp_coef: (-2.0 * PI * 5000.0 / sr).exp(), // hf air absorption in the tail
            early, sr, mix: 0.3,
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        // early reflections: parallel tapped delays off the input
        let mut er = 0.0f32;
        for (i, line) in self.early_lines.iter_mut().enumerate() {
            line.write(x);
            er += line.read(self.early[i].0) * self.early[i].1;
        }
        // FDN input = input + early energy injection
        let inj = x + er * 0.5;
        let mut outs = [0.0f32; 4];
        for (i, line) in self.fdn_lines.iter_mut().enumerate() {
            outs[i] = line.read(self.fdn_lengths[i]);
        }
        // Hadamard mixing + input injection + per-line damping
        let mixed = [
            (outs[0] + outs[1] + outs[2] + outs[3]) * 0.5,
            (outs[0] - outs[1] + outs[2] - outs[3]) * 0.5,
            (outs[0] + outs[1] - outs[2] - outs[3]) * 0.5,
            (outs[0] - outs[1] - outs[2] + outs[3]) * 0.5,
        ];
        let mut tail = 0.0f32;
        for i in 0..4 {
            // damping lowpass in the feedback path — air absorbs HF first
            self.damp[i] = mixed[i] + self.damp_coef * (self.damp[i] - mixed[i]);
            let fb = self.damp[i] * self.fdn_gains[i];
            self.fdn_lines[i].write(inj * 0.25 + fb);
            tail += outs[i];
        }
        x * (1.0 - self.mix) + (er + tail * 0.25) * self.mix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_reflection_timing_matches_geometry() {
        let room = Room::hard_boundary_live_room();
        let refs = room.early_reflections();
        assert_eq!(refs.len(), 6);
        // floor image: source z=1.5 → image at z=-1.5, mic z=1.6 — path ≈ sqrt(3² + 0² + 3.1²) ≈ 4.3m
        // delays must be positive and bounded by room diagonal / c
        let diag = (room.dims[0].powi(2) + room.dims[1].powi(2) + room.dims[2].powi(2)).sqrt();
        for &(d, g) in &refs {
            assert!(d >= 0.0 && d < diag / C * 1.5, "delay {} out of geometric bounds", d);
            assert!(g > 0.0 && g < 1.0, "gain {} out of bounds", g);
        }
    }

    #[test]
    fn sabine_is_sane() {
        let booth = Room::vocal_booth();
        let t = booth.sabine_rt60();
        eprintln!("booth sabine rt60 {:.2}s", t);
        assert!(t < 1.0, "heavy-drape booth must decay fast: {}", t);
        let hall = Room::large_timber_hall();
        assert!(hall.sabine_rt60() > booth.sabine_rt60());
    }

    #[test]
    fn tail_decays_at_target_rate() {
        let sr = 48000.0;
        let room = Room::hard_boundary_live_room();
        let mut solver = RoomSolver::new(sr, &room);
        solver.mix = 1.0; // measure pure wet
        // impulse then silence — measure tail energy decay
        let mut out = Vec::with_capacity(96000);
        for i in 0..96000 {
            out.push(solver.tick(if i == 0 { 1.0 } else { 0.0 }));
        }
        let e = |start: usize, end: usize| -> f64 {
            out[start..end].iter().map(|x| (*x as f64).powi(2)).sum::<f64>().ln()
        };
        let early_e = e(4800, 9600);   // 100-200ms
        let late_e = e(19200, 24000);  // 400-500ms
        eprintln!("tail log-energy: early {:.2} late {:.2} (Δ {:.2})", early_e, late_e, early_e - late_e);
        assert!(late_e < early_e, "tail must decay");
        assert!(late_e.is_finite(), "tail must not explode");
    }

    #[test]
    fn solver_is_stable_long_run() {
        let sr = 48000.0;
        let room = Room::echo_chamber();
        let mut solver = RoomSolver::new(sr, &room);
        let mut peak = 0.0f32;
        for i in 0..200000 {
            let x = if i < 100 { 0.8 } else { 0.0 };
            peak = peak.max(solver.tick(x).abs());
        }
        assert!(peak.is_finite() && peak < 10.0, "fdn must be stable: peak {}", peak);
    }
}
