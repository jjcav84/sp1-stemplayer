//! lonely — the detroit synthesis composition. deterministic arrangement
//! engine in the composition.rs idiom: pure functions of bar index, hash-driven
//! variation, no RNG.
//!
//! reference triangle (measured, not remembered):
//!   omar s "just ask the lonely"  — 120.2bpm, blues E/Eb double-third rub,
//!       ghosted loose kick, subby sparse bass, hats grid-tight, 10min evolution
//!   theo parrish "lost angel"     — 114.8bpm, maj7 jazz harmony (Bbmaj7/Fmaj7),
//!       tighter kick, richer chords
//!   frank wiedemann "moorthon ii" — semitone chromaticism, metronomic kick,
//!       the ONLY reference with measured swing: +8.4ms odd-16th hat drag
//!
//! the synthesis: 117bpm, F-centered. maj7 pads from theo, blues chromaticism
//! in the bass and lead from omar, metronomic kick + lightly dragged hats from
//! wiedemann. the drums are tanzmaus synthesis run through the sp1200 chain —
//! omar's machine, and the reason the hats and claps in the references sound
//! like that: 12-bit, 26.04kHz, zero-order-hold images preserved.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::swing;
use alloc::vec::Vec;

pub const TEMPO: f64 = 117.0;
pub const BEAT_SECS: f64 = 60.0 / TEMPO;
pub const BARS: usize = 96;

/// the hat drag — wiedemann's measured odd-16th displacement scaled down to
/// the constant 8th-hat grid. 4ms at 117bpm = 0.0078 beats. NOT swing in the
/// MPC sense: the references are grid-tight, but the hats sit a hair behind
/// the beat — a lazy drag, not a shuffle. constant, systematic, like linn says:
/// the playback timing should be very accurate; the magic is displacement.
pub const HAT_DRAG: f64 = 0.0078;

/// sections of the 96-bar arrangement. long-evolution logic compressed:
/// elements are added and subtracted, nothing ever drops out completely
/// until the outro strip — that's the reference shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section { Intro, GrooveA, BreakA, GrooveB, BreakB, Peak, Repr, Outro }

pub fn sect(bar: usize) -> Section {
    match bar {
        b if b < 8 => Section::Intro,
        b if b < 24 => Section::GrooveA,
        b if b < 28 => Section::BreakA,
        b if b < 44 => Section::GrooveB,
        b if b < 52 => Section::BreakB,
        b if b < 72 => Section::Peak,
        b if b < 80 => Section::Repr,
        _ => Section::Outro,
    }
}

#[inline]
fn h(bar: usize) -> usize { (bar * 37 + 11) % 16 }
#[inline]
fn h2(bar: usize) -> usize { (bar * 53 + 7) % 13 }

// ---------------------------------------------------------------------------
// event types
// ---------------------------------------------------------------------------

/// tanzmaus drum hit — construction is the trigger downstream.
#[derive(Clone, Copy, Debug)]
pub struct DrumEvt {
    pub t: f64,
    pub amp: f32,
    pub fq: f32,      // tom/shell tuning class; 0 where unused
    pub open: bool,   // hats: open or closed
    pub pan: f32,
}

/// tb303 step — the acid bassline language: pitch, gate, accent, legato, and
/// the filter the note speaks through. legato means NO retrigger: the tie
/// continues while pitch slews (the most common 303-emulation bug is resetting
/// envelopes on a legato note — the machine's own comment).
#[derive(Clone, Copy, Debug)]
pub struct BassEvt {
    pub t: f64,
    pub midi: f32,
    pub dur: f64,     // beats of gate
    pub accent: f32,  // 0..1
    pub legato: bool, // slide into this note from the previous
    pub cutoff: f32,  // per-note filter target — arrangement automation lives here
}

/// jupiter pad chord — sustained bed voices, attack/release in seconds.
#[derive(Clone, Copy, Debug)]
pub struct PadEvt {
    pub t: f64,
    pub midis: [u8; 5],
    pub n: usize,
    pub dur: f64,     // seconds of audible life target
    pub amp: f32,
    pub cutoff: f32,
    pub attack: f32,
}

/// rev2 stab — MIDI-brain synth: note_on/off pairs downstream.
#[derive(Clone, Copy, Debug)]
pub struct StabEvt {
    pub t: f64,
    pub midis: [u8; 4],
    pub n: usize,
    pub dur: f64,     // beats of gate
    pub vel: f32,
}

/// matriarch lead note — score-paradigm trigger, one per note.
#[derive(Clone, Copy, Debug)]
pub struct LeadEvt {
    pub t: f64,
    pub midi: f32,
    pub dur: f64,     // seconds of audible life target
    pub amp: f32,
}

// ---------------------------------------------------------------------------
// harmony — the vocabulary every voice draws from
// ---------------------------------------------------------------------------

// F-centered. the vamp: three bars of F color, one bar of Bb — deep house
// sits on one chord for ages then moves; the movement is the event.
// F maj color:  F A C E G  (maj9, the theo evidence)
// Bb maj color: Bb D F A   (maj7)
// the omar blues rub lives in the BASS and LEAD, not the pads: Eb against E,
// chromatic approaches into roots. keeping the rub out of the pads is what
// lets the pads stay warm while the bassline carries the tension.

/// roots for the 4-bar vamp cycle, as midi. F1=29, Bb1=34, C2=36 (peak lift).
pub fn vamp_root(bar: usize) -> u8 {
    match bar % 4 {
        3 => 34, // Bb — the movement bar
        _ => 29, // F — the sit
    }
}

/// the pad voicings. tight, around the third octave — deep house chords sit
// where the bass leaves room. voiced in 4ths+color, max 5 notes.
pub fn vamp_pad(bar: usize) -> ([u8; 5], usize) {
    match bar % 4 {
        3 => ([58, 62, 65, 69, 0], 4), // Bb3 D4 F4 A4 — Bbmaj7
        _ => ([53, 57, 60, 64, 67], 5), // A3 C4 E4 G4 over low F3 — the bed carries the root
    }
}

/// the stab voicings — ROOTLESS upper structures, because the 303 already
/// owns the root. A C E G over an F bass IS Fmaj9; D F A C over Bb IS
/// Bbmaj9. rootless voicing is the jazz move theo would recognize: the chord
/// is the sum of what the bass and the stab say together, and neither says
/// the whole thing alone.
pub fn vamp_stab(bar: usize) -> ([u8; 4], usize) {
    match bar % 4 {
        3 => ([62, 65, 69, 72], 4),  // D4 F4 A4 C5 — Dm7 over Bb = Bbmaj9
        _ => ([57, 60, 64, 67], 4),  // A3 C4 E4 G4 — Am7 over F = Fmaj9
    }
}

// ---------------------------------------------------------------------------
// drums — tanzmaus vocabulary
// ---------------------------------------------------------------------------

pub struct DrumScore {
    pub kicks: Vec<DrumEvt>,
    pub snares: Vec<DrumEvt>,
    pub hats: Vec<DrumEvt>,
    pub toms: Vec<DrumEvt>,
}

pub fn drum_score() -> DrumScore {
    let (mut kicks, mut snares, mut hats, mut toms) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for b in 0..BARS {
        let sct = sect(b);
        let hh = h(b);
        let hh2 = h2(b);
        let bt = (b * 4) as f64;
        let outro_fade = if b >= 92 { ((96 - b) as f32) * 0.25 } else { 1.0 };
        let base = match sct {
            Section::Intro => 0.82,
            Section::BreakA | Section::BreakB => 0.7,
            Section::Peak => 1.0,
            Section::Outro => 0.85 * outro_fade,
            _ => 0.95,
        };

        // KICK — metronomic by reference evidence. wiedemann's kick measured
        // dead-on; omar's ghosts live in the SNARE and arrangement, not here.
        // jitter is +-2.3ms maximum — the machine's clock, not a drunk drummer.
        // no flams, no doubles in the grid — omar's kick extras were the rare
        // pickup hit, hash-gated hard.
        let kick_out = match sct {
            // breakdowns: the kick leaves for 2 bars at the break midpoint —
            // the reference drop. it never leaves for long.
            Section::BreakB if b >= 48 && b < 50 => true,
            Section::Outro if b >= 92 => true,
            _ => false,
        };
        if !kick_out {
            for q in 0..4usize {
                // halftime entrance: bars 0-4 play beats 0+2 only. the first-hit
                // ear-report diagnosed the intro as a naked booming sub with no
                // masking — sparse exposure is the genre answer, the groove
                // builds to four-on-floor by bar 4 instead of arriving instant
                if b < 2 { continue; } // the kick waits for the pad stream — no naked hit ever exists
                if b < 4 && q % 2 == 1 { continue; }
                let jit = (((hh + q * 5) % 7) as f64 - 3.0) * 0.0015;
                // the entrance fade: kicks ramp in over the first two bars.
                // musical truth first — the references ENTER their grooves,
                // nobody opens with a naked full-velocity kick at sample zero.
                // it also dodges the mastering artifact the ear caught: the
                // chain's 2s-release compressors have no gain reduction bedded
                // in at sample zero, so hit one otherwise passes uncompressed.
                let fade = if b == 0 { 0.5 } else if b == 1 { 0.78 } else { 1.0 };
                let amp = [1.0, 0.84, 0.92, 0.82][q] * base * fade;
                kicks.push(DrumEvt { t: bt + q as f64 + jit, amp, fq: 0.0, open: false, pan: 0.0 });
            }
            // the rare pickup — 2 bars in 16, position fixed within the bar.
            // it answers the groove instead of cluttering it.
            if hh == 3 { kicks.push(DrumEvt { t: bt + 2.75, amp: base * 0.24, fq: 0.0, open: false, pan: 0.0 }); }
            if hh == 11 && sct != Section::Intro { kicks.push(DrumEvt { t: bt + 1.5, amp: base * 0.2, fq: 0.0, open: false, pan: 0.0 }); }
        }

        // SNARE — the backbeat on 2+4, entering after the intro. omar's
        // looseness lives HERE: grace ghosts before the hit, hash-gated,
        // riding slightly ahead. sparse in the reprise.
        let snare_on = !matches!(sct, Section::Intro) && !(sct == Section::Outro && b >= 92);
        if snare_on {
            for &beat in &[1.0f64, 3.0] {
                let amp = base * if beat > 2.0 { 0.92 } else { 1.0 };
                snares.push(DrumEvt { t: bt + beat, amp, fq: 0.0, open: false, pan: 0.05 });
                // the ghosted grace — one bar in three, 30-50ms ahead, quiet.
                // this is the live-hand evidence: not a flam (nobody flams a
                // machine backbeat on purpose every bar), an occasional drag.
                if (hh + beat as usize) % 3 == 0 && sct != Section::BreakB {
                    let grace = 0.06 + (hh2 % 3) as f64 * 0.012;
                    snares.push(DrumEvt { t: bt + beat - grace, amp: amp * 0.22, fq: 0.0, open: false, pan: 0.05 });
                }
            }
            // omar's syncopated extra — the loose offbeat snare that makes it
            // detroit instead of germany. rare, quiet, only in full sections.
            if matches!(sct, Section::GrooveB | Section::Peak) && hh % 5 == 1 {
                snares.push(DrumEvt { t: bt + 3.75, amp: base * 0.3, fq: 0.0, open: false, pan: 0.12 });
            }
        }

        // HATS — the arrangement's energy meter. the reference evidence: hats
        // enter minimal and OPEN over minutes. here: closed offbeat 8ths first,
        // 16th fills and open hats arrive by section, density hash-driven.
        // ALL hats ride HAT_DRAG behind the grid — the lazy constant drag.
        let hat_on = !matches!(sct, Section::Intro) || b >= 4;
        if hat_on {
            for q in 0..4usize {
                // the offbeat — constant, the spine
                let amp = base * 0.5;
                let is_open_pos = q == 1 || q == 3;
                let open = is_open_pos && match sct {
                    Section::GrooveB => hh % 4 == 0,
                    Section::Peak => hh % 2 == 0,
                    Section::Repr => hh % 4 == 1,
                    _ => false,
                };
                hats.push(DrumEvt {
                    t: bt + q as f64 + 0.5 + HAT_DRAG,
                    amp: if open { amp * 1.15 } else { amp },
                    fq: 0.0, open, pan: 0.25,
                });
                // 16th fills — groove onwards, hash-gated per position
                if matches!(sct, Section::GrooveB | Section::Peak | Section::Repr) {
                    if (hh + q * 3) % 4 == 2 {
                        let pos = bt + q as f64 + 0.25 + HAT_DRAG + swing::offset_for_time(bt + q as f64 + 0.25, 0.54, true);
                        hats.push(DrumEvt { t: pos, amp: amp * 0.45, fq: 0.0, open: false, pan: 0.3 });
                    }
                    if (hh2 + q) % 5 == 3 && sct == Section::Peak {
                        let pos = bt + q as f64 + 0.75 + HAT_DRAG + swing::offset_for_time(bt + q as f64 + 0.75, 0.54, true);
                        hats.push(DrumEvt { t: pos, amp: amp * 0.4, fq: 0.0, open: false, pan: 0.2 });
                    }
                }
            }
        }

        // TOMS — section-boundary fills only, last bar of each 8-bar phrase.
        // three hits descending, quiet — punctuation, not a drum solo.
        if (b + 1) % 8 == 0 && matches!(sct, Section::GrooveA | Section::GrooveB | Section::Peak) {
            let fqs = [110.0f32, 87.0, 73.0];
            for (i, &fq) in fqs.iter().enumerate() {
                toms.push(DrumEvt {
                    t: bt + 2.5 + i as f64 * 0.5,
                    amp: base * 0.4,
                    fq, open: false, pan: -0.15 + i as f32 * 0.15,
                });
            }
        }
    }
    DrumScore { kicks, snares, hats, toms }
}

// ---------------------------------------------------------------------------
// bass — the tb303 hypnotic core
// ---------------------------------------------------------------------------

pub fn bass_score() -> Vec<BassEvt> {
    let mut evts = Vec::new();
    for b in 0..BARS {
        let sct = sect(b);
        let bt = (b * 4) as f64;
        let hh = h(b);
        let hh2 = h2(b);
        let root = vamp_root(b) as i32;

        // sectional presence — the bass is the LAST element in and never
        // fully leaves once it arrives (the reference shape: subtraction at
        // the very end only).
        let active = match sct {
            Section::Intro => false,
            Section::BreakB if b < 50 => false, // the drop — bass leaves WITH the kick
            Section::Outro if b >= 88 => false, // final strip — pads carry the ending
            _ => true,
        };
        if !active { continue; }

        // density by section: grooves full, breaks sparse root-pulses,
        // outro thinning to bare roots.
        let sparse = matches!(sct, Section::BreakA | Section::BreakB | Section::GrooveA) ;
        let thinning = matches!(sct, Section::Outro | Section::Repr);

        // filter automation: pinned LOW — omar's bass is sub-weight, not acid
        // squelch. the opening events are arrangement moves: the peak leans
        // open, the breakdowns close back down. per-note interpolation happens
        // downstream; here the value is a section-level target with bar jitter.
        let cutoff = match sct {
            Section::GrooveA => 320.0,
            Section::BreakA => 260.0,
            Section::GrooveB => 400.0,
            Section::BreakB => 280.0,
            Section::Peak => 560.0 + (hh % 3) as f32 * 60.0, // opening, bar-varied
            Section::Repr => 420.0,
            Section::Outro => 300.0,
            Section::Intro => 300.0,
        };

        // the pattern — 8th-note slots, root-locked, with the vocabulary:
        //   octave pops (slide up, hash-gated)
        //   the chromatic approach E->F or A->Bb (legato — the blues rub lives here)
        //   rests that open space in odd bars
        // accented downbeat, most notes short-gated: punch, not drone.
        for slot in 0..8usize {
            let t = bt + slot as f64 * 0.5;
            // sparse sections: only slots 0, 3, 6 — the pulse
            if sparse && !(slot == 0 || slot == 3 || slot == 6) { continue; }
            if thinning && slot % 2 == 1 { continue; }
            // hash-driven rests — one slot in four-ish goes silent in grooves,
            // never the downbeat. the silence is what makes it hypnotic
            // instead of relentless.
            if !sparse && slot > 0 && (hh + slot * 5) % 7 == 4 { continue; }

            let mut midi = root;
            let mut legato = false;
            let mut accent = if slot == 0 { 0.5 } else { 0.0 };
            let mut dur = 0.32; // short gate — punch

            // octave pop: slots 2 and 6, hash-gated — the acid inflection,
            // slid into (legato) because the 303's octave jump IS a slide.
            if (slot == 2 || slot == 6) && (hh2 + slot) % 3 == 0 && !sparse {
                midi = root + 12;
                legato = true;
                dur = 0.22;
            }
            // the chromatic approach — slot 7 walks into the next bar's root
            // from a semitone below. legato, quiet, the tension that never
            // resolves into the pads. THE omar move, transplanted into the bass.
            if slot == 7 && hh % 2 == 0 && !thinning {
                let next_root = vamp_root(b + 1) as i32;
                midi = next_root - 1;
                legato = true;
                dur = 0.45;
                accent = 0.0;
            }
            // occasional sustained note — the drone underneath, hash-gated rare
            if slot == 3 && hh % 5 == 2 && sparse {
                dur = 1.4;
            }
            // accent scattering — sparse accents off the downbeat too
            if slot != 0 && (hh + slot) % 6 == 1 { accent = 0.35; }

            evts.push(BassEvt {
                t, midi: midi as f32, dur, accent, legato, cutoff,
            });
        }
    }
    evts
}

// ---------------------------------------------------------------------------
// pads — jupiter bed: the chord continuity
// ---------------------------------------------------------------------------

pub fn pad_score() -> Vec<PadEvt> {
    let mut evts = Vec::new();
    for b in 0..BARS {
        let sct = sect(b);
        let bt = (b * 4) as f64;
        // the bed enters at bar 16 — after the groove establishes, the warmth
        // arrives. never leaves until the final strip. in the outro it IS the
        // ending: the last 4 bars are pad alone, long release into silence.
        // texture-first entrance: the bed opens the track at bar 0, quiet and
        // slow-swelling. the splice experiment proved why: hit one read hot in
        // every print until pasted texture accidentally masked it — a naked
        // transient in silence is psychoacoustically maximal at ANY amplitude.
        // the kick now enters into an established stream and gets masked like
        // every other hit. the bed swells to its full bed level by bar 16.
        let active = true;
        if !active { continue; }

        // one chord per bar in movement bars, else the vamp sits for two.
        // the bed never changes faster than the harmony — it's furniture,
        // not a melody.
        if b % 2 == 1 && b % 4 != 3 { continue; }

        let (voicing, n) = vamp_pad(b);
        // attack/release by section — breakdowns swell slow, grooves speak
        // faster, the outro is one long fade.
        let (mut attack, mut dur_mul, mut cutoff, mut amp) = match sct {
            Section::GrooveA => (1.2, 1.0, 1400.0, 0.3),
            Section::GrooveB => (0.5, 1.0, 2200.0, 0.38),
            Section::BreakA | Section::BreakB => (1.8, 1.4, 2600.0, 0.45), // the breakdown bed opens UP
            Section::Peak => (0.3, 1.0, 2800.0, 0.4),
            Section::Repr => (0.8, 1.0, 2000.0, 0.35),
            Section::Outro => (2.2, 2.0, 2400.0, 0.42),
            Section::Intro => (1.5, 1.0, 1200.0, 0.3),
        };
        // the opening swell: slow attack, quiet, dark — texture, not a chord
        // statement. ramps toward full bed level as the drums establish.
        if b < 8 {
            attack = 2.5;
            amp *= 0.4 + b as f32 * 0.06;
            cutoff = 900.0;
        } else if b < 16 {
            attack = 1.8;
            amp *= 0.75;
        }
        let _ = dur_mul;
        let dur_secs = (4.0 * BEAT_SECS * 2.0) * dur_mul; // two bars of life
        evts.push(PadEvt {
            t: bt, midis: voicing, n, dur: dur_secs, amp, cutoff, attack,
        });
    }
    evts
}

// ---------------------------------------------------------------------------
// stabs — rev2: the rhythmic chord conversation
// ---------------------------------------------------------------------------

pub fn stab_score() -> Vec<StabEvt> {
    let mut evts = Vec::new();
    for b in 0..BARS {
        let sct = sect(b);
        let bt = (b * 4) as f64;
        let hh = h(b);
        let hh2 = h2(b);
        // stabs live in the full sections only. they're the energy layer —
        // detroit stabs answer the groove, they don't ride it constantly.
        let active = matches!(sct, Section::GrooveB | Section::Peak);
        if !active { continue; }

        let (voicing, n) = vamp_stab(b);
        // the stab rhythm — offbeat positions, never more than 2 per bar,
        // hash-selected. the classic positions: 1.5 ("and" of 2) and 2.75/3.5.
        // double-hits (two stabs a 16th apart) are the detroit chord-machine
        // signature — hash-gated, one bar in four-ish.
        let positions: &[f64] = match (hh + hh2) % 4 {
            0 => &[1.5],
            1 => &[1.5, 3.5],
            2 => &[2.75],
            _ => &[1.5, 2.75],
        };
        for &pos in positions {
            let vel = 0.5 + ((hh + pos as usize) % 4) as f32 * 0.1;
            evts.push(StabEvt {
                t: bt + pos, midis: voicing, n, dur: 0.3, vel,
            });
            // the double-hit — the second stab shorter, quieter, a 16th later
            if hh % 4 == 2 && pos == 1.5 && sct == Section::Peak {
                evts.push(StabEvt {
                    t: bt + pos + 0.25, midis: voicing, n, dur: 0.18, vel: vel * 0.7,
                });
            }
        }
    }
    evts
}

// ---------------------------------------------------------------------------
// lead — matriarch: the blues answer, sparse by design
// ---------------------------------------------------------------------------

// the motif vocabulary — f minor pentatonic with the E-natural rub (the omar
// double-third, carried in the only voice high enough to sing it). phrases
// are (beat_offset_in_phrase, midi, dur_secs). midi reference: F4=65.
// each motif is a QUESTION shape or an ANSWER shape — answers resolve down.
const MOTIFS: &[(bool, &[(f64, f32, f64)])] = &[
    // question: rises to the rub note E5 (76) and hangs
    (false, &[(0.0, 65.0, 0.5), (1.0, 68.0, 0.4), (2.0, 76.0, 0.9), (3.5, 75.0, 0.6)]),
    // answer: falls from Ab back to F — resolution, the lonely reply
    (true, &[(0.0, 68.0, 0.45), (1.25, 66.0, 0.4), (2.5, 65.0, 1.2)]),
    // question short: the rub alone — E natural against everything, repeated
    (false, &[(0.0, 76.0, 0.3), (0.75, 76.0, 0.35), (2.0, 73.0, 0.7)]),
    // answer long: walks the pentatonic down through C, ends low
    (true, &[(0.0, 70.0, 0.4), (1.0, 68.0, 0.4), (2.0, 66.0, 0.5), (3.0, 63.0, 1.1)]),
];

pub fn lead_score() -> Vec<LeadEvt> {
    let mut evts = Vec::new();
    for b in 0..BARS {
        let sct = sect(b);
        let bt = (b * 4) as f64;
        let hh = h(b);
        // the lead is the last voice in — fragments in the deep breakdown,
        // full conversation in the peak, gone by the reprise. the references
        // hold their top line back for minutes; that's the discipline.
        // REMOVED after the first ear-pass: the melodic matriarch lead read
        // horrible against the groove. the lineage doesn't carry melodic synth
        // leads — groove, bass and chord texture do. the score function stays
        // but its events are gated off at the source; resurrection would want
        // a different voice entirely (keys, not a buzz-saw ladder stack).
        let active = false;
        if !active { continue; }

        // one motif per 2 bars maximum — call-and-response needs the gaps.
        if b % 2 == 1 { continue; }
        // fragments in the breakdown: only sometimes, only answers — the
        // breakdown answers a question nobody asked yet. that's the tease.
        if sct == Section::BreakB && hh % 2 == 1 { continue; }

        let mi = ((hh + h2(b)) % MOTIFS.len()).min(MOTIFS.len() - 1);
        let (_, phrase) = MOTIFS[mi];
        // transpose with the vamp — the lead follows the harmony loosely:
        // Bb bars pull it up a fourth (5 semitones).
        let transpose = if b % 4 == 3 { 5.0 } else { 0.0 };
        for &(off, midi, dur) in phrase.iter() {
            evts.push(LeadEvt {
                t: bt + off,
                midi: midi + transpose,
                dur,
                amp: 0.42,
            });
        }
    }
    evts
}
