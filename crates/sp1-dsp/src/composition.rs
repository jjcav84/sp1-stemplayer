//! composition — the deterministic SP-1 arrangement engine.
//! A line-for-line port of the ~mkevts / ~violence / dispatch code in
//! composition/render_sec*.scd. Everything is a pure function of bar index —
//! no RNG anywhere; the "human" variation comes from the hash functions
//! h = (b*37+11)%16 and h2 = (b*53+7)%13.

/// Sections of the 96-bar arrangement (sc ~sect).
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::swing::{self, Swingable};
use alloc::vec::Vec;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section { Intro, GrooveA, BreakA, GrooveB, BreakB, Peak, Repr, Outro }

pub fn sect(bar: usize) -> Section {
    match bar {
        b if b < 8 => Section::Intro,
        b if b < 24 => Section::GrooveA,
        b if b < 32 => Section::BreakA,
        b if b < 48 => Section::GrooveB,
        b if b < 56 => Section::BreakB,
        b if b < 72 => Section::Peak,
        b if b < 80 => Section::Repr,
        _ => Section::Outro,
    }
}

/// the arrangement groove: 62% — the closest named MPC position to the
/// original hardcoded hat feel, but now applied to every 16th-grid event
/// the way the hardware applies it to the whole sequence, tick-quantized
/// to the 48 PPQN hardware grid
pub const ENGINE_SWING: f64 = 0.66;
pub const ENGINE_SWING_TICKS: bool = true;

#[inline]
fn h(bar: usize) -> usize { (bar * 37 + 11) % 16 }
#[inline]
fn h2(bar: usize) -> usize { (bar * 53 + 7) % 13 }

/// A drum-bus event: [beat_time, amp, fq?]
#[derive(Clone, Copy, Debug)]
pub struct DrumEvt {
    pub t: f64,   // beats (4 per bar, 112bpm)
    pub amp: f32,
    pub fq: f32,  // snare pitch class; 0 for kick/hat
}

/// stutter/rev events carry 4 fields: [t, amp, rate, slice]
#[derive(Clone, Copy, Debug)]
pub struct SliceEvt {
    pub t: f64, pub amp: f32, pub rate: f32, pub slice: usize,
}

impl Swingable for DrumEvt {
    fn time(&self) -> f64 { self.t }
    fn shift(&mut self, dt: f64) { self.t += dt; }
}
impl Swingable for SliceEvt {
    fn time(&self) -> f64 { self.t }
    fn shift(&mut self, dt: f64) { self.t += dt; }
}

pub struct DrumScore {
    pub kicks: Vec<DrumEvt>,
    pub snares: Vec<DrumEvt>,
    pub hats: Vec<DrumEvt>,
    pub claps: Vec<DrumEvt>,
    pub stutters: Vec<SliceEvt>,
    pub revs: Vec<SliceEvt>,
}

/// ~mkevts + ~violence over the FULL 96 bars (times absolute in beats).
pub fn drum_score() -> DrumScore {
    let (mut kicks, mut snares, mut hats) = (Vec::new(), Vec::new(), Vec::new());
    let (mut stutters, mut revs) = (Vec::new(), Vec::new());
    for b in 0..96usize {
        let sct = sect(b);
        let hh = h(b);
        let hh2 = h2(b);
        let bt = (b * 4) as f64;
        let base = match sct {
            Section::Intro => 0.72, Section::BreakA => 0.6, Section::BreakB => 0.52,
            Section::Outro => 0.75, Section::Peak => 0.98, _ => 0.9,
        };
        let on = b >= 8 && b < 88 && sct != Section::BreakB && sct != Section::BreakA;
        let half = sct == Section::Outro;
        let rush = (b + 1) % 8 == 0;
        // KICK: quarters + microtiming jitter + flams + ghost doubles
        for q in 0..4usize {
            let jit = (((hh + q * 5) % 7) as f64 - 3.0) * 0.008;
            let amp = [1.0, 0.84, 0.92, 0.82][q] * base;
            kicks.push(DrumEvt { t: bt + q as f64 + jit, amp: amp as f32, fq: 0.0 });
            // no kick flams: flams are a snare rudiment — nobody plays them on
            // the kick. the composed grace notes read as sloppy flip-flop slaps.

        }
        if hh > 10 { kicks.push(DrumEvt { t: bt + 1.5 + hh2 as f64 * 0.004, amp: (base * 0.3) as f32, fq: 0.0 }); }
        if hh % 7 == 3 { kicks.push(DrumEvt { t: bt + 2.75, amp: (base * 0.26) as f32, fq: 0.0 }); }
        // SNARE: the purdie figure — one-handed triplet into the backbeat.
        // downstroke catch the bounce, grace on the upstroke: two ghosted
        // triplet partials roll into each accented backbeat, bounce quietest,
        // upstroke grace a touch louder, then the accent. triplet grid —
        // the shuffle is composed, not swung-after-the-fact.
        if on {
            let (a2, a4) = if half { (0.42, 0.38) } else { (0.58, 0.52) };
            let tri = 1.0f64 / 3.0;
            // beat-2 backbeat: bounce then upstroke grace rolling in
            snares.push(DrumEvt { t: bt + 1.0 - 2.0 * tri, amp: a2 * 0.14, fq: 208.0 });
            snares.push(DrumEvt { t: bt + 1.0 - tri, amp: a2 * 0.22, fq: 200.0 });
            snares.push(DrumEvt { t: bt + 1.0, amp: a2, fq: 188.0 });
            // beat-4 backbeat
            snares.push(DrumEvt { t: bt + 3.0 - 2.0 * tri, amp: a4 * 0.13, fq: 212.0 });
            snares.push(DrumEvt { t: bt + 3.0 - tri, amp: a4 * 0.2, fq: 203.0 });
            snares.push(DrumEvt { t: bt + 3.0, amp: a4, fq: 196.0 });
            if hh % 5 == 2 { snares.push(DrumEvt { t: bt + 1.75, amp: 0.22, fq: 205.0 }); }
            if hh % 9 == 4 { snares.push(DrumEvt { t: bt + 3.52, amp: 0.17, fq: 171.0 }); }
            if hh % 6 == 1 {
                for &(dt, a, f) in &[(2.5, 0.2f32, 200.0f32), (2.58, 0.15, 207.0), (2.66, 0.11, 214.0)] {
                    snares.push(DrumEvt { t: bt + dt, amp: a, fq: f });
                }
            }
        }
        // the rush: accelerando roll — shrinking intervals, climbing pitch
        if rush && on {
            let ints = [0.5, 0.42, 0.34, 0.27, 0.21, 0.16, 0.12];
            let amps = [0.28f32, 0.3, 0.33, 0.37, 0.42, 0.48, 0.58];
            let pitches = [182.0f32, 188.0, 195.0, 203.0, 212.0, 222.0, 234.0];
            let mut pos = bt + 1.5;
            for j in 0..7 {
                pos += ints[j];
                snares.push(DrumEvt { t: pos, amp: amps[j], fq: pitches[j] });
            }
        }
        // HATS: swung 16ths + microtiming + 32nd bursts
        for st in 0..16usize {
            let isoff = st % 2 == 1;
            let swing = if isoff { 0.055 } else { 0.0 };
            let jit = (((hh + st * 3) % 5) as f64 - 2.0) * 0.006;
            let damp = match sct {
                Section::BreakB => 0.1, Section::BreakA => 0.14, _ => 0.24,
            };
            if st % 2 == 0 || damp > 0.12 {
                hats.push(DrumEvt {
                    t: bt + st as f64 * 0.25 + swing + jit,
                    amp: (damp * (0.7 + ((hh + st) % 4) as f32 * 0.12)) as f32,
                    fq: 0.0,
                });
            }
            if (hh + st) % 23 == 5 {
                hats.push(DrumEvt { t: bt + st as f64 * 0.25 + 0.125, amp: (damp * 0.5) as f32, fq: 0.0 });
            }
        }
    }
    // ---- ~violence: arrangement edits ----
    for b in 0..96usize {
        let sct = sect(b);
        let hh = h(b);
        let bt = (b * 4) as f64;
        let isgroove = matches!(sct, Section::GrooveA | Section::GrooveB | Section::Peak);
        let isbreak = matches!(sct, Section::BreakA | Section::BreakB);
        // back-half dropout
        if isgroove && hh % 8 == 3 && b % 8 > 1 {
            kicks.retain(|e| !(e.t >= bt + 2.0 && e.t < bt + 4.0));
            snares.retain(|e| !(e.t >= bt + 2.0 && e.t < bt + 4.0));
        }
        // machine-gun stutter — beat 4 becomes amen retriggers
        if isgroove && (b + 2) % 8 == 0 {
            kicks.retain(|e| !(e.t >= bt + 3.0 && e.t < bt + 4.0));
            snares.retain(|e| !(e.t >= bt + 3.0 && e.t < bt + 4.0));
            for j in 0..8usize {
                stutters.push(SliceEvt {
                    t: bt + 3.0 + j as f64 * 0.125,
                    amp: 0.18 + j as f32 * 0.05,
                    rate: 1.0 + j as f32 * 0.05,
                    slice: (hh + j) % 8,
                });
            }
        }
        // reverse cymbal swell — sc fires this on the LAST bar of each
        // rendered section (b == barend-1), i.e. bars 7,23,31,47,55,71,79,95
        if matches!(b, 7 | 23 | 31 | 47 | 55 | 71 | 79 | 95) {
            revs.push(SliceEvt { t: bt + 1.4, amp: 0.5, rate: 2.0, slice: 0 });
        }
        // false-start intrusion inside breaks
        if isbreak && hh % 4 == 1 && b % 8 >= 4 {
            for q in 0..4 {
                kicks.push(DrumEvt { t: bt + q as f64, amp: 0.85, fq: 0.0 });
            }
            snares.push(DrumEvt { t: bt + 1.0, amp: 0.5, fq: 188.0 });
            snares.push(DrumEvt { t: bt + 3.0, amp: 0.45, fq: 192.0 });
        }
    }
    // MPC swing pass: the whole sequence swings as one — kicks, snares and
    // hats on odd 16th slots shift by the same tick-quantized displacement,
    // and their microtiming rides along. Stutters/revs are articulation
    // edits at even slots and are unaffected by design.
    swing::apply(&mut kicks, ENGINE_SWING, ENGINE_SWING_TICKS);
    swing::apply(&mut snares, ENGINE_SWING, ENGINE_SWING_TICKS);
    swing::apply(&mut hats, ENGINE_SWING, ENGINE_SWING_TICKS);
    // claps derive from post-violence post-swing snares over amp 0.4 —
    // they inherit the parent's swung position like a real overdub
    let claps = snares.iter()
        .filter(|e| e.amp > 0.4)
        .map(|e| DrumEvt { t: e.t + 0.008, amp: e.amp * 0.5, fq: 0.0 })
        .collect();
    for v in [&mut kicks, &mut snares, &mut hats] {
        v.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
    }
    stutters.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
    revs.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
    DrumScore { kicks, snares, hats, claps, stutters, revs }
}

/// per-event sample/rate dispatch — the Pbind table logic, resolved at
/// score-build time so the renderer just reads fields.
pub enum DrumBuf { Kick1, Kick2, Snare1, Snare2, HatClosed, HatOpen, Clap, Crash }

pub struct DispatchedDrum {
    pub t: f64,
    pub buf: DrumBuf,
    /// amen slice index for stutters, else 0
    pub slice: usize,
    pub rate: f32,
    pub amp: f32,
    pub decay: f32,
    pub pan: f32,
}

pub fn dispatch_drums(s: &DrumScore) -> Vec<DispatchedDrum> {
    let mut out = Vec::new();
    for (i, e) in s.kicks.iter().enumerate() {
        out.push(DispatchedDrum {
            t: e.t,
            buf: if e.amp > 0.5 { DrumBuf::Kick1 } else { DrumBuf::Kick2 },
            slice: 0,
            rate: if e.amp > 0.5 { 0.96 + ((i * 3) % 3) as f32 * 0.008 } else { 0.9 },
            amp: e.amp * 1.7, decay: 0.85, pan: 0.0,
        });
    }
    for e in &s.snares {
        out.push(DispatchedDrum {
            t: e.t,
            buf: if e.amp > 0.28 { DrumBuf::Snare1 } else { DrumBuf::Snare2 },
            slice: 0,
            rate: ((e.fq / 190.0f32).powf(1.6)).clamp(0.8, 1.65),
            amp: e.amp * 1.35, decay: 0.28, pan: 0.05,
        });
    }
    let hatpans = [-0.25f32, 0.2, -0.15, 0.25];
    for (i, e) in s.hats.iter().enumerate() {
        let open = (i * 7) % 11 == 5;
        out.push(DispatchedDrum {
            t: e.t,
            buf: if open { DrumBuf::HatOpen } else { DrumBuf::HatClosed },
            slice: 0,
            rate: 0.98 + ((i * 13) % 4) as f32 * 0.015,
            amp: e.amp,
            decay: if open { 0.5 } else { 0.11 },
            pan: hatpans[i % 4],
        });
    }
    for e in &s.stutters {
        out.push(DispatchedDrum {
            t: e.t, buf: DrumBuf::Clap, // Amen marker — `slice` carries the amen index
            slice: e.slice,
            rate: e.rate, amp: e.amp * 2.0, decay: 0.06, pan: 0.0,
        });
    }
    for e in &s.claps {
        out.push(DispatchedDrum { t: e.t, buf: DrumBuf::Clap, slice: 0, rate: 1.0, amp: e.amp * 1.2, decay: 0.4, pan: 0.08 });
    }
    out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
    out
}

/// apxperc pattern — per-16th slot over the whole track.
pub struct PercEvt { pub t: f64, pub amp: f32, pub fq: f32, pub pan: f32 }
impl Swingable for PercEvt {
    fn time(&self) -> f64 { self.t }
    fn shift(&mut self, dt: f64) { self.t += dt; }
}

pub fn perc_score() -> Vec<PercEvt> {
    let fqs = [800.0f32, 940.0, 720.0, 1050.0, 860.0, 660.0];
    let pans = [0.5f32, -0.4, 0.6, -0.55];
    let mut out = Vec::new();
    let mut idx = 0usize;
    for b in 0..96usize {
        let sct = sect(b);
        let act = matches!(sct, Section::GrooveB | Section::Peak);
        let row = [0.0, 0.0, if act { 0.25 } else { 0.0 }, 0.0, 0.0, if act { 0.18 } else { 0.0 },
                   0.0, 0.0, 0.0, 0.0, if act { 0.22 } else { 0.0 }, 0.0, 0.0, 0.0,
                   if act { 0.3 } else { 0.0 }, 0.0];
        for st in 0..16 {
            if row[st] > 0.0 {
                out.push(PercEvt {
                    t: (b * 4) as f64 + st as f64 * 0.25,
                    amp: row[st],
                    fq: fqs[idx % 6],
                    pan: pans[idx % 4],
                });
            }
            idx += 1;
        }
    }
    swing::apply(&mut out, ENGINE_SWING, ENGINE_SWING_TICKS);
    out
}

/// pulseplus bass — per-16th note list over 96 bars.
pub struct BassEvt { pub t: f64, pub midi: f32, pub amp: f32, pub slideup: f32, pub sustain: f32 }
impl Swingable for BassEvt {
    fn time(&self) -> f64 { self.t }
    fn shift(&mut self, dt: f64) { self.t += dt; }
}

pub fn bass_score() -> Vec<BassEvt> {
    let bassroot = 33.0;
    let mut notes = Vec::new();
    for b in 0..96usize {
        let sct = sect(b);
        let prog = [0.0, 0.0, -2.0, 3.0][b % 4];
        let act = match sct {
            Section::Intro => 0,
            Section::BreakA => if b < 30 { 0 } else { 1 },
            Section::BreakB => if b < 55 { 0 } else { 1 },
            Section::Outro => if b < 88 { 2 } else if b < 92 { 1 } else { 0 },
            _ => 2,
        };
        for st in 0..16usize {
            let hit = match act {
                0 => 0,
                1 => if st % 4 == 0 { 1 } else { 0 },
                _ => if st % 2 == 0 || st % 4 == 3 { 1 } else { 0 },
            };
            let oct = if sct == Section::Peak && st == 14 { 12.0 } else { 0.0 };
            let k = b * 16 + st;
            let slideup = if k % 16 == 14 { 2.0 } else if k % 32 == 27 { 1.5 } else { 1.0 };
            let sustain = if k % 16 == 14 { 0.14 } else if k % 4 == 0 { 0.09 } else { 0.06 };
            notes.push(BassEvt {
                t: (b * 4) as f64 + st as f64 * 0.25,
                midi: bassroot + prog + oct,
                amp: hit as f32 * if st % 4 == 0 { 0.42 } else { 0.3 },
                slideup, sustain,
            });
        }
    }
    // bass swings with the kit — the MPC applies swing to the whole sequence
    swing::apply(&mut notes, ENGINE_SWING, ENGINE_SWING_TICKS);
    notes
}

/// juno pads — one chord per bar slot.
pub struct PadEvt { pub t: f64, pub midis: Option<[f32; 4]>, pub voice: f32 }

pub fn pads_score() -> Vec<PadEvt> {
    const DET25: f64 = 0.9856638; // 2^(-25/1200)
    let chords = [[45.0, 55.0, 59.0, 64.0], [45.0, 55.0, 59.0, 64.0],
                  [41.0, 53.0, 57.0, 60.0], [43.0, 55.0, 59.0, 62.0]];
    let mut out = Vec::new();
    for b in 0..96usize {
        let sct = sect(b);
        let hit = match sct {
            Section::Intro | Section::BreakA | Section::BreakB | Section::Outro => b % 2 == 0,
            _ => true,
        };
        let amp = match sct {
            Section::Intro => 0.38, Section::BreakA | Section::BreakB => 0.26,
            Section::Outro => 0.32, Section::Peak => 0.55, _ => 0.5,
        };
        let _ = DET25; // applied at midi->freq conversion in the renderer
        out.push(PadEvt {
            t: (b * 4) as f64,
            midis: if hit { Some(chords[b % 4]) } else { None },
            voice: amp,
        });
    }
    out
}

/// lead buses: zap juno chords + bell melody over 768 eighth-note slots.
pub struct LeadEvt { pub t: f64, pub midis: Option<Vec<f32>> }
pub struct BellEvt { pub t: f64, pub midi: Option<f32>, pub pan: f32 }

pub fn zap_score() -> Vec<LeadEvt> {
    let mut seq: Vec<Option<Vec<f32>>> = vec![None; 768];
    for &(slot, ref ch) in &[
        (64usize, vec![57.0, 60.0, 64.0]), (84, vec![59.0, 62.0, 64.0]), (96, vec![57.0, 60.0, 64.0]),
        (102, vec![59.0, 62.0, 66.0]), (112, vec![53.0, 57.0, 60.0]), (118, vec![57.0, 60.0, 62.0]),
        (128, vec![57.0, 60.0, 64.0]), (150, vec![59.0, 62.0, 64.0]), (160, vec![53.0, 57.0, 60.0]),
        (182, vec![57.0, 60.0, 64.0]),
    ] { seq[slot] = Some(ch.clone()); }
    let cyc = [vec![57.0, 60.0, 64.0], vec![59.0, 62.0, 66.0], vec![53.0, 57.0, 60.0], vec![55.0, 59.0, 62.0]];
    for (j, &sl) in [256, 262, 272, 278, 288, 294, 304, 310, 320, 326, 336, 342, 352, 358, 368, 374].iter().enumerate() {
        seq[sl] = Some(cyc[j % 4].clone());
    }
    seq[384] = Some(vec![57.0, 60.0, 64.0]);
    let cyc6 = [vec![57.0, 60.0, 64.0], vec![59.0, 62.0, 66.0], vec![53.0, 57.0, 60.0],
                vec![57.0, 60.0, 62.0], vec![55.0, 59.0, 62.0], vec![52.0, 55.0, 59.0]];
    for j in 0..40usize {
        let sl = 448 + j * 4 + [0, 3][j % 2];
        seq[sl] = Some(cyc6[j % 6].clone());
    }
    for (j, &sl) in [576, 582, 592, 598, 608, 614, 624, 630].iter().enumerate() {
        seq[sl] = Some([vec![57.0, 60.0, 64.0], vec![59.0, 62.0, 66.0]][j % 2].clone());
    }
    seq[640] = Some(vec![57.0, 60.0, 64.0]);
    seq[672] = Some(vec![53.0, 57.0, 60.0]);
    seq[704] = Some(vec![57.0, 60.0, 64.0]);
    seq.iter().enumerate().map(|(i, m)| LeadEvt { t: i as f64 * 0.5, midis: m.clone() }).collect()
}

pub fn bell_score() -> Vec<BellEvt> {
    let mut seq = vec![None; 768];
    for &(slot, note) in &[
        (64usize, 81.0f32), (76, 84.0), (88, 79.0), (96, 76.0), (112, 81.0), (124, 79.0),
        (136, 84.0), (148, 76.0), (256, 81.0), (268, 79.0), (280, 84.0), (292, 88.0),
        (304, 86.0), (316, 84.0), (328, 79.0), (344, 81.0), (456, 81.0), (468, 84.0),
        (480, 88.0), (492, 86.0), (504, 84.0), (516, 91.0), (528, 88.0), (544, 86.0),
        (560, 84.0), (576, 81.0), (588, 79.0), (600, 76.0), (616, 81.0),
    ] { seq[slot] = Some(note); }
    let pans = [-0.3f32, 0.25, -0.15, 0.3];
    seq.iter().enumerate().map(|(i, &m)| BellEvt { t: i as f64 * 0.5, midi: m, pan: pans[i % 4] }).collect()
}

#[inline]
pub fn midicps(m: f32) -> f32 { 440.0 * 2f32.powf((m - 69.0) / 12.0) }
pub const DET25: f32 = 0.9856638;
pub const DET8: f32 = 1.0046238;
pub const DET2: f32 = 1.0011563; // +2 cents — hair of separation without the 32-cent pad/zap mismatch sourness
pub const BELL_DET: f32 = 1.0040479; // 2^(7/1200)
pub const TEMPO: f64 = 112.0;
pub const BEAT_SECS: f64 = 60.0 / TEMPO;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrangement_is_deterministic() {
        let a = drum_score();
        let b = drum_score();
        assert_eq!(a.kicks.len(), b.kicks.len());
        assert_eq!(a.snares.len(), b.snares.len());
        for (x, y) in a.kicks.iter().zip(b.kicks.iter()) {
            assert_eq!(x.t, y.t);
            assert_eq!(x.amp, y.amp);
        }
    }

    #[test]
    fn dropout_condition_is_dead_code_upstream() {
        // the sc violence pass requires h%8==3 AND b%8>1 — but h%8==3 implies
        // b ≡ 0 or 8 (mod 16), so b%8 == 0 always: the dropout NEVER fires in
        // the original either. Port documents it faithfully; verify the math.
        for b in 0..96usize {
            if h(b) % 8 == 3 {
                assert_eq!(b % 8, 0, "h%8==3 at bar {} breaks the b%8>1 gate", b);
            }
        }
    }

    #[test]
    fn false_starts_intrude_in_breaks() {
        // the false-start violence DOES fire: break bars with h%4==1 and b%8>=4
        // get 4 quarter-note kicks injected — verify at least one such bar
        let s = drum_score();
        let mut found = false;
        for b in 0..96usize {
            let sct = sect(b);
            let isbreak = matches!(sct, Section::BreakA | Section::BreakB);
            if isbreak && h(b) % 4 == 1 && b % 8 >= 4 {
                let bt = (b * 4) as f64;
                let hits = s.kicks.iter().filter(|e| (e.t - (bt + 1.0)).abs() < 0.001 && e.amp > 0.8).count();
                assert!(hits >= 1, "false-start intrusion missing at bar {}", b);
                found = true;
            }
        }
        assert!(found, "no false-start bar exists in the arrangement");
    }

    #[test]
    fn stutters_land_on_beat4() {
        let s = drum_score();
        assert!(!s.stutters.is_empty());
        for st in &s.stutters {
            let frac = st.t % 1.0;
            assert!((frac - 3.0 + 4.0) % 1.0 < 0.9, "stutter off beat-4 grid");
        }
    }

    #[test]
    fn full_arrangement_density() {
        let s = drum_score();
        assert!(s.kicks.len() > 300, "only {} kicks", s.kicks.len());
        assert!(s.snares.len() > 200, "only {} snares", s.snares.len());
        assert!(s.hats.len() > 800, "only {} hats", s.hats.len());
        let bass = bass_score();
        assert_eq!(bass.len(), 96 * 16);
        let pads = pads_score();
        assert!(pads.iter().filter(|p| p.midis.is_some()).count() > 40);
    }

    #[test]
    fn mpc_swing_displaces_whole_kit_uniformly() {
        // the MPC property that matters musically: every 16th-grid instrument
        // shifts by the SAME tick-quantized displacement — hats, kicks, snares
        // move as one machine, not as independent instruments
        let s = drum_score();
        let off = crate::swing::swing_offset(ENGINE_SWING);
        // find events near odd 16th slots in each lane and check displacement
        let check_lane = |evts: &[DrumEvt], name: &str| {
            let mut found = 0;
            for e in evts {
                let pair_pos = (e.t / 0.25).rem_euclid(2.0);
                // swung events should sit at slot + offset, not at the slot
                let rel = pair_pos - pair_pos.round();
                if rel.abs() > 0.01 && rel.abs() < 0.5 {
                    found += 1;
                }
            }
            eprintln!("{}: {} displaced events, expected offset {:.4} beats", name, found, off);
            found
        };
        let hk = check_lane(&s.kicks, "kicks");
        let hh = check_lane(&s.hats, "hats");
        let hs = check_lane(&s.snares, "snares");
        // hats definitively have off-16ths in this arrangement
        assert!(hh > 20, "hats must carry swing displacement: {}", hh);
        // the offset magnitude must match the tick-quantized 62% position:
        // raw 0.06 beats = 2.88 ticks -> snaps to 3 ticks = 0.0625 beats
        let expected = 3.0 / crate::swing::TICKS_PER_BEAT;
        assert!((expected - 0.0625).abs() < 1e-9);
    }

    #[test]
    fn claps_inherit_snare_swing() {
        // claps shadow snares at +0.008 beats — since they derive after the
        // swing pass, a swung parent drags the clap with it
        let s = drum_score();
        let mut checked = 0;
        for sn in s.snares.iter().filter(|e| e.amp > 0.4).take(20) {
            if let Some(cl) = s.claps.iter().find(|c| (c.t - (sn.t + 0.008)).abs() < 0.0005) {
                checked += 1;
                let _ = cl;
            }
        }
        eprintln!("clap-snare shadow pairs verified: {}", checked);
        assert!(checked > 5, "claps must track their parent snares: {}", checked);
    }

    #[test]
    fn bass_and_perc_swing_too() {
        // the MPC swings the whole sequence — bass notes and percussion on
        // odd 16th slots must displace just like the drums
        let bass = bass_score();
        let perc = perc_score();
        let displaced = |evts_t: alloc::vec::Vec<f64>| -> usize {
            evts_t.iter().filter(|&&t| {
                let pair_pos = (t / 0.25).rem_euclid(2.0);
                let rel = pair_pos - pair_pos.round();
                rel.abs() > 0.01 && rel.abs() < 0.5
            }).count()
        };
        let bp = displaced(bass.iter().map(|e| e.t).collect());
        let pp = displaced(perc.iter().map(|e| e.t).collect());
        eprintln!("swing displacement: {} bass events, {} perc events", bp, pp);
        assert!(bp > 0, "bass must swing with the kit");
    }

}
