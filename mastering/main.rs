// sp1post — stem post-production: dark-doctrine reverb on wet stems,
// unified-onset trim to exact loop length, normalize, write s16 stereo wavs.
use std::fs;

const SR: usize = 48000;
const TARGET: usize = 822857; // 32 beats @112bpm exactly in samples

fn read_f32_wav(path: &str) -> Vec<[f32; 2]> {
    let raw = fs::read(path).expect("read wav");
    let mut pos = 12usize;
    let mut data_off = 0usize;
    let mut data_len = 0usize;
    while pos + 8 <= raw.len() {
        let id = &raw[pos..pos + 4];
        let sz = u32::from_le_bytes(raw[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if id == b"data" {
            data_off = pos + 8;
            data_len = sz;
            break;
        }
        pos += 8 + sz + (sz & 1);
    }
    let n = data_len / 8; // stereo f32 = 8 bytes/frame
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let b = data_off + i * 8;
        if b + 8 > raw.len() { break; }
        let l = f32::from_le_bytes(raw[b..b + 4].try_into().unwrap());
        let r = f32::from_le_bytes(raw[b + 4..b + 8].try_into().unwrap());
        out.push([l, r]);
    }
    out
}

fn write_s16_wav(path: &str, frames: &[[f32; 2]]) {
    // SP-1 player contract: `data` payload MUST start at byte 512 (sector-aligned reads).
    // layout: RIFF(12) + fmt(24) + PAD (8+460) + data-header(8) = 512
    let n = frames.len();
    let data_len = (n * 4) as u32;
    let pad_payload = 460u32;
    let header_len = 12 + 24 + 8 + pad_payload as usize + 8;
    assert_eq!(header_len, 512);
    let mut v = Vec::with_capacity(header_len + n * 4);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(4 + 24 + 8 + pad_payload + 8 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // pcm
    v.extend_from_slice(&2u16.to_le_bytes()); // stereo
    v.extend_from_slice(&(SR as u32).to_le_bytes());
    v.extend_from_slice(&(SR as u32 * 4).to_le_bytes());
    v.extend_from_slice(&4u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"PAD ");
    v.extend_from_slice(&pad_payload.to_le_bytes());
    v.extend_from_slice(&vec![0u8; pad_payload as usize]);
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for f in frames {
        let l = (f[0].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let r = (f[1].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        v.extend_from_slice(&l.to_le_bytes());
        v.extend_from_slice(&r.to_le_bytes());
    }
    fs::write(path, &v).expect("write wav");
}

struct Comb { buf: Vec<f32>, i: usize, fb: f32, damp: f32, store: f32 }
impl Comb {
    fn new(delay: usize, fb: f32, damp: f32) -> Self {
        Comb { buf: vec![0.0; delay], i: 0, fb, damp, store: 0.0 }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let out = self.buf[self.i];
        self.store = out * (1.0 - self.damp) + self.store * self.damp;
        if self.store.abs() < 1e-20 { self.store = 0.0; }  // denormal flush
        self.buf[self.i] = x + self.store * self.fb;
        self.i = (self.i + 1) % self.buf.len();
        out
    }
}

struct Allpass { buf: Vec<f32>, i: usize }
impl Allpass {
    fn new(delay: usize) -> Self { Allpass { buf: vec![0.0; delay], i: 0 } }
    fn tick(&mut self, x: f32) -> f32 {
        let bufout = self.buf[self.i];
        let out = -x + bufout;
        self.buf[self.i] = x + bufout * 0.5;
        self.i = (self.i + 1) % self.buf.len();
        out
    }
}

fn lowpass1(x: &[f32], cutoff: f32) -> Vec<f32> {
    let a = 1.0 - (-2.0 * std::f32::consts::PI * cutoff / SR as f32).exp();
    let mut y = 0.0f32;
    x.iter().map(|&s| { y += a * (s - y); y }).collect()
}

fn apxverb_spread(mono: &[f32], wet: f32, room: f32, spread: usize) -> Vec<f32> {
    let scale = SR as f32 / 44100.0;
    let combtun: Vec<usize> = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617]
        .iter().map(|&t| (t as f32 * scale) as usize + spread).collect();
    let aptun: Vec<usize> = [556, 441, 341, 225]
        .iter().map(|&t| (t as f32 * scale) as usize).collect();
    let fb = 0.84 + room * 0.12;
    let mut combs: Vec<Comb> = combtun.iter().map(|&t| Comb::new(t, fb, 0.3)).collect();
    let mut aps: Vec<Allpass> = aptun.iter().map(|&t| Allpass::new(t)).collect();
    let ncombs = combs.len() as f32;
    let mut wetsig = Vec::with_capacity(mono.len());
    for &s in mono.iter() {
        let mut acc = 0.0;
        for c in combs.iter_mut() { acc += c.tick(s); }
        let mut w = acc / ncombs;
        for a in aps.iter_mut() { w = a.tick(w); }
        wetsig.push(w);
    }
    let wetsig = lowpass1(&wetsig, 4000.0); // doctrine: darken to 4k
    mono.iter().zip(wetsig.iter())
        .map(|(&d, &w)| d * (1.0 - wet) + w * wet * 1.3)
        .collect()
}

fn reverb_stereo(d: &[[f32; 2]], wet: f32) -> Vec<[f32; 2]> {
    let l: Vec<f32> = d.iter().map(|f| f[0]).collect();
    let r: Vec<f32> = d.iter().map(|f| f[1]).collect();
    let room = 0.85;
    let lv = apxverb_spread(&l, wet, room, 0);
    let rv = apxverb_spread(&r, wet, room, 23);
    lv.iter().zip(rv.iter()).map(|(&a, &b)| [a, b]).collect()
}

struct Comp {
    attack: f32, release: f32, thresh_db: f32, ratio: f32,
    env: f32,
}
impl Comp {
    fn new(attack_ms: f32, release_ms: f32, thresh_db: f32, ratio: f32) -> Self {
        Comp {
            attack: (-1.0f32 / (attack_ms * 0.001 * SR as f32)).exp(),
            release: (-1.0f32 / (release_ms * 0.001 * SR as f32)).exp(),
            thresh_db, ratio, env: 0.0,
        }
    }
    // stereo-linked: call once per frame with max(|l|,|r|), returns gain
    fn gain(&mut self, peak: f32) -> f32 {
        let coef = if peak > self.env { self.attack } else { self.release };
        self.env = peak + coef * (self.env - peak);
        let env_db = 20.0 * self.env.max(1e-6).log10();
        if env_db > self.thresh_db {
            let over = env_db - self.thresh_db;
            let gain_db = -over * (1.0 - 1.0 / self.ratio);
            10f32.powf(gain_db / 20.0)
        } else { 1.0 }
    }
}

fn compress(frames: &mut [[f32; 2]], attack: f32, release: f32, thresh: f32, ratio: f32) {
    let mut comp = Comp::new(attack, release, thresh, ratio);
    for f in frames.iter_mut() {
        let peak = f[0].abs().max(f[1].abs());
        let g = comp.gain(peak);
        f[0] *= g; f[1] *= g;
    }
}

fn compress_chain(frames: &mut [[f32; 2]], stages: &[(f32, f32, f32, f32)]) {
    let mut comps: Vec<Comp> = stages.iter()
        .map(|&(a, r, t, ra)| Comp::new(a, r, t, ra)).collect();
    for f in frames.iter_mut() {
        let mut g_total = 1.0f32;
        let mut x_peak = f[0].abs().max(f[1].abs());
        for comp in comps.iter_mut() {
            let g = comp.gain(x_peak);
            g_total *= g;
            x_peak *= g;  // each stage sees the previous stage's output level
        }
        f[0] *= g_total; f[1] *= g_total;
    }
}

// brickwall limiter: 1.3ms lookahead, smoothed gain trajectory, release tail.
// lookahead means gain reduction is applied BEFORE the peak arrives — no in-cycle distortion.
struct Limiter {
    release: f32, attack: f32, ceiling: f32, env: f32, gain_smooth: f32,
    delay: Vec<[f32; 2]>, di: usize,
}
impl Limiter {
    fn new(release_ms: f32, ceiling: f32) -> Self {
        let la = 64;  // lookahead samples ~1.33ms
        Limiter {
            release: (-1.0f32 / (release_ms * 0.001 * SR as f32)).exp(),
            attack: (-1.0f32 / (0.4 * SR as f32)).exp(),  // gain smoothing ~0.4ms
            ceiling, env: 0.0, gain_smooth: 1.0,
            delay: vec![[0.0, 0.0]; la], di: 0,
        }
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let la = self.delay.len();
        for f in frames.iter_mut() {
            let inp = [f[0], f[1]];
            let peak = inp[0].abs().max(inp[1].abs());
            // envelope tracks input ahead of the delayed signal
            self.env = if peak > self.env { peak } else { self.release * self.env + (1.0 - self.release) * peak };
            let g_target = if self.env > self.ceiling { self.ceiling / self.env } else { 1.0 };
            // smooth the gain trajectory — fast down, slow up — but never instantaneous
            self.gain_smooth = if g_target < self.gain_smooth {
                g_target + self.attack * (self.gain_smooth - g_target)
            } else {
                g_target + self.release * (self.gain_smooth - g_target)
            };
            // output the delayed signal with the anticipatory gain
            let outd = self.delay[self.di];
            self.delay[self.di] = inp;
            self.di = (self.di + 1) % la;
            f[0] = outd[0] * self.gain_smooth;
            f[1] = outd[1] * self.gain_smooth;
        }
    }
}

// M/S matrix processing: monoize side below hpf (club-safety low end), width via side gain.
fn ms_process(frames: &mut [[f32; 2]], side_hpf: f32, side_gain: f32) {
    let mut hp_l = if side_hpf > 0.0 { Some(Biquad::new_kind(1, side_hpf, 0.707, 0.0, SR as f32)) } else { None };
    let mut hp_r = if side_hpf > 0.0 { Some(Biquad::new_kind(1, side_hpf, 0.707, 0.0, SR as f32)) } else { None };
    // note: side is a single channel — one biquad suffices, but it is stateful; use one instance
    let _ = (hp_l, hp_r);
    let mut hp_side = if side_hpf > 0.0 { Some(Biquad::new_kind(1, side_hpf, 0.707, 0.0, SR as f32)) } else { None };
    for f in frames.iter_mut() {
        let mid = (f[0] + f[1]) * 0.5;
        let mut side = (f[0] - f[1]) * 0.5;
        if let Some(hp) = hp_side.as_mut() { side = hp.tick(side); }
        side *= side_gain;
        f[0] = mid + side;
        f[1] = mid - side;
    }
}

// tape-style saturation: biased tanh (even+odd harmonics) with HF rolloff.
// multistage drive is what separates "warm" from "loud".
fn tape_sat(frames: &mut [[f32; 2]], drive: f32, bias: f32, rolloff: f32) {
    let lp_a = 1.0 - (-2.0 * std::f32::consts::PI * rolloff / SR as f32).exp();
    let mut yl = 0.0f32; let mut yr = 0.0f32;
    let bias_corr = (bias * 1.0).tanh();
    for f in frames.iter_mut() {
        for ch in 0..2 {
            let x = f[ch] * drive + bias;
            f[ch] = (x.tanh() - bias_corr) / drive;
        }
        // tape HF rolloff — one-pole, per-channel state
        yl += lp_a * (f[0] - yl); f[0] = yl;
        yr += lp_a * (f[1] - yr); f[1] = yr;
    }
}

// vinyl texture: hiss floor + sparse decaying pops. Moodymann dust.
fn vinyl_texture(frames: &mut [[f32; 2]], level: f32) {
    let mut st: u32 = 0x2f6e2b1;
    let mut rnd = move || { st ^= st << 13; st ^= st >> 17; st ^= st << 5; (st as f32 / u32::MAX as f32) * 2.0 - 1.0 };
    let mut pop_l = 0.0f32; let mut pop_r = 0.0f32;
    let hiss = 0.10 * level;
    for f in frames.iter_mut() {
        // poisson-ish pops: mean interval ~90ms, random amplitude
        if rnd() > 0.99976 { pop_l = (0.3 + 0.7 * rnd().abs()) * level * if rnd() > 0.0 { 1.0 } else { -1.0 }; }
        if rnd() > 0.99976 { pop_r = (0.3 + 0.7 * rnd().abs()) * level * if rnd() > 0.0 { 1.0 } else { -1.0 }; }
        pop_l *= 0.9985; pop_r *= 0.9985;
        // pops are bandpassed-ish clicks: add a noise snap scaled by pop envelope
        f[0] += pop_l * rnd() + hiss * rnd();
        f[1] += pop_r * rnd() + hiss * rnd();
    }
}

// downward gate with hysteresis — restores compositional silence that compressor
// gain-recovery would otherwise fill with amplified tails. peak-follower, per frame.
struct Gate {
    open_db: f32, close_db: f32, release_coef: f32, env: f32, open: bool, gain: f32,
}
impl Gate {
    fn new(open_db: f32, close_db: f32, release_ms: f32) -> Self {
        Gate {
            open_db, close_db,
            release_coef: (-1.0f32 / (release_ms * 0.001 * SR as f32)).exp(),
            env: 0.0, open: false, gain: 0.0,
        }
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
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
struct Biquad {
    b0: f32, b1: f32, b2: f32, a1: f32, a2: f32,
    x1: f32, x2: f32, y1: f32, y2: f32,
}
impl Biquad {
    // kind: 0=lowpass 1=highpass 2=peaking(gain_db, negative=squelch notch)
    fn new_kind(kind: u8, freq: f32, q: f32, gain_db: f32, sr: f32) -> Self {
        let w0 = 2.0 * std::f32::consts::PI * freq / sr;
        let cw = w0.cos();
        let sw = w0.sin();
        let (b0, b1, b2, a0, a1, a2);
        if kind == 2 {
            let aa = 10f32.powf(gain_db / 40.0);
            let alpha = sw / (2.0 * q);
            b0 = 1.0 + alpha * aa;
            b1 = -2.0 * cw;
            b2 = 1.0 - alpha * aa;
            a0 = 1.0 + alpha / aa;
            a1 = -2.0 * cw;
            a2 = 1.0 - alpha / aa;
        } else {
            let alpha = sw / (2.0 * q);
            let (bb0, bb1, bb2) = if kind == 1 {
                ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0)
            } else {
                ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0)
            };
            b0 = bb0; b1 = bb1; b2 = bb2;
            a0 = 1.0 + alpha;
            a1 = -2.0 * cw;
            a2 = 1.0 - alpha;
        }
        Biquad {
            b0: b0 / a0, b1: b1 / a0, b2: b2 / a0,
            a1: a1 / a0, a2: a2 / a0,
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
        }
    }
    fn new(kind_highpass: bool, freq: f32, sr: f32) -> Self {
        Self::new_kind(if kind_highpass { 1 } else { 0 }, freq, 0.707, 0.0, sr)
    }
    // transposed direct form II — better numerical behavior at f32, denormal-flushed
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.x1;
        self.x1 = self.b1 * x - self.a1 * y + self.x2;
        self.x2 = self.b2 * x - self.a2 * y;
        // flush denormals in feedback state
        if self.x1.abs() < 1e-20 { self.x1 = 0.0; }
        if self.x2.abs() < 1e-20 { self.x2 = 0.0; }
        y
    }
}

fn eq_stereo(frames: &mut [[f32; 2]], hpf: f32, lpf: f32) {
    let mut hp_l = Biquad::new(true, hpf, SR as f32);
    let mut hp_r = Biquad::new(true, hpf, SR as f32);
    let mut lp_l = Biquad::new(false, lpf, SR as f32);
    let mut lp_r = Biquad::new(false, lpf, SR as f32);
    for f in frames.iter_mut() {
        f[0] = lp_l.tick(hp_l.tick(f[0]));
        f[1] = lp_r.tick(hp_r.tick(f[1]));
    }
}

// eq chain: series of (kind, freq, q, gain_db) stages, stereo-linked independent channels
fn eq_chain(frames: &mut [[f32; 2]], stages: &[(u8, f32, f32, f32)]) {
    let mut ls: Vec<Biquad> = stages.iter().map(|&(k, f, q, g)| Biquad::new_kind(k, f, q, g, SR as f32)).collect();
    let mut rs: Vec<Biquad> = stages.iter().map(|&(k, f, q, g)| Biquad::new_kind(k, f, q, g, SR as f32)).collect();
    for f in frames.iter_mut() {
        for b in ls.iter_mut() { f[0] = b.tick(f[0]); }
        for b in rs.iter_mut() { f[1] = b.tick(f[1]); }
    }
}

// warmth: asymmetric soft saturation — even harmonics, tube-ish. subtle by design.
fn warm(frames: &mut [[f32; 2]], drive: f32) {
    let norm = drive.tanh();
    for f in frames.iter_mut() {
        for ch in 0..2 {
            let x = f[ch] * drive;
            let mut y = x.tanh() / norm;
            y += 0.05 * (x * x) * x.signum() * 0.5;  // even harmonic shading
            f[ch] = y * 0.97;
        }
    }
}

// ================= SOUNDTOYS RACK — rust-native =================

// ---- Devil-Loc: brutal slow-release compressor + drive grind ----
struct DevilLoc {
    release: f32, env: f32, crush: f32, mix: f32,
}
impl DevilLoc {
    fn new(crush: f32, mix: f32) -> Self {
        DevilLoc {
            release: (-1.0f32 / (0.9 * SR as f32)).exp(),  // ~0.9s pumping release
            env: 0.0, crush, mix,
        }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let inp = x * self.crush;
        let peak = inp.abs();
        // instant grab, slow release — level-loc pump
        self.env = if peak > self.env { peak } else { self.release * self.env + (1.0 - self.release) * peak };
        let g = if self.env > 0.3 { 0.3 / self.env } else { 1.0 };  // hard ceiling at -10dBFS-ish
        let compressed = inp * g * 3.3;  // massive makeup — the loc sound
        let crushed = (compressed * 2.0).tanh() * 0.8;  // grind
        x * (1.0 - self.mix) + crushed * self.mix
    }
}
fn devilloc(frames: &mut [[f32; 2]], crush: f32, mix: f32) {
    let mut dl = DevilLoc::new(crush, mix);
    let mut dr = DevilLoc::new(crush, mix);
    for f in frames.iter_mut() {
        f[0] = dl.tick(f[0]);
        f[1] = dr.tick(f[1]);
    }
}

// ---- FilterFreak: state-variable resonant lowpass with slow LFO sweep ----
struct Svf {
    low: f32, band: f32, basecut: f32, depth: f32, lforate: f32, phase: f32, res: f32,
}
impl Svf {
    fn new(basecut: f32, res: f32, depth: f32, lfohz: f32) -> Self {
        Svf { low: 0.0, band: 0.0, basecut, depth, lforate: lfohz, phase: 0.0, res }
    }
    fn tick(&mut self, x: f32) -> f32 {
        self.phase += self.lforate / SR as f32;
        if self.phase > 1.0 { self.phase -= 1.0; }
        let lfo = (self.phase * 2.0 * std::f32::consts::PI).sin() * 0.5 + 0.5;  // 0..1
        let cut = self.basecut * (1.0 + self.depth * (lfo * 2.0 - 1.0));
        let f = (2.0 * std::f32::consts::PI * cut.max(40.0).min(18000.0) / SR as f32).min(0.99);
        let q = 1.0 - self.res * 0.85;
        self.low += f * self.band;
        let high = x - self.low - q * self.band;
        self.band += f * high;
        self.low
    }
}
fn filterfreak(frames: &mut [[f32; 2]], basecut: f32, res: f32, depth: f32, lfohz: f32) {
    let mut fl = Svf::new(basecut, res, depth, lfohz);
    let mut fr = Svf::new(basecut, res, depth, lfohz);
    fr.phase = 0.0;  // linked sweep
    for f in frames.iter_mut() {
        f[0] = fl.tick(f[0]);
        f[1] = fr.tick(f[1]);
    }
}

// ---- PhaseMistress: 6-stage allpass phaser, slow LFO ----
fn phasemistress(frames: &mut [[f32; 2]], rate: f32, depth: f32, mix: f32) {
    // allpass stages with LFO-swept coefficients
    let mut lcoef = [0.0f32; 6];
    let mut rcoef = [0.0f32; 6];
    let mut ly = [[0.0f32; 2]; 6];
    let mut ry = [[0.0f32; 2]; 6];
    let mut phase = 0.0f32;
    let base: [f32; 6] = [220.0, 740.0, 1600.0, 3300.0, 5200.0, 7500.0];
    for f in frames.iter_mut() {
        phase += rate / SR as f32;
        if phase > 1.0 { phase -= 1.0; }
        let lfo = (phase * 2.0 * std::f32::consts::PI).sin() * 0.5 + 0.5;
        for s in 0..6 {
            let freq = base[s] * (1.0 - depth * 0.5 + depth * lfo);
            // first-order allpass coef
            let k = (std::f32::consts::PI * freq / SR as f32).tan();
            let coef = (k - 1.0) / (k + 1.0);
            lcoef[s] = coef; rcoef[s] = coef;
        }
        let dl = f[0]; let dr = f[1];
        let mut xl = dl; let mut xr = dr;
        for s in 0..6 {
            let coef = lcoef[s];
            let y = coef * (xl - ly[s][1]) + ly[s][0];
            ly[s] = [xl, y];
            xl = y;
            let coefr = rcoef[s];
            let yr = coefr * (xr - ry[s][1]) + ry[s][0];
            ry[s] = [xr, yr];
            xr = yr;
        }
        f[0] = dl * (1.0 - mix) + (dl + xl) * 0.5 * mix * 2.0;
        f[1] = dr * (1.0 - mix) + (dr + xr) * 0.5 * mix * 2.0;
    }
}

// ---- PrimalTap: multitap feedback delay, sync to 112bpm ----
fn primaltap(frames: &mut [[f32; 2]], mix: f32, feedback: f32) {
    let beat = SR as f32 * 60.0 / 112.0;  // samples per beat
    let d1 = (beat * 0.75) as usize;      // dotted 8th
    let d2 = (beat * 1.5) as usize;       // dotted quarter
    let len = d2 + 64;
    let mut bufl = vec![0.0f32; len];
    let mut bufr = vec![0.0f32; len];
    let mut idx = 0usize;
    for f in frames.iter_mut() {
        let rl = bufl[(idx + len - d1) % len] * 0.6 + bufl[(idx + len - d2) % len] * 0.4;
        let rr = bufr[(idx + len - d2) % len] * 0.6 + bufr[(idx + len - d1) % len] * 0.4;  // ping-pong-ish
        bufl[idx] = f[0] + rr * feedback;
        bufr[idx] = f[1] + rl * feedback;
        f[0] = f[0] * (1.0 - mix) + rl * mix;
        f[1] = f[1] * (1.0 - mix) + rr * mix;
        idx = (idx + 1) % len;
    }
}

// ---- PanMan: slow LFO auto-pan with sine law ----
fn panman(frames: &mut [[f32; 2]], rate: f32, depth: f32) {
    let mut phase = 0.0f32;
    for f in frames.iter_mut() {
        phase += rate / SR as f32;
        if phase > 1.0 { phase -= 1.0; }
        let pos = (phase * 2.0 * std::f32::consts::PI).sin() * depth;  // -1..1
        let angle = (pos * 0.5 + 0.5) * std::f32::consts::FRAC_PI_2;
        let gl = angle.cos(); let gr = angle.sin();
        let mid = (f[0] + f[1]) * 0.5;
        f[0] = mid * gl * 1.4;
        f[1] = mid * gr * 1.4;
    }
}

// ---- AlterBoy: dual modulated-delay pitch shifter, semitone offset, mixed double ----
struct PitchShift {
    buf: Vec<f32>, idx: usize, phase: f32, sweep_rate: f32, window: f32,
}
impl PitchShift {
    fn new(semitones: f32) -> Self {
        let ratio = 2f32.powf(semitones / 12.0);
        PitchShift {
            buf: vec![0.0; 4096], idx: 0, phase: 0.0,
            sweep_rate: (1.0 - ratio) * SR as f32,  // samples/sec drift
            window: 1400.0,
        }
    }
    fn tick(&mut self, x: f32, phaseoff: f32) -> f32 {
        self.buf[self.idx] = x;
        self.phase += self.sweep_rate / SR as f32;
        let window = self.window;
        let mut acc = 0.0f32;
        for tap in 0..2 {
            let ph = (self.phase + phaseoff + tap as f32 * 0.5) % 1.0;
            let delay = ph * window + 8.0;
            let gain = (ph * std::f32::consts::PI).sin();  // triangle-ish crossfade
            let rd = (self.idx as f32 - delay).rem_euclid(self.buf.len() as f32);
            let i0 = rd as usize;
            let frac = rd - i0 as f32;
            let a = self.buf[i0];
            let b = self.buf[(i0 + 1) % self.buf.len()];
            acc += (a + frac * (b - a)) * gain;
        }
        self.idx = (self.idx + 1) % self.buf.len();
        acc
    }
}
fn alterboy(frames: &mut [[f32; 2]], semitones: f32, mix: f32) {
    let mut pl = PitchShift::new(semitones);
    let mut pr = PitchShift::new(semitones);
    for f in frames.iter_mut() {
        let sl = pl.tick(f[0], 0.0);
        let sr = pr.tick(f[1], 0.13);  // slight phase offset = width
        f[0] = f[0] * (1.0 - mix) + sl * mix;
        f[1] = f[1] * (1.0 - mix) + sr * mix;
    }
}

// ---- Sie-Q: passive-style tone — wide bell + shelves as biquad chain ----
fn sieq(frames: &mut [[f32; 2]]) {
    eq_chain(frames, &[
        (2, 900.0, 0.9, 2.2),     // wide musical presence bell
        (2, 10000.0, 0.71, 1.8),  // high shelf-ish air
    ]);
}

// ---- Crystallizer: granular reverse echo with pitch shift ----
fn crystallizer(frames: &mut [[f32; 2]], semitones: f32, grain_ms: f32, feedback: f32, mix: f32) {
    let ratio = 2f32.powf(semitones / 12.0);
    let grain = (grain_ms * 0.001 * SR as f32) as usize;
    let len = grain * 3;
    let mut bufl = vec![0.0f32; len];
    let mut bufr = vec![0.0f32; len];
    let mut widx = 0usize;
    // two taps per channel, half-grain apart, each with crossfade phase
    let mut phase = [0.0f32, 0.5];
    for f in frames.iter_mut() {
        let inl = f[0]; let inr = f[1];
        bufl[widx] = inl; bufr[widx] = inr;
        let mut gl = 0.0f32; let mut gr = 0.0f32;
        for t in 0..2 {
            // reverse read: position steps backwards at rate `ratio`, wrapping in the grain
            phase[t] += ratio / grain as f32;
            if phase[t] >= 1.0 { phase[t] -= 1.0; }
            let back = phase[t] * grain as f32;  // 0..grain — fractional reverse offset
            let rpos = (widx as f32 - back).rem_euclid(len as f32);
            let i0 = (rpos as usize).min(len - 1);
            let frac = rpos - i0 as f32;
            let fade = (phase[t] * std::f32::consts::PI).sin().powi(2);  // smooth grain edges
            gl += (bufl[i0] + frac * (bufl[(i0 + 1) % len] - bufl[i0])) * fade;
            gr += (bufr[i0] + frac * (bufr[(i0 + 1) % len] - bufr[i0])) * fade;
        }
        // feedback: reinject crystals into the grain buffer ahead of write head
        let fbpos = (widx + grain) % len;
        bufl[fbpos] += gl * feedback * 0.5;
        bufr[fbpos] += gr * feedback * 0.5;
        f[0] = inl * (1.0 - mix) + gl * mix;
        f[1] = inr * (1.0 - mix) + gr * mix;
        widx = (widx + 1) % len;
    }
}

fn main() {
    let secs: f32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(17.142857);
    let target = (secs * SR as f32) as usize;
    // unified onset from stem1 drums
    let drums = read_f32_wav("/tmp/sp1stem1.wav");
    let onset = drums.iter().position(|f| f[0].abs() > 0.01).unwrap_or(0);
    let start = onset.saturating_sub(24);
    eprintln!("unified onset {:.4}s", onset as f32 / SR as f32);

    // per-chunk onset offsets from stem1 (the kick hits every section downbeat)
    // frame-exact section lengths at 112bpm: cumulative rounding of bar boundaries
    // bar = 4 beats * 60/112 s * 48000 = 102857.142857 frames — non-integer, so round cumulative positions
    let secbars = [8usize, 16, 8, 16, 8, 16, 8, 16];
    let frames_per_bar = 4.0 * 60.0 / 112.0 * SR as f32;
    let mut cum = 0.0f64;
    let mut seclens: Vec<usize> = Vec::new();
    for &nb in secbars.iter() {
        let prev = cum;
        cum += nb as f64 * frames_per_bar as f64;
        seclens.push((cum.round() - prev.round()) as usize);
    }
    let chunked = std::path::Path::new("/tmp/sp1stem1_0.wav").exists();
    let mut chunk_offsets: Vec<usize> = vec![0; 8];
    if chunked {
        for ci in 0..8 {
            let p = format!("/tmp/sp1stem1_{}.wav", ci);
            if std::path::Path::new(&p).exists() {
                let ch = read_f32_wav(&p);
                chunk_offsets[ci] = ch.iter().position(|f| f[0].abs() > 0.01 || f[1].abs() > 0.01)
                    .unwrap_or(0).saturating_sub(24);
                eprintln!("chunk{} onset at {:.2}s", ci, chunk_offsets[ci] as f32 / SR as f32);
            }
        }
    }

    // per-stem wet amounts: drums dry, bass dry, pads drenched, lead moderate
    let wets = [0.0f32, 0.0, 0.17, 0.08];
    let mut segs: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut drum_env: Vec<f32> = Vec::new();
    for i in 1..=4usize {
        // chunked render support: concatenate section chunks when present
        let chunk0 = format!("/tmp/sp1stem{}_0.wav", i);
        let d = if std::path::Path::new(&chunk0).exists() {
            let mut all: Vec<[f32; 2]> = Vec::new();
            let mut tails: Vec<(usize, Vec<[f32; 2]>)> = Vec::new();
            for ci in 0..8 {
                let p = format!("/tmp/sp1stem{}_{}.wav", i, ci);
                if std::path::Path::new(&p).exists() {
                    let chunk = read_f32_wav(&p);
                    let exact = seclens[ci];
                    let off = chunk_offsets[ci];
                    let mut taken: Vec<[f32; 2]> = chunk.iter().skip(off).take(exact).cloned().collect();
                    while taken.len() < exact { taken.push([0.0, 0.0]); }
                    // capture the rendered decay tail beyond the grid end —
                    // it carries reverb rings and cross-seam swells
                    let tailstart = off + exact;
                    let tailend = (tailstart + SR).min(chunk.len());
                    if tailend > tailstart {
                        tails.push((all.len(), chunk[tailstart..tailend].to_vec()));
                    }
                    all.extend(taken);
                }
            }
            // overlap-add tails at the seams: decays complete naturally into
            // the next section instead of being decapitated at the grid line
            let mut flowed = 0usize;
            for (seam, tail) in tails.iter() {
                for (k, s) in tail.iter().enumerate() {
                    let idx = seam + k;
                    if idx < all.len() {
                        all[idx][0] += s[0];
                        all[idx][1] += s[1];
                    }
                }
                flowed += tail.len();
            }
            eprintln!("stem{}: {} tail frames flowed across seams", i, flowed);
            eprintln!("stem{}: concatenated {} frames from chunks", i, all.len());
            all
        } else {
            read_f32_wav(&format!("/tmp/sp1stem{}.wav", i))
        };
        let eff_start = if chunked { 0 } else { start };
        let eff_target = if chunked { d.len() } else { target };
        let mut seg: Vec<[f32; 2]> = d.iter().skip(eff_start).take(eff_target).cloned().collect();
        if seg.len() < eff_target {
            eprintln!("stem{}: short {}s", i, seg.len() / SR);
            continue;
        }
        if wets[i - 1] > 0.0 {
            seg = reverb_stereo(&seg, wets[i - 1]);
        }
        // per-stem eq chains: hp -> warmth-tone/squelch peaks -> lp, cascaded for slope
        let eq_chains: [&[(u8, f32, f32, f32)]; 4] = [
            // drums: tight low end, knock body, mud squelch, airy but capped
            &[(1, 30.0, 0.707, 0.0), (1, 30.0, 0.707, 0.0), (2, 100.0, 0.9, 4.0), (2, 400.0, 1.6, -5.0), (0, 16000.0, 0.707, 0.0)],
            // bass: owns lows, squelch honk, dark cap
            &[(1, 32.0, 0.707, 0.0), (2, 250.0, 1.4, -4.0), (0, 3000.0, 0.707, 0.0), (0, 3000.0, 0.707, 0.0)],
            // pads: clear of bass territory, harshness squelch, dark
            &[(1, 100.0, 0.707, 0.0), (1, 100.0, 0.707, 0.0), (2, 3200.0, 1.8, -5.5), (0, 7500.0, 0.707, 0.0)],
            // stabs: thin/eerie, presence lift then harsh squelch above it
            &[(1, 140.0, 0.707, 0.0), (1, 140.0, 0.707, 0.0), (2, 2800.0, 1.6, -6.0), (0, 9000.0, 0.707, 0.0)],
        ];
        eq_chain(&mut seg, eq_chains[i - 1]);

        // warmth stage — drive per stem: drums/bass warmest
        let drive = [1.6f32, 1.5, 1.25, 1.35][i - 1];
        warm(&mut seg, drive);

        // ---- soundtoys rack per stem ----
        match i {
            1 => { devilloc(&mut seg, 1.5, 0.6); sieq(&mut seg); }       // drums: loc-crush + passive tone
            2 => { filterfreak(&mut seg, 700.0, 0.55, 0.5, 0.09); }     // bass: resonant sweep
            3 => { crystallizer(&mut seg, 12.0, 85.0, 0.3, 0.12); phasemistress(&mut seg, 0.07, 0.6, 0.45); }  // pads: crystals -> phase drift
            4 => { alterboy(&mut seg, -7.0, 0.35); primaltap(&mut seg, 0.3, 0.45); panman(&mut seg, 0.11, 0.8); }
            _ => {}
        }

        // tape saturation per stem: bass/drums driven hardest — the acid growl lives here
        let tape_drives: [(f32, f32, f32); 4] = [
            (1.8, 0.12, 14000.0),   // drums: drive, bias(even harmonics), rolloff
            (2.4, 0.18, 11000.0),   // bass: hottest — growl
            (1.3, 0.08, 13000.0),   // pads: gentle warmth
            (1.5, 0.10, 14000.0),   // stabs
        ];
        let td = tape_drives[i - 1];
        tape_sat(&mut seg, td.0, td.1, td.2);

        // M/S per stem: monoize lows, width control
        // drums tight/centered, bass mono lows, pads wide, stabs moderate width
        let ms_params: [(f32, f32); 4] = [
            (200.0, 0.7),   // drums: centered punch
            (150.0, 0.5),   // bass: mono low end — club systems sum to mono anyway
            (100.0, 1.45),  // pads: wide
            (140.0, 1.2),   // stabs: moderate width over the autopan
        ];
        ms_process(&mut seg, ms_params[i - 1].0, ms_params[i - 1].1);

        // serial compressor chains per stem: [leveler, peak-catcher]
        // releases must exceed the sparsest inter-onset interval (~540ms quarter notes in breaks).
        // short releases let sparse hits pass uncompressed while dense sections sustain reduction —
        // that INVERTS the arrangement (breaks louder than grooves). 2s+ releases keep gain
        // reduction pinned across sparse hits so dynamics survive compression.
        let chains: [&[(f32, f32, f32, f32)]; 4] = [
            &[(20.0, 2000.0, -15.0, 1.8), (2.0, 900.0, -11.0, 4.0)],   // drums
            &[(10.0, 1800.0, -20.0, 2.0), (2.5, 800.0, -14.0, 4.0)],   // bass
            &[(30.0, 2400.0, -19.0, 1.5), (12.0, 1200.0, -16.0, 2.0)], // pads
            &[(15.0, 2000.0, -19.0, 2.2), (3.0, 1000.0, -15.0, 3.5)],  // stabs
        ];
        let peak = seg.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
        compress_chain(&mut seg, chains[i - 1]);
        // normalize against the REFERENCE WINDOW (grooveB: bars 32-48 at 112bpm = 68.57s..102.86s)
        // — dense material sits at target, sparse sections keep their natural dynamic drop.
        // file-global peak normalization was inverting the arrangement: sparse-break hits pass
        // nearly uncompressed, then get pinned to full scale, making breaks louder than grooves.
        let rs = (68.57 * SR as f32) as usize;
        let re = ((102.86 * SR as f32) as usize).min(seg.len());
        let refpeak = if re > rs {
            seg[rs..re].iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()))
        } else {
            seg.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()))
        };
        if refpeak > 0.0 {
            let g = 0.8 / refpeak;
            for f in seg.iter_mut() { f[0] *= g; f[1] *= g; }
        }
        // per-stem safety limiter — catches sparse-hit overshoots without touching dynamics
        let mut stemlim = Limiter::new(80.0, 0.95);
        stemlim.process(&mut seg);
        // silence-restoration gate on dry stems: drums/bass gaps are compositional structure.
        // threshold relative to normalized material (~0.8 peak): open -48dB, close -60dB
        if i <= 2 {
            let mut gate = Gate::new(-42.0, -54.0, 90.0);
            gate.process(&mut seg);
        }
        // sidechain key input: KICK BAND ONLY — lowpass the drum stem at 100Hz so
        // snare/hats don't trigger ducking; the bass breathes with the kick alone
        if i == 1 {
            let mut lp = Biquad::new_kind(0, 100.0, 0.707, 0.0, SR as f32);
            drum_env = seg.iter().map(|f| {
                let mono = (f[0] + f[1]) * 0.5;
                lp.tick(mono).abs()
            }).collect();
        }
        // sidechain apply: bass ducks hard to the kick, pads feather-duck for glue
        if (i == 2 || i == 3) && !drum_env.is_empty() {
            let depth = if i == 2 { 0.55 } else { 0.22 };
            let rel = (-1.0f32 / (0.24 * SR as f32)).exp(); // 240ms pump swell — audible breathing
            let mut env = 0.0f32;
            for (n, f) in seg.iter_mut().enumerate() {
                let d = drum_env.get(n).copied().unwrap_or(0.0);
                env = if d > env { d } else { rel * env + (1.0 - rel) * d };
                let g = 1.0 - depth * (env / 0.75).min(1.0);
                f[0] *= g; f[1] *= g;
            }
        }
        let rms = (seg.iter().flat_map(|f| f.iter()).map(|&x| x * x).sum::<f32>()
            / (seg.len() * 2) as f32).sqrt();
        let postpeak = seg.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
        eprintln!("stem{}: pre-peak {:.2} post-peak {:.2} rms {:.3} wet {}", i, peak, postpeak, rms, wets[i - 1]);
        write_s16_wav(&format!("/tmp/sp1final_stem{}.wav", i), &seg);
        segs.push(seg);
    }

    // stereo mixdown through the brickwall limiter — the master output stage
    let n = segs.iter().map(|s| s.len()).min().unwrap_or(0);
    let mut mix: Vec<[f32; 2]> = vec![[0.0, 0.0]; n];
    for s in segs.iter() {
        for j in 0..n {
            mix[j][0] += s[j][0]; mix[j][1] += s[j][1];
        }
    }
    for f in mix.iter_mut() { f[0] *= 0.68; f[1] *= 0.68; }  // headroom into the limiter
    // master tape glue — light drive, ties the bus together
    tape_sat(&mut mix, 1.35, 0.06, 15000.0);
    // vinyl dust — texture layer, quiet but audible in the gaps
    vinyl_texture(&mut mix, 0.004);
    // master M/S: mono everything below 120Hz — club/vinyl safety, then limit
    ms_process(&mut mix, 120.0, 1.0);
    let mut lim = Limiter::new(50.0, 0.89);
    lim.process(&mut mix);
    write_s16_wav("/tmp/sp1mix.wav", &mix);
    let mpeak = mix.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
    eprintln!("mixdown: peak {:.3} limited at 0.89 ceiling", mpeak);
}
