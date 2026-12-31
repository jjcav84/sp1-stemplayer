//! render — the offline 4-bus stem renderer. Replaces the SuperCollider
//! render_sec*.scd pipeline: walks the deterministic score, schedules voice
//! instances per bus, sums, and hands raw stereo stems to the mastering chain.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::composition::*;
use crate::instruments::{apxperc::ApxPerc, bell::Bell, brk::{Brk, BrkRev}, juno::Juno, pulseplus::PulsePlus};
use crate::wav::read_f32_wav;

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
                    let v = Brk::new(sr, buf, e.rate, e.amp, e.pan, e.decay, bank.file_sr);
                    drum_voices.push(DrumVoice::Amen { v, slice: e.slice });
                } else {
                    let buf = bank.buf(&e.buf, e.slice);
                    drum_voices.push(DrumVoice::Fwd(Brk::new(sr, buf, e.rate, e.amp, e.pan, e.decay, bank.file_sr)));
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
                v.level = e.amp * 0.2;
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
                    let mut v = Juno::new(sr, midicps(m) * DET8, 0.35, 0.35, 0.004, 0.15,
                        0.003, 0.3, 900.0, 3800.0, 0.16, 0.0, 0.1);
                    v.level = 0.4 * 0.45;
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
                    bell_voices.push(Bell::new(sr, midicps(m) * BELL_DET, 1.9, e.pan, 0.5));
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
        for v in bell_voices.iter_mut() { let o = v.tick(); l[0] += o[0] * 0.16; l[1] += o[1] * 0.16; }
        lead_buf[s][0] += l[0]; lead_buf[s][1] += l[1];
        zap_voices.retain(|v| !v.done);
        bell_voices.retain(|v| !v.done);
    }
    Stems { drums: drums_buf, bass: bass_buf, pads: pads_buf, lead: lead_buf }
}
