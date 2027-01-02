//! Filters: exact ports of the SuperCollider UGen coefficient math from
//! FilterUGens.cpp. The recursive difference equations and output mixing
//! are SC's; coefficients recompute per-sample instead of per-control-block
//! (strictly smoother; SC block boundaries are unreachable anyway).

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;
use core::f64::consts::PI as PI64;

#[inline]
fn zapgremlins(x: f64) -> f64 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// RLPF — resonant lowpass. Exact SC coefficient computation:
/// D = tan(pfreq*qres/2), C = (1-D)/(1+D), b1 = (1+C)cos(pfreq), b2 = -C,
/// a0 = (1+C-b1)/4. Difference eq: y0 = a0*x + b1*y1 + b2*y2, out = y0 + 2y1 + y2.
pub struct Rlpf {
    y1: f64, y2: f64,
    a0: f64, b1: f64, b2: f64,
    freq: f32, reson: f32, sr: f32,
    dirty: bool,
}

impl Rlpf {
    pub fn new(sr: f32, freq: f32, reson: f32) -> Self {
        let mut f = Rlpf { y1: 0.0, y2: 0.0, a0: 0.0, b1: 0.0, b2: 0.0, freq, reson, sr, dirty: true };
        f.update_coeffs();
        f
    }
    pub fn set(&mut self, freq: f32, reson: f32) {
        if freq != self.freq || reson != self.reson {
            self.freq = freq; self.reson = reson; self.dirty = true;
        }
    }
    fn update_coeffs(&mut self) {
        let qres = (self.reson as f64).max(0.001);
        let pfreq = self.freq as f64 * 2.0 * PI64 / self.sr as f64;
        let d = (pfreq * qres * 0.5).tan();
        let c = (1.0 - d) / (1.0 + d);
        let cosf = pfreq.cos();
        self.b1 = (1.0 + c) * cosf;
        self.b2 = -c;
        self.a0 = (1.0 + c - self.b1) * 0.25;
        self.dirty = false;
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        if self.dirty { self.update_coeffs(); }
        let y0 = self.a0 * x as f64 + self.b1 * self.y1 + self.b2 * self.y2;
        let out = y0 + 2.0 * self.y1 + self.y2;
        self.y2 = zapgremlins(self.y1);
        self.y1 = zapgremlins(y0);
        out as f32
    }
}

/// HPF — SC butterworth-family highpass. out = a0*(y0 - 2y1 + y2).
pub struct Hpf {
    y1: f64, y2: f64,
    a0: f64, b1: f64, b2: f64,
    freq: f32, sr: f32,
    dirty: bool,
}

impl Hpf {
    pub fn new(sr: f32, freq: f32) -> Self {
        let mut f = Hpf { y1: 0.0, y2: 0.0, a0: 0.0, b1: 0.0, b2: 0.0, freq, sr, dirty: true };
        f.update_coeffs();
        f
    }
    fn update_coeffs(&mut self) {
        let freq = self.freq.min(self.sr * 0.45) as f64;
        let pfreq = freq * 2.0 * PI64 / self.sr as f64 * 0.5;
        let c = pfreq.tan();
        let c2 = c * c;
        let sqrt2c = c * core::f64::consts::SQRT_2;
        self.a0 = 1.0 / (1.0 + sqrt2c + c2);
        self.b1 = 2.0 * (1.0 - c2) * self.a0;
        self.b2 = -(1.0 - sqrt2c + c2) * self.a0;
        self.dirty = false;
    }
    pub fn set_freq(&mut self, freq: f32) {
        if freq != self.freq { self.freq = freq; self.dirty = true; }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        if self.dirty { self.update_coeffs(); }
        let y0 = x as f64 + self.b1 * self.y1 + self.b2 * self.y2;
        let out = self.a0 * (y0 - 2.0 * self.y1 + self.y2);
        self.y2 = zapgremlins(self.y1);
        self.y1 = zapgremlins(y0);
        out as f32
    }
}

/// BPF — bandpass with bandwidth in octaves. Exact SC coefficients:
/// pbw = bw*pfreq/2, C = 1/tan(pbw), D = 2cos(pfreq), a0 = 1/(1+C),
/// b1 = C*D*a0, b2 = (1-C)*a0. Eq: y0 = x + b1y1 + b2y2, out = a0*(y0 - y2).
pub struct Bpf {
    y1: f64, y2: f64,
    a0: f64, b1: f64, b2: f64,
    freq: f32, bw: f32, sr: f32,
    dirty: bool,
}

impl Bpf {
    pub fn new(sr: f32, freq: f32, bw: f32) -> Self {
        let mut f = Bpf { y1: 0.0, y2: 0.0, a0: 0.0, b1: 0.0, b2: 0.0, freq, bw, sr, dirty: true };
        f.update_coeffs();
        f
    }
    fn update_coeffs(&mut self) {
        let freq = self.freq.min(self.sr * 0.45) as f64;
        let pfreq = freq * 2.0 * PI64 / self.sr as f64;
        let pbw = self.bw as f64 * pfreq * 0.5;
        let c = 1.0 / pbw.tan();
        let d = 2.0 * pfreq.cos();
        self.a0 = 1.0 / (1.0 + c);
        self.b1 = c * d * self.a0;
        self.b2 = (1.0 - c) * self.a0;
        self.dirty = false;
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        if self.dirty { self.update_coeffs(); }
        let y0 = x as f64 + self.b1 * self.y1 + self.b2 * self.y2;
        let out = self.a0 * (y0 - self.y2);
        self.y2 = zapgremlins(self.y1);
        self.y1 = zapgremlins(y0);
        out as f32
    }
}

/// Ringz — ringing resonator. Exact SC coefficients:
/// R = exp(ln(0.001)/(decayTime*sr)), cost = 2R cos(2pi f/sr)/(1+R^2),
/// b1 = 2R*cost, b2 = -R^2, a0 fixed 0.5. Eq: y0 = x + b1y1 + b2y2, out = 0.5(y0 - y2).
pub struct Ringz {
    y1: f64, y2: f64,
    b1: f64, b2: f64,
    freq: f32, decay: f32, sr: f32,
    dirty: bool,
}

impl Ringz {
    pub fn new(sr: f32, freq: f32, decay: f32) -> Self {
        let mut f = Ringz { y1: 0.0, y2: 0.0, b1: 0.0, b2: 0.0, freq, decay, sr, dirty: true };
        f.update_coeffs();
        f
    }
    fn update_coeffs(&mut self) {
        let ffreq = self.freq as f64 * 2.0 * PI64 / self.sr as f64;
        let log001 = (0.001f64).ln();
        let r = if self.decay == 0.0 { 0.0 } else { (log001 / (self.decay as f64 * self.sr as f64)).exp() };
        let two_r = 2.0 * r;
        let r2 = r * r;
        let cost = (two_r * ffreq.cos()) / (1.0 + r2);
        self.b1 = two_r * cost;
        self.b2 = -r2;
        self.dirty = false;
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        if self.dirty { self.update_coeffs(); }
        let y0 = x as f64 + self.b1 * self.y1 + self.b2 * self.y2;
        let out = 0.5 * (y0 - self.y2);
        self.y2 = zapgremlins(self.y1);
        self.y1 = zapgremlins(y0);
        out as f32
    }
}

/// MoogFF — SC's four-pole ladder (in core since 3.11). Exact port:
/// wcD = 2*tan(pi f/sr)*sr, b0 = TwcD/(TwcD+2), a1 = (TwcD-2)/(TwcD+2);
/// per sample: o = s4 + b0*(s3 + b0*(s2 + b0*s1));
/// outs = (b0^4*in + o)/(1 + b0^4*k); u = in - k*outs; then four
/// cascaded first-order sections with the a1 feedback form.
pub struct MoogFf {
    s1: f64, s2: f64, s3: f64, s4: f64,
    a1: f64, b0: f64,
    freq: f32, sr: f32,
    dirty: bool,
}

impl MoogFf {
    pub fn new(sr: f32, freq: f32) -> Self {
        let mut f = MoogFf { s1: 0.0, s2: 0.0, s3: 0.0, s4: 0.0, a1: 0.0, b0: 0.0, freq, sr, dirty: true };
        f.update_coeffs();
        f
    }
    fn update_coeffs(&mut self) {
        let t = 1.0 / self.sr as f64;
        let mut wcd = 2.0 * (t * PI64 * self.freq as f64).tan() * self.sr as f64;
        if wcd < 0.0 { wcd = 0.0; }
        let twcd = t * wcd;
        self.b0 = twcd / (twcd + 2.0);
        self.a1 = (twcd - 2.0) / (twcd + 2.0);
        self.dirty = false;
    }
    pub fn set_freq(&mut self, freq: f32) {
        if freq != self.freq { self.freq = freq; self.dirty = true; }
    }
    pub fn tick(&mut self, x: f32, k: f32) -> f32 {
        if self.dirty { self.update_coeffs(); }
        let k = k.clamp(0.0, 4.0) as f64;
        let b0 = self.b0;
        let b04 = b0 * b0 * b0 * b0;
        let o = self.s4 + b0 * (self.s3 + b0 * (self.s2 + b0 * self.s1));
        let ins = x as f64;
        let outs = (b04 * ins + o) / (1.0 + b04 * k);
        let u = ins - k * outs;

        let mut past = u;
        let mut future = b0 * past + self.s1; self.s1 = b0 * past - self.a1 * future;
        past = future; future = b0 * past + self.s2; self.s2 = b0 * past - self.a1 * future;
        past = future; future = b0 * past + self.s3; self.s3 = b0 * past - self.a1 * future;
        self.s4 = b0 * future - self.a1 * outs;

        self.s1 = zapgremlins(self.s1);
        self.s2 = zapgremlins(self.s2);
        self.s3 = zapgremlins(self.s3);
        self.s4 = zapgremlins(self.s4);
        outs as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rlpf_lowpasses() {
        let mut f = Rlpf::new(48000.0, 500.0, 0.3);
        // dc should pass roughly unity-ish through sc lowpass mix
        let mut last = 0.0;
        for _ in 0..48000 { last = f.tick(1.0); }
        assert!(last.is_finite() && last.abs() > 0.5, "dc gain {}", last);
    }

    #[test]
    fn hpf_kills_dc() {
        let mut f = Hpf::new(48000.0, 3000.0);
        let mut last = 0.0;
        for _ in 0..48000 { last = f.tick(1.0); }
        assert!(last.abs() < 0.01, "dc residue {}", last);
    }

    #[test]
    fn moogff_stable_at_high_res() {
        let mut f = MoogFf::new(48000.0, 900.0);
        let mut n = crate::synth::osc::Noise::new(12345);
        for _ in 0..48000 {
            let y = f.tick(n.tick() * 0.3, 3.8);
            assert!(y.is_finite(), "moogff blew up");
        }
    }

    #[test]
    fn ringz_decays() {
        // a resonator rings UP first — decay is proven by the tail, not the peak
        let mut f = Ringz::new(48000.0, 2000.0, 0.05);
        let _ = f.tick(1.0);
        let mut peak = 0.0f32;
        for _ in 0..4800 { peak = peak.max(f.tick(0.0).abs()); }
        // 0.05s decay at 48k — after ~2.4 decay times amplitude is ~e^-2.4 of peak.
        // sample the tail (last 500 of the window): must be far below peak
        let mut g = Ringz::new(48000.0, 2000.0, 0.05);
        let _ = g.tick(1.0);
        let mut tail = 0.0f32;
        for i in 0..4800 {
            let y = g.tick(0.0).abs();
            if i >= 4300 { tail = tail.max(y); }
        }
        assert!(peak > 0.001, "ringz never rang, peak {}", peak);
        assert!(tail < peak * 0.3, "tail {} vs peak {}", tail, peak);
    }
}
