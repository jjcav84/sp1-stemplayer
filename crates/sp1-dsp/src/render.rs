//! render — the offline 4-bus stem renderer. Replaces the SuperCollider
//! render_sec*.scd pipeline: walks the deterministic score, schedules voice
//! instances per bus, sums, and hands raw stereo stems to the mastering chain.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::composition::*;
use crate::instruments::{apxperc::ApxPerc, bell::Bell, brk::{Brk, BrkRev}, juno::Juno, pulseplus::PulsePlus};
use crate::synth::osc::Noise;
use crate::wav::read_f32_wav;
use crate::machines::emtplate::EmtPlate;
use crate::synth::filter::Hpf;

/// Sample bank — the Dirt-Samples files the arrangement uses.
pub struct SampleBank {
    pub kick1: Vec<f32>, pub kick2: Vec<f32>,
    pub snare1: Vec<f32>, pub snare2: Vec<f32>,
    pub hat_closed: Vec<f32>, pub hat_open: Vec<f32>,
    pub clap: Vec<f32>, pub crash: Vec<f32>,
    pub amen: [Vec<f32>; 8],
    /// the sample rate the files were recorded at (Dirt files are 44.1k)
    pub file_sr: f32,
}

fn mono(path: &str) -> Vec<f32> {
    let frames = read_f32_wav(path);
    frames.iter().map(|f| (f[0] + f[1]) * 0.5).collect()
}

impl SampleBank {
    pub fn load(dir: &str) -> Self {
        let mut amen: [Vec<f32>; 8] = Default::default();
        let names = ["000_AMENCUT_001", "001_AMENCUT_002", "002_AMENCUT_003", "003_AMENCUT_004",
                     "004_AMENCUT_005", "005_AMENCUT_006", "006_AMENCUT_007", "007_AMENCUT_008"];
        for (i, n) in names.iter().enumerate() {
            amen[i] = mono(&format!("{}/amencutup/{}.wav", dir, n));
        }
        SampleBank {
            kick1: mono(&format!("{}/808bd/BD0050.WAV", dir)),
            kick2: mono(&format!("{}/808bd/BD0025.WAV", dir)),
            snare1: mono(&format!("{}/808sd/SD0050.WAV", dir)),
            snare2: mono(&format!("{}/808sd/SD0025.WAV", dir)),
            hat_closed: mono(&format!("{}/808hc/HC10.WAV", dir)),
            hat_open: mono(&format!("{}/808oh/OH10.WAV", dir)),
            clap: mono(&format!("{}/realclaps/2.wav", dir)),
            crash: mono(&format!("{}/jungle/jungle4crash.wav", dir)),
            amen,
            file_sr: 44_100.0,
        }
    }
    fn buf(&self, b: &DrumBuf, slice: usize) -> &[f32] {
        match b {
            DrumBuf::Kick1 => &self.kick1,
            DrumBuf::Kick2 => &self.kick2,
            DrumBuf::Snare1 => &self.snare1,
            DrumBuf::Snare2 => &self.snare2,
            DrumBuf::HatClosed => &self.hat_closed,
            DrumBuf::HatOpen => &self.hat_open,
            DrumBuf::Clap => &self.clap,
            DrumBuf::Crash => &self.crash,
        }
    }
    fn amen_slice(&self, i: usize) -> &[f32] { &self.amen[i % 8] }
}

enum DrumVoice<'a> {
    Fwd(Brk<'a>),
    Rev(BrkRev<'a>),
    Amen { v: Brk<'a>, slice: usize },
}
impl<'a> DrumVoice<'a> {
    fn tick(&mut self) -> [f32; 2] {
        match self { Self::Fwd(v) | Self::Amen { v, .. } => v.tick(), Self::Rev(v) => v.tick() }
    }
    fn done(&self) -> bool {
        match self { Self::Fwd(v) | Self::Amen { v, .. } => v.done, Self::Rev(v) => v.done }
    }
}

/// Rendered stems in beat/sample-ordered stereo f32.
pub struct Stems {
    pub drums: Vec<[f32; 2]>,
    pub bass: Vec<[f32; 2]>,
    pub pads: Vec<[f32; 2]>,
    pub lead: Vec<[f32; 2]>,
}

/// Total render length: 96 bars + 2s release tail.
pub fn total_samples(sr: f32) -> usize {
    ((96.0 * 4.0 * BEAT_SECS) + 2.0).ceil() as usize * sr as usize / 1 * 1
}

pub fn render(sr: f32, bank: &SampleBank, bar_start: usize, bar_end: usize) -> Stems {
    let beat_samps = BEAT_SECS * sr as f64;
    let n = ((bar_end - bar_start) as f64 * 4.0 * beat_samps + 2.0 * sr as f64) as usize;
    let t0 = (bar_start * 4) as f64;
    let t1 = (bar_end * 4) as f64;

    let score = drum_score();
    let drums = dispatch_drums(&score);
    let percs = perc_score();
    let basses = bass_score();
    let pads = pads_score();
    let zaps = zap_score();
    let bells = bell_score();

    // active voice pools — lifetimes bound to `bank`
    let mut drum_voices: Vec<DrumVoice> = Vec::new();
    let mut perc_voices: Vec<ApxPerc> = Vec::new();
    let mut bass_voices: Vec<PulsePlus> = Vec::new();
    let mut pad_voices: Vec<Juno> = Vec::new();
    let mut zap_voices: Vec<Juno> = Vec::new();
    let mut bell_voices: Vec<Bell> = Vec::new();

    // event cursors — all lists sorted by t
    let (mut di, mut pi, mut bi, mut zi, mut belli) = (0usize, 0usize, 0usize, 0usize, 0usize);
    // pre-sort revs handled in drums — rev events use brkrev on crash
    let revs: Vec<&SliceEvt> = score.revs.iter().collect();
    let mut ri = 0usize;

    let (mut drums_buf, mut bass_buf, mut pads_buf, mut lead_buf) =
        (vec![[0.0f32; 2]; n], vec![[0.0f32; 2]; n], vec![[0.0f32; 2]; n], vec![[0.0f32; 2]; n]);

    let mut pad_idx = 0usize;
    for s in 0..n {
        let t = t0 + s as f64 / beat_samps;
        // ---- spawn voices whose trigger time has arrived ----
        // cursor advances past every event at-or-before t; only events inside
        // [t0, t1) actually spawn — section slicing matches sc copyRange
        while di < drums.len() && drums[di].t < t + 0.0001 {
            let e = &drums[di];
            if e.t >= t0 && e.t < t1 {
                if e.slice > 0 || e.decay == 0.06 {
                    let buf = bank.amen_slice(e.slice);
                    let mut v = Brk::new(sr, buf, e.rate, e.amp, e.pan, e.decay, bank.file_sr);
                    v.colorize((e.t * 2654435.761) as u32 ^ (e.slice as u32) << 4, sr, e.decay);
                    drum_voices.push(DrumVoice::Amen { v, slice: e.slice });
                } else {
                    let buf = bank.buf(&e.buf, e.slice);
                    let mut v = Brk::new(sr, buf, e.rate, e.amp, e.pan, e.decay, bank.file_sr);
                    v.colorize_machine((e.t * 2654435.761) as u32 ^ (e.slice as u32) << 4 ^ 0x1234abcd, sr, e.decay);
                    drum_voices.push(DrumVoice::Fwd(v));
                }
            }
            di += 1;
        }
        while ri < revs.len() && revs[ri].t < t + 0.0001 {
            let e = revs[ri];
            if e.t >= t0 && e.t < t1 {
                drum_voices.push(DrumVoice::Rev(BrkRev::new(sr, &bank.crash, e.rate, e.amp * 1.6, 0.0, bank.file_sr)));
            }
            ri += 1;
        }
        while pi < percs.len() && percs[pi].t < t + 0.0001 {
            let e = &percs[pi];
            if e.t >= t0 && e.t < t1 {
                perc_voices.push(ApxPerc::new(sr, e.fq, 0.35, e.pan, (pi * 2654435761) as u32));
            }
            pi += 1;
        }
        while bi < basses.len() && basses[bi].t < t + 0.0001 {
            let e = &basses[bi];
            if e.t >= t0 && e.t < t1 {
                let mut v = PulsePlus::new(sr, midicps(e.midi), e.sustain, 0.35, 0.001, 0.05, e.slideup, 0.07);
                v.level = e.amp;
                v.colorize((e.t * 2654435.761) as u32 ^ (e.midi as u32) << 8);
                bass_voices.push(v);
            }
            bi += 1;
        }
        while pad_idx < pads.len() && pads[pad_idx].t < t + 0.0001 {
            let e = &pads[pad_idx];
            if e.t >= t0 && e.t < t1 {
            if let Some(chord) = e.midis {
                for &m in &chord {
                    let mut v = Juno::new(sr, midicps(m) * DET25, 2.4, 0.35, 0.35, 0.3,
                        0.003, 0.4, 1500.0, 0.0, 0.2, 0.3, 0.08);
                    v.level = 0.4 * e.voice;
                    v.colorize((e.t * 2654435.761) as u32 ^ (m as u32) << 8);
                    pad_voices.push(v);
                }
            }
            }
            pad_idx += 1;
        }
        while zi < zaps.len() && zaps[zi].t < t + 0.0001 {
            let e = &zaps[zi];
            if e.t >= t0 && e.t < t1 {
            if let Some(chord) = &e.midis {
                for &m in chord {
                    let mut v = Juno::new(sr, midicps(m) * DET2, 0.35, 0.5, 0.004, 0.15,
                        0.005, 0.3, 1400.0, 3800.0, 0.4, 0.0, 0.1);
                    v.level = 0.4 * 0.45;
                    v.colorize_scaled((e.t * 2654435.761) as u32 ^ ((m as u32) << 8) ^ 0x5a5a5a5a, 0.35);
                    zap_voices.push(v);
                }
            }
            }
            zi += 1;
        }
        while belli < bells.len() && bells[belli].t < t + 0.0001 {
            let e = &bells[belli];
            if e.t >= t0 && e.t < t1 {
                if let Some(m) = e.midi {
                    let mut b = Bell::new(sr, midicps(m) * BELL_DET, 1.9, e.pan, 0.5);
                    let mut nz = Noise::new(((e.t * 2654435.761) as u32 ^ 0xbe11).max(1));
                    b.amp_var = 1.0 + nz.tick() * 0.05;
                    bell_voices.push(b);
                }
            }
            belli += 1;
        }
        // ---- tick everything, sum into buses, reap finished ----
        let mut d = [0.0f32; 2];
        for v in drum_voices.iter_mut() { let o = v.tick(); d[0] += o[0]; d[1] += o[1]; }
        for v in perc_voices.iter_mut() { let o = v.tick(); d[0] += o[0] * 0.25; d[1] += o[1] * 0.25; }
        drums_buf[s][0] += d[0]; drums_buf[s][1] += d[1];
        drum_voices.retain(|v| !v.done());
        perc_voices.retain(|v| !v.done);

        let mut b = [0.0f32; 2];
        for v in bass_voices.iter_mut() { let o = v.tick(); b[0] += o[0]; b[1] += o[1]; }
        bass_buf[s][0] += b[0]; bass_buf[s][1] += b[1];
        bass_voices.retain(|v| !v.done);

        let mut p = [0.0f32; 2];
        for v in pad_voices.iter_mut() { let o = v.tick(); p[0] += o[0]; p[1] += o[1]; }
        pads_buf[s][0] += p[0]; pads_buf[s][1] += p[1];
        pad_voices.retain(|v| !v.done);

        let mut l = [0.0f32; 2];
        for v in zap_voices.iter_mut() { let o = v.tick(); l[0] += o[0]; l[1] += o[1]; }
        for v in bell_voices.iter_mut() { let o = v.tick(); l[0] += o[0] * 0.12; l[1] += o[1] * 0.12; }
        lead_buf[s][0] += l[0]; lead_buf[s][1] += l[1];
        zap_voices.retain(|v| !v.done);
        bell_voices.retain(|v| !v.done);
    }
    // ---- drum-bus spatial stage: plate send ----
    // the sterility fix. dry stems keep full articulation; the send is
    // highpassed at 250hz so the kick's sub bed stays dry and centered while
    // snare/hat transients gain a physical room. pre-delay 20ms separates
    // source from plate — the hit stays carved, the dimension arrives after.
    // wet 11%: dimension without mud. plate decay 1.6s — tight for drums.
    {
        let mut plate = EmtPlate::new(sr);
        plate.set_decay(1.6);
        plate.pre_delay_ms = 20.0;
        let mut send_hp = Hpf::new(sr, 250.0);
        let wet = 0.17f32;
        for f in drums_buf.iter_mut() {
            let mono_send = send_hp.tick((f[0] + f[1]) * 0.5);
            let (wl, wr) = plate.tick(mono_send);
            f[0] += wl * wet;
            f[1] += wr * wet;
        }
    }

    // ---- drum-bus staging limiter ----
    // the kick rings overlap and sum constructively — without protection the
    // bus flat-tops the s16 print and the clipped low end flaps. fast attack
    // (0.5ms — drums are transients), ceiling 0.85, release 120ms.
    {
        // static trim first: overlapping kick rings sum the bus past full scale
        // continuously — a limiter working that hard becomes the sound. trim so
        // the limiter catches transient overshoots only.
        for f in drums_buf.iter_mut() {
            f[0] *= 0.62;
            f[1] *= 0.62;
        }
        let ceil = 0.85f32;
        let att = (-1.0f32 / (0.0005 * sr)).exp();
        let rel = (-1.0f32 / (0.120 * sr)).exp();
        let mut g = 1.0f32;
        for f in drums_buf.iter_mut() {
            let pk = f[0].abs().max(f[1].abs());
            let target = if pk * g > ceil { ceil / pk.max(1e-9) } else { 1.0 };
            g = if target < g {
                att * g + (1.0 - att) * target
            } else {
                rel * g + (1.0 - rel) * target
            };
            f[0] *= g;
            f[1] *= g;
        }
    }

    // ---- bass-bus limiter ----
    // exposed low-end moments blow out: the pulseplus tanh already saturates
    // per-voice, but overlapping slides pile up. bass-law limiting: slower
    // attack (4ms) than a drum limiter — sub frequencies need a fraction of
    // a cycle before gain moves or the limiter itself becomes a distortion
    // source. ceiling 0.75, release 150ms tracks program not waveform.
    {
        let ceil = 0.75f32;
        let att = (-1.0f32 / (0.004 * sr)).exp();
        let rel = (-1.0f32 / (0.150 * sr)).exp();
        let mut g = 1.0f32;
        for f in bass_buf.iter_mut() {
            let pk = f[0].abs().max(f[1].abs());
            let target = if pk * g > ceil { ceil / pk.max(1e-9) } else { 1.0 };
            g = if target < g {
                att * g + (1.0 - att) * target
            } else {
                rel * g + (1.0 - rel) * target
            };
            f[0] *= g;
            f[1] *= g;
        }
    }

    // ---- lead-bus trim + limiter ----
    // stabs read too sharp: drop the bus 2.5db, then a fast-attack peak
    // limiter at 0.7 catches the zap transients. limiter law: envelope
    // follower on the stereo peak, gain smoothed down fast (1ms) and
    // released over 80ms — transparent on sustained material, bites only
    // the stab fronts.
    {
        let trim = 0.75f32; // -2.5db
        let ceil = 0.70f32;
        let att = (-1.0f32 / (0.001 * sr)).exp();
        let rel = (-1.0f32 / (0.080 * sr)).exp();
        let mut g = 1.0f32;
        for f in lead_buf.iter_mut() {
            f[0] *= trim;
            f[1] *= trim;
            let pk = f[0].abs().max(f[1].abs());
            let target = if pk * g > ceil { ceil / pk.max(1e-9) } else { 1.0 };
            g = if target < g {
                att * g + (1.0 - att) * target
            } else {
                rel * g + (1.0 - rel) * target
            };
            f[0] *= g;
            f[1] *= g;
        }
    }

    // ---- print stage: converter/monitor color ----
    // apogee x genelec x adam — the user directive: nothing in a real playback
    // chain is transparent, and the print shouldn't be either. three characters
    // blended subtle: apogee converter warmth (even harmonics + LF weight),
    // genelec controlled presence, adam ribbon-tweeter air. applied to every
    // stem as the last stage before the write — this IS the print color.
    {
        fn rbj_lowshelf(sr: f32, f0: f32, db: f32) -> [f32; 5] {
            let a = 10f32.powf(db / 40.0);
            let w0 = 2.0 * core::f32::consts::PI * f0 / sr;
            let alpha = w0.sin() / 2.0 * core::f32::consts::SQRT_2;
            let cw = w0.cos();
            let tsas = 2.0 * a.sqrt() * alpha;
            let b0 = a * ((a + 1.0) - (a - 1.0) * cw + tsas);
            let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cw);
            let b2 = a * ((a + 1.0) - (a - 1.0) * cw - tsas);
            let a0 = (a + 1.0) + (a - 1.0) * cw + tsas;
            let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cw);
            let a2 = (a + 1.0) + (a - 1.0) * cw - tsas;
            [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
        }
        fn rbj_highshelf(sr: f32, f0: f32, db: f32) -> [f32; 5] {
            let a = 10f32.powf(db / 40.0);
            let w0 = 2.0 * core::f32::consts::PI * f0 / sr;
            let alpha = w0.sin() / 2.0 * core::f32::consts::SQRT_2;
            let cw = w0.cos();
            let tsas = 2.0 * a.sqrt() * alpha;
            let b0 = a * ((a + 1.0) + (a - 1.0) * cw + tsas);
            let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cw);
            let b2 = a * ((a + 1.0) + (a - 1.0) * cw - tsas);
            let a0 = (a + 1.0) - (a - 1.0) * cw + tsas;
            let a1 = 2.0 * ((a - 1.0) + (a + 1.0) * cw);
            let a2 = (a + 1.0) - (a - 1.0) * cw - tsas;
            [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
        }
        fn rbj_peak(sr: f32, f0: f32, db: f32, q: f32) -> [f32; 5] {
            let a = 10f32.powf(db / 40.0);
            let w0 = 2.0 * core::f32::consts::PI * f0 / sr;
            let alpha = w0.sin() / (2.0 * q);
            let cw = w0.cos();
            let b0 = 1.0 + alpha * a;
            let b1 = -2.0 * cw;
            let b2 = 1.0 - alpha * a;
            let a0 = 1.0 + alpha / a;
            let a1v = -2.0 * cw;
            let a2 = 1.0 - alpha / a;
            [b0 / a0, b1 / a0, b2 / a0, a1v / a0, a2 / a0]
        }
        struct Bq { c: [f32; 5], x1: f32, x2: f32, y1: f32, y2: f32 }
        impl Bq {
            fn new(c: [f32; 5]) -> Self { Bq { c, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 } }
            fn tick(&mut self, x: f32) -> f32 {
                let y = self.c[0] * x + self.c[1] * self.x1 + self.c[2] * self.x2
                    - self.c[3] * self.y1 - self.c[4] * self.y2;
                self.x2 = self.x1; self.x1 = x;
                self.y2 = self.y1; self.y1 = y;
                y
            }
        }
        let print_one = |buf: &mut [[f32; 2]], sr: f32| {
            let mut ls = [Bq::new(rbj_lowshelf(sr, 90.0, 0.6)), Bq::new(rbj_lowshelf(sr, 90.0, 0.6))];
            let mut pk = [Bq::new(rbj_peak(sr, 2800.0, 0.7, 0.6)), Bq::new(rbj_peak(sr, 2800.0, 0.7, 0.6))];
            let mut hs = [Bq::new(rbj_highshelf(sr, 9500.0, 1.5)), Bq::new(rbj_highshelf(sr, 9500.0, 1.5))];
            // dc blocker for the even-harmonic stage — transformers pass no dc
            let dc_r = (-2.0f32 * core::f32::consts::PI * 3.0 / sr).exp();
            let mut dc_x = [0.0f32; 2];
            let mut dc_y = [0.0f32; 2];
            for f in buf.iter_mut() {
                for ch in 0..2 {
                    let mut x = f[ch];
                    x = ls[ch].tick(x);
                    x = pk[ch].tick(x);
                    x = hs[ch].tick(x);
                    // apogee even harmonics: gentle asymmetric curvature, ~-40dB
                    // 2nd harmonic at program level — warmth not distortion
                    x = x + 0.018 * x * x;
                    // dc block: y = x - x1 + r*y1
                    let y = x - dc_x[ch] + dc_r * dc_y[ch];
                    dc_x[ch] = x;
                    dc_y[ch] = y;
                    f[ch] = y;
                }
            }
        };
        print_one(&mut drums_buf, sr);
        print_one(&mut bass_buf, sr);
        print_one(&mut pads_buf, sr);
        print_one(&mut lead_buf, sr);
    }

    Stems { drums: drums_buf, bass: bass_buf, pads: pads_buf, lead: lead_buf }
}
