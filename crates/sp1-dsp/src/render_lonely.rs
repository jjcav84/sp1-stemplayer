//! render_lonely — the offline stem renderer for the detroit synthesis
//! composition. same dispatch idiom as render.rs: walk cursors over sorted
//! score events, spawn/tick/reap voices per bus, sum to stereo stems.
//!
//! the buses are re-voiced for the reference triangle:
//!   drums: tanzmaus synthesis through the sp1200 chain — omar's machine,
//!     applied BEFORE the plate because that's the real workflow: the drums
//!     are tracked through the 1200 first, the studio processing comes after
//!   bass: a single tb303 sustained voice, sequenced — it IS the bassline
//!   pads: jupiter unison beds (score-paradigm triggers)
//!   stabs+lead: rev2 (MIDI brain, note_on/off) and matriarch (triggers)
//!     share the lead bus the way zaps+bells did before

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::lonely::*;
use crate::composition::midicps;
use crate::instruments::jupiter::Jupiter;
use crate::instruments::matriarch::Matriarch;
use crate::machines::tanzmaus::{TanzKick, TanzSnare, TanzTom, TanzHat};
use crate::machines::tb303::Tb303;
use crate::machines::rev2::Rev2;
use crate::machines::emtplate::EmtPlate;
use crate::effects::sp1200::Sp1200;
use crate::synth::filter::Hpf;
use crate::synth::pan::pan2;

pub struct Stems {
    pub drums: Vec<[f32; 2]>,
    pub bass: Vec<[f32; 2]>,
    pub pads: Vec<[f32; 2]>,
    pub lead: Vec<[f32; 2]>,
}

enum TanzVoice {
    Kick(TanzKick),
    Snare(TanzSnare),
    Tom(TanzTom),
    Hat(TanzHat),
}
impl TanzVoice {
    fn tick(&mut self) -> [f32; 2] {
        match self {
            Self::Kick(v) => v.tick(),
            Self::Snare(v) => v.tick(),
            Self::Tom(v) => v.tick(),
            Self::Hat(v) => v.tick(),
        }
    }
    fn done(&self) -> bool {
        match self {
            Self::Kick(v) => v.done,
            Self::Snare(v) => v.done,
            Self::Tom(v) => v.done,
            Self::Hat(v) => v.done,
        }
    }
}

/// rev2 action queue entries — the MIDI brain wants on/off pairs, so the
/// stab score's duration-carrying events expand into timed actions.
enum Rev2Action {
    On(u8, f32),
    Off(u8),
}

pub fn render(sr: f32, bar_start: usize, bar_end: usize) -> Stems {
    let beat_samps = BEAT_SECS * sr as f64;
    let n = ((bar_end - bar_start) as f64 * 4.0 * beat_samps + 2.0 * sr as f64) as usize;
    let t0 = (bar_start * 4) as f64;
    let t1 = (bar_end * 4) as f64;

    let dscore = drum_score();
    let basses = bass_score();
    let pads = pad_score();
    let stabs = stab_score();
    let leads = lead_score();

    // expand the stab score into rev2 on/off actions, time-sorted
    let mut rev_actions: Vec<(f64, Rev2Action)> = Vec::new();
    for e in stabs.iter() {
        for i in 0..e.n {
            rev_actions.push((e.t, Rev2Action::On(e.midis[i], e.vel)));
            rev_actions.push((e.t + e.dur, Rev2Action::Off(e.midis[i])));
        }
    }
    rev_actions.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());

    let mut drum_voices: Vec<TanzVoice> = Vec::new();
    let mut pad_voices: Vec<Jupiter> = Vec::new();
    let mut lead_voices: Vec<Matriarch> = Vec::new();

    // the 303 — one persistent voice, arranged per-note
    let mut tb = Tb303::new(sr);
    tb.resonance = 0.25;   // LOW — sub-weight, not squelch. omar's bass is felt first.
    tb.env_mod = 0.45;
    tb.base_decay_ms = 300.0;
    tb.use_square = false; // saw — rounder through the low filter
    let mut tb_cutoff_current = 350.0f32;
    let mut tb_release_at: f64 = -1.0;

    // the rev2 — one sustained brain for all stabs
    let mut rev = Rev2::new(sr);
    rev.base_cutoff = 2100.0; // stabs speak bright against the dark pads
    rev.params.resonance = 0.35;
    rev.params.fenv_amount = 0.5;

    let mut drum_cursors = (0usize, 0usize, 0usize, 0usize); // kick snare hat tom
    let (mut bi, mut pi, mut li, mut ri) = (0usize, 0usize, 0usize, 0usize);

    let (mut drums_buf, mut bass_buf, mut pads_buf, mut lead_buf) =
        (vec![[0.0f32; 2]; n], vec![[0.0f32; 2]; n], vec![[0.0f32; 2]; n], vec![[0.0f32; 2]; n]);

    for s in 0..n {
        let t = t0 + s as f64 / beat_samps;

        // ---- drums: spawn tanzmaus voices ----
        macro_rules! spawn_drums {
            ($list:expr, $cursor:expr, $kind:tt) => {
                while $cursor < $list.len() && $list[$cursor].t < t + 0.0001 {
                    let e = &$list[$cursor];
                    if e.t >= t0 && e.t < t1 {
                        drum_voices.push(make_tanz(sr, e, TanzKind::$kind));
                    }
                    $cursor += 1;
                }
            };
        }
        spawn_drums!(dscore.kicks, drum_cursors.0, Kick);
        spawn_drums!(dscore.snares, drum_cursors.1, Snare);
        spawn_drums!(dscore.hats, drum_cursors.2, Hat);
        spawn_drums!(dscore.toms, drum_cursors.3, Tom);

        // ---- bass: sequence the 303 ----
        while bi < basses.len() && basses[bi].t < t + 0.0001 {
            let e = &basses[bi];
            if e.t >= t0 && e.t < t1 {
                tb.note(midicps(e.midi), e.legato, e.accent);
                // the gate: release at note end UNLESS the next event legato-ties
                // into it — ties are how a 303 sustains across steps.
                let next = basses.get(bi + 1);
                let tied = next.map_or(false, |nx| nx.legato && nx.t <= e.t + e.dur + 0.02);
                tb_release_at = if tied { -1.0 } else { e.t + e.dur };
            }
            bi += 1;
        }
        if tb_release_at >= 0.0 && t >= tb_release_at {
            tb.release();
            tb_release_at = -1.0;
        }
        // filter automation — the per-note cutoff is a TARGET; the filter
        // walks there slowly, the way a hand moves a knob, not a step jumper.
        let target_cut = basses.get(bi.saturating_sub(1)).map_or(350.0, |e| e.cutoff);
        tb_cutoff_current += (target_cut - tb_cutoff_current) * 0.0002;
        tb.cutoff = tb_cutoff_current.min(sr * 0.45);

        // ---- pads: jupiter triggers ----
        while pi < pads.len() && pads[pi].t < t + 0.0001 {
            let e = &pads[pi];
            if e.t >= t0 && e.t < t1 {
                for i in 0..e.n {
                    let attack = e.attack;
                    let release = 1.2f32;
                    let sustain = (e.dur as f32 - attack - release).max(0.05);
                    let mut v = Jupiter::new(sr, midicps(e.midis[i] as f32), sustain, attack, release,
                        e.cutoff.min(sr * 0.45), 0.25, 900.0, 1.8, 0.006, 0.8);
                    pad_voices.push(v);
                }
            }
            pi += 1;
        }

        // ---- stabs: rev2 action queue ----
        while ri < rev_actions.len() && rev_actions[ri].0 < t + 0.0001 {
            let (at, _) = &rev_actions[ri];
            if *at >= t0 && *at < t1 {
                match &rev_actions[ri].1 {
                    Rev2Action::On(note, vel) => rev.note_on(*note, *vel),
                    Rev2Action::Off(note) => rev.note_off(*note),
                }
            }
            ri += 1;
        }

        // ---- lead: matriarch triggers ----
        while li < leads.len() && leads[li].t < t + 0.0001 {
            let e = &leads[li];
            if e.t >= t0 && e.t < t1 {
                let attack = 0.08f32;
                let release = 0.9f32;
                let sustain = (e.dur as f32 - attack - release).max(0.05);
                lead_voices.push(Matriarch::new(sr, midicps(e.midi), e.amp, sustain,
                    0.4, attack, release, 0.35, 0.004, 1800.0f32.min(sr * 0.45)));
            }
            li += 1;
        }

        // ---- tick everything ----
        let mut d = [0.0f32; 2];
        for v in drum_voices.iter_mut() { let o = v.tick(); d[0] += o[0]; d[1] += o[1]; }
        drums_buf[s] = d;
        drum_voices.retain(|v| !v.done());

        // the 303 never stops ticking — its gate IS the silence
        // gain-staged against the measured render: raw 303 output through the
        // low filter sat 25dB under the drums. x8 brings the stem to parity —
        // the mastering chain compresses from there.
        let b = tb.tick() * 4.0;
        bass_buf[s] = [b, b];

        let mut p = [0.0f32; 2];
        // bus-scaled: unison stacks sum past full scale otherwise (measured
        // peak 1.559 with clipping on the first print)
        for v in pad_voices.iter_mut() { let o = v.tick(); p[0] += o[0] * 0.26; p[1] += o[1] * 0.26; }
        pads_buf[s] = p;
        pad_voices.retain(|v| !v.done);

        let mut l = [0.0f32; 2];
        let rv = rev.tick() * 2.0;
        let rp = pan2(rv, -0.15);
        l[0] += rp[0]; l[1] += rp[1];
        for v in lead_voices.iter_mut() { let o = v.tick(); l[0] += o[0] * 2.5; l[1] += o[1] * 2.5; }
        lead_buf[s] = l;
        lead_voices.retain(|v| !v.done);
    }

    // ---- drum-bus entrance filter: bars 0-8 open dark->full ----
    // the second half of the first-hit fix: the intro drums enter through a
    // closing-then-opening filter, the genre's universal groove-entry move.
    // applied BEFORE the sp1200 so the sweep itself takes the machine grit.
    {
        let mut lp = crate::utility::Biquad::new_kind(0, 900.0, 0.72, 0.0, sr);
        let mut lp2 = crate::utility::Biquad::new_kind(0, 900.0, 0.72, 0.0, sr);
        let open_end = 8.0 * 4.0; // beats
        for (i, f) in drums_buf.iter_mut().enumerate() {
            let tbeats = t0 + i as f64 / beat_samps;
            if tbeats < open_end {
                // exponential opening 900hz -> 14k over the 8 bars
                let frac = (tbeats / open_end).clamp(0.0, 1.0);
                let fc = 900.0 * (14_000.0f64 / 900.0).powf(frac);
                let fc32 = (fc as f32).min(sr * 0.45);
                lp.set_freq(fc32);
                lp2.set_freq(fc32);
                f[0] = lp.tick(f[0]);
                f[1] = lp2.tick(f[1]);
            }
        }
    }

    // ---- drum bus: the sp1200 chain FIRST, then the plate ----
    // omar tracks the drums through the machine; the studio polish is after.
    // drive moderate — the grit should ride on the hats and snare shells,
    // not flatten the kick's body. mix full: this is the sound, not a flavor.
    {
        let mut sp = Sp1200::new(sr);
        sp.set_drive(1.7);
        sp.set_mix(1.0);
        sp.set_ssm(14_000.0f32.min(sr * 0.45), 0.0);
        for f in drums_buf.iter_mut() {
            let o = sp.tick(f[0], f[1]);
            f[0] = o[0];
            f[1] = o[1];
        }
    }

    // ---- drum-bus plate send (the sterility fix, as in render.rs) ----
    {
        let mut plate = EmtPlate::new(sr);
        plate.set_decay(1.0);
        plate.pre_delay_ms = 36.0;
        let mut send_hp = Hpf::new(sr, 420.0);
        let wet = 0.10f32;
        for f in drums_buf.iter_mut() {
            let mono_send = send_hp.tick((f[0] + f[1]) * 0.5);
            let (wl, wr) = plate.tick(mono_send);
            f[0] += wl * wet;
            f[1] += wr * wet;
        }
    }

    // ---- drum-bus staging limiter (same rationale as render.rs) ----
    {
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
                rel * g + (1.0 - rel) * 1.0
            };
            f[0] *= g;
            f[1] *= g;
        }
    }

    Stems { drums: drums_buf, bass: bass_buf, pads: pads_buf, lead: lead_buf }
}

enum TanzKind { Kick, Snare, Tom, Hat }

fn make_tanz(sr: f32, e: &DrumEvt, kind: TanzKind) -> TanzVoice {
    match kind {
        // kick tuning: 56hz body — the deep house thud sits below the bassline's
        // fundamental region so they interleave instead of colliding. click
        // moderate — the sp1200 grit adds the top end, the synthesis stays round.
        TanzKind::Kick => TanzVoice::Kick(TanzKick::new(sr, 56.0, e.amp, 0.5, 0.35, 1.4)),
        // snare: shells at the classic analog positions, snap moderate — through
        // the 1200 the noise band gains the crunch that reads as "clap-ish"
        TanzKind::Snare => TanzVoice::Snare(TanzSnare::new(sr, e.amp, 0.22, 180.0, 330.0, 0.55)),
        TanzKind::Tom => TanzVoice::Tom(TanzTom::new(sr, e.fq.max(60.0), e.amp, 0.35)),
        // hats: closed short, open handled inside the machine (decay x4)
        TanzKind::Hat => TanzVoice::Hat(TanzHat::new(sr, e.amp, 0.045, e.open, e.pan)),
    }
}
