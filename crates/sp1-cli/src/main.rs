// sp1post — the mastering chain as an instrument. stem post-production driven
// by a track TOML: roles carry the doctrine, the reverb matrix routes by name,
// every leaf overridable. design: docs/mastering-chain-instrument.md.
//
// the detroit doctrine reproduces the legacy positional chain exactly —
// same stages, same order, same numbers — so existing prints regenerate.
mod config;

use config::{MachineStep, ReverbMachine, Track};
use sp1_dsp::SR;
use sp1_dsp::wav::{read_f32_wav, write_s16_wav};
use sp1_dsp::utility::*;
use sp1_dsp::effects::boilerroom::boilerroom_stereo;
use sp1_dsp::effects::comp::compress_chain;
use sp1_dsp::effects::press::Press;
use sp1_dsp::effects::bulkhead::Bulkhead;
use sp1_dsp::effects::oxide::oxide;
use sp1_dsp::effects::dust::dust;
use sp1_dsp::effects::crushdepth::crushdepth;
use sp1_dsp::effects::lathe::lathe;
use sp1_dsp::effects::turbine::turbine;
use sp1_dsp::effects::anvil::anvil;
use sp1_dsp::effects::pendulum::pendulum;
use sp1_dsp::effects::gearshift::gearshift;
use sp1_dsp::effects::caliper::caliper;
use sp1_dsp::effects::shard::shard;
use sp1_dsp::effects::spaces::Space;
use sp1_dsp::machines::emtplate::EmtPlate;
use sp1_dsp::machines::system700::Spring711;
use sp1_dsp::utility::Biquad;

fn usage() -> ! {
    eprintln!("usage: sp1post <track.toml>");
    eprintln!("  the config names stems, roles, and routing — see docs/mastering-chain-instrument.md");
    std::process::exit(2);
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| usage());
    let track = config::load(&path).unwrap_or_else(|e| { eprintln!("{}", e); std::process::exit(1) });
    if track.stems.is_empty() {
        eprintln!("no [[stem]] blocks in {} — the chain masters stems, not silence", path);
        std::process::exit(1);
    }
    run(&track);
}

/// a reverb bus instance, dual-mono where the machine is mono — the L/R
/// spread trick boilerroom tunes into its channels
enum ReverbBus {
    Plate(EmtPlate),
    Spaces(Space, Space),
    Spring(Spring711, Spring711),
}

impl ReverbBus {
    fn tick(&mut self, x: f32) -> (f32, f32) {
        match self {
            ReverbBus::Plate(p) => p.tick(x),
            ReverbBus::Spaces(l, r) => (l.tick(x), r.tick(x)),
            ReverbBus::Spring(l, r) => (l.tick(x), r.tick(x)),
        }
    }
}

fn apply_machines(seg: &mut [[f32; 2]], machines: &[MachineStep]) {
    for m in machines.iter() {
        match *m {
            MachineStep::Crushdepth { crush, mix } => crushdepth(seg, crush, mix),
            MachineStep::Caliper {} => caliper(seg),
            MachineStep::Lathe { basecut, res, depth, lfohz } => lathe(seg, basecut, res, depth, lfohz),
            MachineStep::Shard { semitones, grain_ms, feedback, mix } => shard(seg, semitones, grain_ms, feedback, mix),
            MachineStep::Turbine { rate, depth, mix } => turbine(seg, rate, depth, mix),
            MachineStep::Gearshift { semitones, mix } => gearshift(seg, semitones, mix),
            MachineStep::Anvil { mix, feedback } => anvil(seg, mix, feedback),
            MachineStep::Pendulum { rate, depth } => pendulum(seg, rate, depth),
        }
    }
}

fn run(track: &Track) {
    let stems: Vec<config::ResolvedStem> = match track.stems.iter().map(|s| s.resolve()).collect::<Result<Vec<_>, _>>() {
        Ok(v) => v,
        Err(e) => { eprintln!("{}", e); std::process::exit(1); }
    };

    // processing order: the key stem first, everything else in config order.
    // per-stem processing is independent until mixdown and summation is
    // order-free, so this changes nothing sonically — it only guarantees the
    // sidechain key exists before any ducking stem needs it, regardless of
    // how the config orders its [[stem]] blocks.
    let mut order: Vec<usize> = (0..stems.len()).collect();
    if let Some(ki) = stems.iter().position(|s| s.name == track.sidechain.key_stem) {
        order.retain(|&i| i != ki);
        order.insert(0, ki);
    } else if stems.iter().any(|s| s.duck_depth > 0.0) {
        eprintln!("sidechain key stem '{}' not among the stems — nothing will duck",
            track.sidechain.key_stem);
    }

    // ---- chunked input detection: sibling files named {base}_{ci}.wav ----
    let first_base = stems[0].file.trim_end_matches(".wav");
    let chunked = std::path::Path::new(&format!("{}_0.wav", first_base)).exists();
    let sections = track.sections.clone().unwrap_or_default();
    let frames_per_bar = 4.0 * 60.0 / sections.tempo * SR as f32;
    let mut cum = 0.0f64;
    let mut seclens: Vec<usize> = Vec::new();
    for &nb in sections.bars.iter() {
        let prev = cum;
        cum += nb as f64 * frames_per_bar as f64;
        seclens.push((cum.round() - prev.round()) as usize);
    }

    // per-chunk onset offsets from the FIRST stem — the legacy assumption:
    // its hits land on section downbeats
    let nsec = sections.bars.len();
    let mut chunk_offsets: Vec<usize> = vec![0; nsec];
    if chunked {
        for ci in 0..nsec {
            let p = format!("{}_{}.wav", first_base, ci);
            if std::path::Path::new(&p).exists() {
                let ch = read_f32_wav(&p);
                chunk_offsets[ci] = ch.iter().position(|f| f[0].abs() > 0.01 || f[1].abs() > 0.01)
                    .unwrap_or(0).saturating_sub(24);
                eprintln!("chunk{} onset at {:.2}s", ci, chunk_offsets[ci] as f32 / SR as f32);
            }
        }
    }

    // ---- unified onset trim: earliest content across ALL stems, and only ----
    // when real leading silence exists — texture-first arrangements break
    // drums-keyed trimming (the silent-v8 bug), and slow swells cross the
    // threshold late so subtracting padding would eat the entrance itself
    let start = if chunked {
        0
    } else {
        let mut onset = usize::MAX;
        for s in stems.iter() {
            let stem = read_f32_wav(&s.file);
            let o = stem.iter().position(|f| f[0].abs() > 0.01 || f[1].abs() > 0.01).unwrap_or(usize::MAX);
            onset = onset.min(o);
        }
        if onset == usize::MAX { onset = 0; }
        eprintln!("unified onset {:.4}s", onset as f32 / SR as f32);
        if onset < SR { 0 } else { onset.saturating_sub((0.3 * SR as f32) as usize) }
    };

    let target = track.print.length_seconds
        .map(|secs| (secs * SR as f32) as usize);

    // ---- per-stem processing ----------------------------------------------
    // segs/names are indexed in CONFIG order regardless of processing order,
    // so the mixdown and send matrix read naturally.
    let mut segs: Vec<Option<Vec<[f32; 2]>>> = (0..stems.len()).map(|_| None).collect();
    let mut key_env: Vec<f32> = Vec::new();

    for &si in order.iter() {
        let s = &stems[si];
        let base = s.file.trim_end_matches(".wav");
        let d = if chunked && std::path::Path::new(&format!("{}_0.wav", base)).exists() {
            let mut all: Vec<[f32; 2]> = Vec::new();
            let mut tails: Vec<(usize, Vec<[f32; 2]>)> = Vec::new();
            for ci in 0..nsec {
                let p = format!("{}_{}.wav", base, ci);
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
                for (k, s2) in tail.iter().enumerate() {
                    let idx = seam + k;
                    if idx < all.len() {
                        all[idx][0] += s2[0];
                        all[idx][1] += s2[1];
                    }
                }
                flowed += tail.len();
            }
            eprintln!("{}: {} tail frames flowed across seams", s.name, flowed);
            all
        } else {
            read_f32_wav(&s.file)
        };
        let eff_start = if chunked { 0 } else { start };
        let eff_target = if chunked { d.len() } else { target.unwrap_or(d.len().saturating_sub(eff_start)) };
        let mut seg: Vec<[f32; 2]> = d.iter().skip(eff_start).take(eff_target).cloned().collect();
        if seg.len() < eff_target {
            eprintln!("{}: short {}s — padding with silence; a missing stem is a wrong print, not a shorter one",
                s.name, seg.len() / SR);
            while seg.len() < eff_target { seg.push([0.0, 0.0]); }
        }

        // compressor warm-up pre-roll: duplicate the opening bars ahead of the
        // print so long-release compressors bed their gain reduction before
        // hit one — the first transient otherwise passes measurably hotter
        // than every later hit. dropped after processing.
        let preroll = if chunked || !track.print.warmup_preroll {
            0usize
        } else {
            let unit = (4.0 * SR as f32) as usize;
            if seg.len() > unit + SR {
                let mut warmbuf: Vec<[f32; 2]> = Vec::with_capacity(unit * 2 + seg.len());
                for _ in 0..2 { warmbuf.extend_from_slice(&seg[..unit]); }
                warmbuf.extend_from_slice(&seg);
                seg = warmbuf;
                unit * 2
            } else { 0 }
        };

        // inline wet — the legacy doctrine: the machine mix REPLACES stem
        // content. distinct from matrix sends, which feed a shared bus.
        if s.wet > 0.0 {
            seg = boilerroom_stereo(&seg, s.wet);
        }

        eq_chain(&mut seg, &s.eq);
        warm(&mut seg, s.warmth);
        apply_machines(&mut seg, &s.machines);
        oxide(&mut seg, s.tape.0, s.tape.1, s.tape.2);
        ms_process(&mut seg, s.ms.0, s.ms.1);
        compress_chain(&mut seg, &s.compressors);

        // normalize against the reference window — the densest section sits at
        // target, sparse sections keep their natural dynamic drop. the pre-roll
        // shifts every absolute position, so the window shifts with it.
        let (ref_lo, ref_hi) = track.normalize.window_seconds();
        let rs = (ref_lo * SR as f32) as usize + preroll;
        let re = ((ref_hi * SR as f32) as usize).min(seg.len());
        let refpeak = if re > rs {
            seg[rs..re].iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()))
        } else {
            seg.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()))
        };
        if refpeak > 0.0 {
            let g = track.normalize.target_peak / refpeak;
            for f in seg.iter_mut() { f[0] *= g; f[1] *= g; }
        }

        // per-stem safety limiter — catches sparse-hit overshoots without
        // touching dynamics
        let mut stemlim = Press::new(80.0, s.stem_limiter_ceiling);
        stemlim.process(&mut seg);

        // silence-restoration gate on dry stems: gaps are compositional structure
        if let Some((open, close, hold)) = s.gate {
            let mut gate = Bulkhead::new(open, close, hold);
            gate.process(&mut seg);
        }

        // sidechain key extraction: the kick band only, so snare/hats don't
        // trigger ducking. extracted from the fully-processed stem in pre-drain
        // time — the ducking below indexes this same time base, exactly as the
        // legacy chain aligned them.
        if s.name == track.sidechain.key_stem {
            let mut lp = Biquad::new_kind(0, track.sidechain.key_lowpass_hz, 0.707, 0.0, SR as f32);
            key_env = seg.iter().map(|f| {
                let mono = (f[0] + f[1]) * 0.5;
                lp.tick(mono).abs()
            }).collect();
        }

        // ducking: applied HERE, pre-drain — both key and ducked signal are in
        // pre-drain time at this point and align exactly. the key stem is
        // processed first by construction, so the envelope always exists.
        if s.duck_depth > 0.0 && !key_env.is_empty() {
            let rel = (-1.0f32 / (track.sidechain.release_ms * 0.001 * SR as f32)).exp();
            let mut env = 0.0f32;
            for (n, f) in seg.iter_mut().enumerate() {
                let d = key_env.get(n).copied().unwrap_or(0.0);
                env = if d > env { d } else { rel * env + (1.0 - rel) * d };
                let g = 1.0 - s.duck_depth * (env / 0.75).min(1.0);
                f[0] *= g; f[1] *= g;
            }
        }

        let rms = (seg.iter().flat_map(|f| f.iter()).map(|&x| x * x).sum::<f32>()
            / (seg.len() * 2) as f32).sqrt();
        let postpeak = seg.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
        eprintln!("{}: post-peak {:.2} rms {:.3} wet {}", s.name, postpeak, rms, s.wet);

        if preroll > 0 { seg.drain(..preroll); }

        // print-head time padding: ADDED silence. the device unmute transient
        // must fire into silence, never fuse with the first onset.
        if !chunked && track.print.head_pad_seconds > 0.0 {
            let pad = (track.print.head_pad_seconds * SR as f32) as usize;
            let mut padded: Vec<[f32; 2]> = vec![[0.0, 0.0]; pad];
            padded.extend_from_slice(&seg);
            seg = padded;
        }

        if track.print.write_stems {
            let out = track.print.stem_path_pattern.replace("{name}", &s.name);
            write_s16_wav(&out, &seg);
        }
        segs[si] = Some(seg);
    }

    let segs: Vec<Vec<[f32; 2]>> = segs.into_iter().map(|o| o.unwrap_or_default()).collect();

    // ---- reverb matrix: sends tap the printed stems, returns join the bus --
    // v1 scope note: buses render across the mixdown length — tails truncate
    // at print end, same as the stems themselves.
    let n = segs.iter().map(|s| s.len()).min().unwrap_or(0);
    let mut verb_mix: Vec<[f32; 2]> = vec![[0.0, 0.0]; n];
    for (busname, rcfg) in track.reverbs.iter() {
        let mut feed: Vec<f32> = vec![0.0; n];
        let mut any = false;
        for (si, s) in stems.iter().enumerate() {
            if let Some(&level) = s.sends.get(busname) {
                if level > 0.0 && si < segs.len() {
                    any = true;
                    let mut hp = Biquad::new_kind(1, rcfg.send_highpass_hz.max(20.0), 0.707, 0.0, SR as f32);
                    let mut lp = Biquad::new_kind(0, rcfg.send_lowpass_hz.min(SR as f32 * 0.45), 0.707, 0.0, SR as f32);
                    for j in 0..n.min(segs[si].len()) {
                        let mono = (segs[si][j][0] + segs[si][j][1]) * 0.5 * level;
                        feed[j] += hp.tick(lp.tick(mono));
                    }
                }
            }
        }
        if !any { continue; }

        if rcfg.machine == ReverbMachine::Boilerroom {
            // stereo-native machine: run the whole buffer offline, full wet,
            // scale by return level
            let wetfeed: Vec<[f32; 2]> = feed.iter().map(|&x| [x, x]).collect();
            let out = boilerroom_stereo(&wetfeed, 1.0);
            for j in 0..n {
                verb_mix[j][0] += out[j][0] * rcfg.return_level;
                verb_mix[j][1] += out[j][1] * rcfg.return_level;
            }
        } else {
            let mut bus = match rcfg.machine {
                ReverbMachine::EmtPlate => {
                    let mut p = EmtPlate::new(SR as f32);
                    p.set_decay(rcfg.decay_seconds);
                    p.pre_delay_ms = rcfg.predelay_ms;
                    ReverbBus::Plate(p)
                }
                ReverbMachine::Spaces => ReverbBus::Spaces(
                    Space::new(SR as f32, rcfg.rt60), Space::new(SR as f32, rcfg.rt60)),
                ReverbMachine::Spring => ReverbBus::Spring(
                    Spring711::new(SR as f32), Spring711::new(SR as f32)),
                ReverbMachine::Boilerroom => unreachable!(),
            };
            for j in 0..n {
                let (wl, wr) = bus.tick(feed[j]);
                verb_mix[j][0] += wl * rcfg.return_level;
                verb_mix[j][1] += wr * rcfg.return_level;
            }
        }
        eprintln!("reverb '{}': return {:.2}", busname, rcfg.return_level);
    }

    // ---- stereo mixdown through the brickwall — the master output stage ----
    let mut mix: Vec<[f32; 2]> = vec![[0.0, 0.0]; n];
    for s in segs.iter() {
        for j in 0..n.min(s.len()) {
            mix[j][0] += s[j][0]; mix[j][1] += s[j][1];
        }
    }
    for j in 0..n {
        mix[j][0] += verb_mix[j][0]; mix[j][1] += verb_mix[j][1];
    }
    for f in mix.iter_mut() { f[0] *= track.print.headroom; f[1] *= track.print.headroom; }
    // master tape glue — light drive, ties the bus together
    oxide(&mut mix, track.print.master_tape.0, track.print.master_tape.1, track.print.master_tape.2);
    // vinyl dust — texture layer, quiet but audible in the gaps
    if track.print.dust > 0.0 { dust(&mut mix, track.print.dust); }
    // master M/S: mono below the configured floor, then limit
    ms_process(&mut mix, track.print.mono_below_hz, 1.0);
    let mut lim = Press::new(track.print.limiter_lookahead_ms, track.print.limiter_ceiling);
    lim.process(&mut mix);
    // print fade-in: raised-cosine, post-limiter so nothing reinflates it —
    // the track EMERGES rather than starts
    if track.print.fade_in_seconds > 0.0 {
        let fade_len = (track.print.fade_in_seconds * SR as f32) as usize;
        for (i, f) in mix.iter_mut().enumerate().take(fade_len) {
            let frac = i as f32 / fade_len as f32;
            let g = 0.5 - 0.5 * (frac * core::f32::consts::PI).cos();
            f[0] *= g;
            f[1] *= g;
        }
    }
    write_s16_wav(&track.print.mixdown_path, &mix);
    let mpeak = mix.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
    let names: Vec<&str> = stems.iter().map(|s| s.name.as_str()).collect();
    eprintln!("mixdown: peak {:.3} limited at {:.2} ceiling — {} stems: {}",
        mpeak, track.print.limiter_ceiling, names.len(), names.join(", "));
}
