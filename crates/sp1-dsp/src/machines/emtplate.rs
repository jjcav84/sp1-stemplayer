//! emtplate — the EMT 140/250 plate. a plate is not a room: it's a steel
//! sheet in a wooden box, and the physics is different in ways you can hear:
//!   - 2D wave propagation: modes pack DENSELY from the very first
//!     millisecond — no early-reflection gap, no discrete slap echoes.
//!     a plate is born diffuse. this is the sound
//!   - high modal density means the reverb is smooth immediately — plates
//!     don't ring metallically the way small rooms do
//!   - the 250's remote decay control: a porous damper plate moved toward
//!     the steel — decay time adjustable 0.5-5s without changing the timbre
//!   - LF damping from the plate's mounting, HF loss from air and the
//!     damper — the frequency-dependent decay IS the plate character

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::osc::Noise;

/// 2D-ish modal density: many short modulated allpass-diffused delays at
/// mutually incommensurate times. plates are dense from birth — the delays
/// are SHORT (sheet metal is small, waves are fast)
pub struct PlateChannel {
    delays: alloc::vec::Vec<PlateDelay>,
    input_diffusion: [Diffuser; 4],
    sr: f32,
    seed: u32,
}

struct PlateDelay {
    buf: alloc::vec::Vec<f32>,
    pos: usize,
    feedback: f32,
    damping: f32,
    damp_state: f32,
}

struct Diffuser {
    buf: alloc::vec::Vec<f32>,
    pos: usize,
    len: usize,
}

impl Diffuser {
    fn new(len: usize) -> Self {
        Diffuser { buf: alloc::vec![0.0; len.max(1)], pos: 0, len: len.max(1) }
    }
    fn tick(&mut self, x: f32, g: f32) -> f32 {
        let read = self.buf[self.pos];
        let y = -g * x + read;
        self.buf[self.pos] = x + g * read;
        self.pos = (self.pos + 1) % self.len;
        if y.abs() < 1e-20 { 0.0 } else { y }
    }
}

impl PlateChannel {
    pub fn new(sr: f32, seed: u32) -> Self {
        // mutually incommensurate short delays — the plate's modal density.
        // primes-ish times in ms, different per channel for stereo decorrelation
        let mut noise = Noise::new(seed);
        // PLATE scale, not room scale: the steel sheet is ~1x2m and bending
        // waves cross it in a few milliseconds. modal density is high from
        // birth BECAUSE the delays are short — 29-59ms would be a room
        let base_times = [5.7f32, 7.1, 8.3, 9.7, 11.3, 12.9];
        let delays = base_times.iter().map(|&ms| {
            let jitter = noise.tick() * 2.0;
            let len = ((ms + jitter) * 0.001 * sr) as usize;
            PlateDelay {
                buf: alloc::vec![0.0; len],
                pos: 0,
                feedback: 0.0,
                damping: 0.0,
                damp_state: 0.0,
            }
        }).collect();
        // input diffusion: 4 series allpasses at small times — the transient
        // must never hit the tank clean, or the plate shows seams
        let diff_times = [4.7f32, 3.5, 2.3, 1.7];
        PlateChannel {
            delays,
            input_diffusion: [
                Diffuser::new((diff_times[0] * 0.001 * sr) as usize),
                Diffuser::new((diff_times[1] * 0.001 * sr) as usize),
                Diffuser::new((diff_times[2] * 0.001 * sr) as usize),
                Diffuser::new((diff_times[3] * 0.001 * sr) as usize),
            ],
            sr,
            seed,
        }
    }

    /// decay_seconds: the 250's remote damper — feedback and HF loss scale
    /// together because the damper eats high frequencies faster
    pub fn set_decay(&mut self, seconds: f32) {
        for (i, d) in self.delays.iter_mut().enumerate() {
            let loop_ms = d.buf.len() as f32 / self.sr * 1000.0;
            // RT60 feedback: gain per loop for target decay
            let target = seconds.clamp(0.5, 5.0);
            d.feedback = 10f32.powf(-3.0 * loop_ms / (target * 1000.0));
            // the damper eats highs faster than lows — frequency-dependent
            // decay is the plate sound. deeper damping for longer delays
            d.damping = 0.25 + 0.15 * (i as f32 / 6.0) + (5.0 - target) * 0.05;
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        // input diffusion chain
        let mut diffused = x;
        for df in self.input_diffusion.iter_mut() {
            diffused = df.tick(diffused, 0.7);
        }
        // parallel dense delay banks — the 2D surface: each mode family
        // resonates semi-independently, cross-feeding lightly
        let mut sum = 0.0f32;
        let n = self.delays.len();
        let mut inject = diffused;
        for i in 0..n {
            let d = &mut self.delays[i];
            let read = d.buf[d.pos];
            // HF damping inside the loop — air loss and damper physics
            d.damp_state += (read - d.damp_state) * (1.0 - d.damping.min(0.9));
            let damped = d.damp_state;
            let fb = inject * 0.3 + damped * d.feedback;
            d.buf[d.pos] = fb;
            d.pos = (d.pos + 1) % d.buf.len();
            sum += read;
            // light cross-feed: modes share energy on a real plate
            inject = read * 0.15;
        }
        sum / n as f32
    }
}

pub struct EmtPlate {
    pub l: PlateChannel,
    pub r: PlateChannel,
    pub pre_delay_ms: f32,
    pre_l: alloc::vec::Vec<f32>,
    pre_r: alloc::vec::Vec<f32>,
    pre_pos: usize,
}

impl EmtPlate {
    pub fn new(sr: f32) -> Self {
        let mut l = PlateChannel::new(sr, 140);
        let mut r = PlateChannel::new(sr, 250);
        l.set_decay(2.4);
        r.set_decay(2.4);
        let pre_len = (0.1 * sr) as usize; // up to 100ms pre-delay
        EmtPlate {
            l, r,
            pre_delay_ms: 20.0,
            pre_l: alloc::vec![0.0; pre_len],
            pre_r: alloc::vec![0.0; pre_len],
            pre_pos: 0,
        }
    }

    pub fn set_decay(&mut self, seconds: f32) {
        self.l.set_decay(seconds);
        self.r.set_decay(seconds);
    }

    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        // pre-delay — even a plate benefits from source/plate separation.
        // circular buffer: write at pos, read delay samples BEHIND — reading
        // and writing the same slot would be a zero-delay passthrough
        let len = self.pre_l.len();
        let delay = ((self.pre_delay_ms * 0.001 * 48000.0) as usize).min(len - 1);
        // zero pre-delay must be a true passthrough, not a full-lap buffer read
        let (rl, rr) = if delay == 0 {
            (x, x)
        } else {
            let rp = (self.pre_pos + len - delay) % len;
            (self.pre_l[rp], self.pre_r[rp])
        };
        self.pre_l[self.pre_pos] = x;
        self.pre_r[self.pre_pos] = x;
        self.pre_pos = (self.pre_pos + 1) % len;
        (self.l.tick(rl), self.r.tick(rr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn born_diffuse_no_echo_gap() {
        // THE plate signature: density from the first millisecond. feed an
        // impulse, count distinct peaks in the first 50ms — a room shows a
        // few discrete early reflections; a plate shows a continuous build
        let sr = 48000.0;
        let mut p = EmtPlate::new(sr);
        p.pre_delay_ms = 0.0;
        let mut out = alloc::vec::Vec::new();
        for i in 0..4800 {
            out.push(p.tick(if i == 0 { 0.8 } else { 0.0 }).0);
        }
        // count energy in 5ms windows across the first 50ms — a plate has
        // energy in nearly all of them
        let mut occupied = 0usize;
        for w in 0..10 {
            let e: f64 = out[w * 240..(w + 1) * 240].iter().map(|x| (*x * *x) as f64).sum();
            if e > 1e-5 { occupied += 1; }
        }
        eprintln!("occupied 5ms windows in first 50ms: {}/10", occupied);
        assert!(occupied >= 8, "a plate is born diffuse — no echo gap: {}/10 windows", occupied);
    }

    #[test]
    fn remote_decay_scales_ring_time() {
        // the 250's damper control: short decay vs long decay must measurably
        // change how long energy persists WITHOUT changing onset character
        let sr = 48000.0;
        let ring_energy = |decay: f32| -> f64 {
            let mut p = EmtPlate::new(sr);
            p.set_decay(decay);
            for i in 0..2400 {
                let x = (2.0 * core::f32::consts::PI * 440.0 * i as f32 / sr).sin() * 0.5;
                p.tick(x);
            }
            // silence, then measure late energy
            let mut late = 0.0f64;
            for i in 0..9600 {
                let (l, _) = p.tick(0.0);
                if i > 4800 { late += (l * l) as f64; }
            }
            late
        };
        let short = ring_energy(0.6);
        let long = ring_energy(4.0);
        eprintln!("damper: late energy short {:.4} vs long {:.4}", short, long);
        assert!(long > short * 2.0, "remote decay must scale ring time: {} vs {}", long, short);
    }

    #[test]
    fn not_metallic_dense_smooth_tail() {
        // modal density: count dominant spectral peaks in the tail — a plate
        // must be dense, not a handful of ringing modes like a small room
        let sr = 48000.0;
        let mut p = EmtPlate::new(sr);
        let mut tail = alloc::vec::Vec::new();
        for i in 0..9600 {
            let x = if i == 0 { 0.9 } else { 0.0 };
            tail.push(p.tick(x).0);
        }
        // crude density: count zero crossings in tail window vs a pure tone
        let window = &tail[2400..7200];
        let zc = window.windows(2).filter(|w| w[0].signum() != w[1].signum()).count();
        // high-frequency content means dense modes; a single ringing mode
        // would be a clean tone with regular crossings
        let irregularity = {
            let mut intervals = alloc::vec::Vec::new();
            let mut last = 0usize;
            for (i, w) in window.windows(2).enumerate() {
                if w[0].signum() != w[1].signum() {
                    intervals.push(i - last);
                    last = i;
                }
            }
            let mean = intervals.iter().sum::<usize>() as f32 / intervals.len().max(1) as f32;
            let var = intervals.iter().map(|&v| (v as f32 - mean).powi(2)).sum::<f32>()
                / intervals.len().max(1) as f32;
            var / mean.max(1.0)
        };
        eprintln!("tail: {} crossings, interval irregularity {:.2}", zc, irregularity);
        assert!(irregularity > 0.3, "a plate tail must be irregular/dense, not a ringing mode: {}", irregularity);
    }

    #[test]
    fn stable_under_drive() {
        let sr = 48000.0;
        let mut p = EmtPlate::new(sr);
        let mut peak = 0.0f32;
        for i in 0..96000 {
            let x = (2.0 * core::f32::consts::PI * 220.0 * i as f32 / sr).sin() * 0.8;
            let (l, r) = p.tick(x);
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak < 4.0, "plate must be stable under sustained drive: {}", peak);
        assert!(peak > 0.01, "plate must actually resonate: {}", peak);
    }
}
