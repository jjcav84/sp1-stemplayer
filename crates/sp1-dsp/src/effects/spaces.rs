//! spaces — modulated feedback-delay-network reverb. Lexicon 224/480L
//! topology inspired: input diffusion allpasses, tank of modulated delay
//! lines with Hadamard mixing, per-line damping. The modulation ("spin")
//! is what kills the metallic ringing that plagues static FDNs.
//! Plain physics: RT60 in seconds, damping corner in Hz, spin rate in Hz.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;
use alloc::vec::Vec;

struct Diffuser { buf: Vec<f32>, pos: usize, delay: usize, coef: f32 }
impl Diffuser {
    fn new(sr: f32, ms: f32, coef: f32) -> Self {
        let n = (ms * 0.001 * sr) as usize + 1;
        Diffuser { buf: alloc::vec![0.0; n], pos: 0, delay: n - 1, coef }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let len = self.buf.len();
        let rd = self.buf[(self.pos + len - self.delay) % len];
        self.buf[self.pos] = x + rd * self.coef;
        self.pos = (self.pos + 1) % len;
        -self.coef * self.buf[(self.pos + len - 1) % len] + rd
    }
}

struct TankLine {
    buf: Vec<f32>, pos: usize, len: usize,
    damp_state: f32, damp_coef: f32,
    // modulated read — the spin
    lfo_phase: f64, lfo_inc: f64, mod_depth_samps: f32,
}

impl TankLine {
    fn new(sr: f32, len_samples: usize, damp_hz: f32, spin_hz: f32, mod_ms: f32) -> Self {
        TankLine {
            buf: alloc::vec![0.0; len_samples + 64],
            pos: 0, len: len_samples,
            damp_state: 0.0,
            damp_coef: (-2.0 * PI * damp_hz / sr).exp(),
            lfo_phase: 0.0,
            lfo_inc: spin_hz as f64 / sr as f64,
            mod_depth_samps: mod_ms * 0.001 * sr,
        }
    }
    /// read at the modulated fractional delay
    fn read_mod(&mut self) -> f32 {
        self.lfo_phase += self.lfo_inc;
        if self.lfo_phase >= 1.0 { self.lfo_phase -= 1.0; }
        let lfo = (self.lfo_phase * 2.0 * PI as f64).sin() as f32;
        let d = self.len as f32 + lfo * self.mod_depth_samps;
        let len = self.buf.len();
        let rd = self.pos as f32 + len as f32 - d;
        let i0 = (rd as usize) % len;
        let i1 = (i0 + 1) % len;
        let frac = rd - rd.floor();
        self.buf[i0] + (self.buf[i1] - self.buf[i0]) * frac
    }
    fn write(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % self.buf.len();
    }
}

pub struct Space {
    diffusers: [Diffuser; 4],
    lines: Vec<TankLine>,
    fb_gains: Vec<f32>,
    pub rt60: f32,
    pub mix: f32,
    sr: f32,
}

impl Space {
    pub fn new(sr: f32, rt60: f32) -> Self {
        // Lexicon-grade input diffusion: four series allpasses smear the
        // transient before the tank ever hears it — the documented cure
        // for metallic ringing in static FDN designs
        let diffusers = [
            Diffuser::new(sr, 4.8, 0.75),
            Diffuser::new(sr, 1.7, 0.68),
            Diffuser::new(sr, 2.9, 0.62),
            Diffuser::new(sr, 1.1, 0.55),
        ];
        // tank lengths: mutually prime-ish, plate-ish densities ~25-50ms
        let lengths_ms = [29.7, 35.3, 41.1, 47.9];
        let mut lines = Vec::new();
        let mut fb_gains = Vec::new();
        for (i, &ms) in lengths_ms.iter().enumerate() {
            let len = (ms * 0.001 * sr) as usize;
            lines.push(TankLine::new(sr, len, 6000.0 - i as f32 * 800.0, 0.4 + i as f32 * 0.13, 2.0));
            fb_gains.push(0.0f32);
        }
        let mut s = Space { diffusers, lines, fb_gains, rt60, mix: 0.35, sr };
        s.set_rt60(rt60);
        s
    }
    /// feedback per line from the RT60 condition: g = 10^(-3 L / (T sr))
    pub fn set_rt60(&mut self, t: f32) {
        self.rt60 = t;
        for (i, line) in self.lines.iter().enumerate() {
            self.fb_gains[i] = 10f32.powf(-3.0 * line.len as f32 / (t * self.sr));
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        // input diffusion — smears the transient so the tank never hears it clean
        let mut d = x;
        for df in self.diffusers.iter_mut() { d = df.tick(d); }
        // tank read
        let mut outs = [0.0f32; 4];
        for (i, line) in self.lines.iter_mut().enumerate() {
            outs[i] = line.read_mod();
        }
        // Hadamard mixing — energy-preserving orthogonal feedback matrix
        let mixed = [
            (outs[0] + outs[1] + outs[2] + outs[3]) * 0.5,
            (outs[0] - outs[1] + outs[2] - outs[3]) * 0.5,
            (outs[0] + outs[1] - outs[2] - outs[3]) * 0.5,
            (outs[0] - outs[1] - outs[2] + outs[3]) * 0.5,
        ];
        let mut wet = 0.0f32;
        for i in 0..4 {
            let line = &mut self.lines[i];
            // damping in the feedback path — air and walls eat HF first
            line.damp_state = mixed[i] + line.damp_coef * (line.damp_state - mixed[i]);
            let fb = line.damp_state * self.fb_gains[i];
            line.write(d * 0.25 + fb);
            wet += outs[i];
        }
        x * (1.0 - self.mix) + wet * 0.5 * self.mix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_decays_near_rt60() {
        let sr = 48000.0;
        let mut s = Space::new(sr, 1.5);
        s.mix = 1.0;
        let mut out = alloc::vec::Vec::new();
        for i in 0..192000 {
            out.push(s.tick(if i < 480 { 0.8 } else { 0.0 }));
        }
        // energy in successive 200ms windows should fall roughly 4-6dB per 300ms for 1.5s RT60
        let e = |start: usize| -> f64 {
            out[start..start + 9600].iter().map(|x| (*x as f64).powi(2)).sum::<f64>().max(1e-12).log10() * 10.0
        };
        let early = e(9600);    // 200ms
        let mid = e(24000);     // 500ms
        let late = e(48000);    // 1000ms
        eprintln!("tail db: 200ms {:.1} 500ms {:.1} 1000ms {:.1}", early, mid, late);
        assert!(early > mid && mid > late, "tail must decay monotonically");
        // 1.5s RT60: 300ms should cost roughly 6dB in level — energy ratio: 12dB per 300ms*2... loose bounds
        let drop_rate = (early - late) / 0.8; // dB per second, energy measure
        eprintln!("decay rate ~{:.1} dB/s (energy)", drop_rate);
        assert!(drop_rate > 10.0 && drop_rate < 200.0, "decay in sane range: {}", drop_rate);
    }

    #[test]
    fn dense_not_metallic() {
        // a metallic FDN rings at discrete frequencies; a good Lexicon-style
        // tail is spectrally dense. Test: spectral flatness of tail noise
        let sr = 48000.0;
        let mut s = Space::new(sr, 2.0);
        s.mix = 1.0;
        let mut out = alloc::vec::Vec::new();
        for i in 0..96000 {
            out.push(s.tick(if i == 0 { 1.0 } else { 0.0 }));
        }
        // count distinct peaks in a crude 64-bin spectrum of the tail
        let tail = &out[24000..24000 + 4096];
        let mut peaks = 0;
        let mut mags = alloc::vec::Vec::new();
        for bin in 1..64 {
            let freq = bin as f32 * sr / 4096.0;
            let mut re = 0.0f64; let mut im = 0.0f64;
            for (i, &y) in tail.iter().enumerate() {
                let ph = (2.0 * PI * freq * i as f32 / sr) as f64;
                re += y as f64 * ph.cos();
                im += y as f64 * ph.sin();
            }
            mags.push((re * re + im * im).sqrt());
        }
        for i in 1..mags.len() - 1 {
            if mags[i] > mags[i - 1] * 1.5 && mags[i] > mags[i + 1] * 1.5 && mags[i] > mags[0] * 2.0 {
                peaks += 1;
            }
        }
        eprintln!("tail spectral peaks: {} (metallic ringing shows few dominant peaks)", peaks);
        assert!(peaks < 10, "tail must be dense, not metallic: {} dominant peaks", peaks);
    }

    #[test]
    fn stable_long_run() {
        let sr = 48000.0;
        let mut s = Space::new(sr, 3.0);
        let mut peak = 0.0f32;
        for i in 0..300000 {
            let x = if i % 48000 < 100 { 0.9 } else { 0.0 };
            peak = peak.max(s.tick(x).abs());
        }
        assert!(peak.is_finite() && peak < 5.0, "space must be stable: peak {}", peak);
    }
}
