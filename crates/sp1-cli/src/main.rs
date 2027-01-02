// sp1post — stem post-production CLI. Orchestration identical to the original
// single-file chain; all DSP now lives in sp1-dsp.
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
use sp1_dsp::effects::comp::compress_chain as cc;
use sp1_dsp::utility::Biquad;

fn main() {
    let secs: f32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(17.142857);
    let target = (secs * SR as f32) as usize;
    // onset trim only applies to single-file (non-chunked) input; chunked mode
    // onsets per section below. provably output-identical: `start` is unread
    // when chunked, so skip the read rather than requiring files that go unused.
    let chunked_input = std::path::Path::new("/tmp/sp1stem1_0.wav").exists();
    let start = if chunked_input {
        0
    } else {
        // key off the EARLIEST content across all stems, not the drum stem alone —
        // texture-first arrangements open with pads long before the first drum,
        // and a drums-only trim ate the opening off every stem (the silent-v8 bug)
        let mut onset = usize::MAX;
        for i in 1..=4usize {
            let stem = read_f32_wav(&format!("/tmp/sp1stem{}.wav", i));
            let o = stem.iter().position(|f| f[0].abs() > 0.01 || f[1].abs() > 0.01).unwrap_or(usize::MAX);
            onset = onset.min(o);
        }
        if onset == usize::MAX { onset = 0; }
        eprintln!("unified onset {:.4}s", onset as f32 / SR as f32);
        // trim only when there's real leading silence to remove — a slow swell
        // crosses the detection threshold late, and subtracting padding from
        // THAT would eat the entrance itself
        if onset < SR {
            0
        } else {
            onset.saturating_sub((0.3 * SR as f32) as usize)
        }
    };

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
        // compressor warm-up pre-roll: the chain's long-release compressors bed
        // their gain reduction over the first bars of program. the track's first
        // hit otherwise meets a zero-state detector and passes measurably hotter
        // than every later hit (verified: first kick pinned at 1.0 vs 0.7-0.8
        // for the rest — the ear catches it immediately). duplicate the opening
        // bars ahead of the print, then drop them after processing — hit one is
        // treated like a mid-groove hit. chunked mode is unaffected: sections
        // there already carry their own tails.
        let preroll = if chunked {
            0usize
        } else {
            let unit = (4.0 * SR as f32) as usize;
            if seg.len() > unit + SR {
                let mut warm: Vec<[f32; 2]> = Vec::with_capacity(unit * 2 + seg.len());
                for _ in 0..2 { warm.extend_from_slice(&seg[..unit]); }
                warm.extend_from_slice(&seg);
                seg = warm;
                unit * 2
            } else { 0 }
        };
        if wets[i - 1] > 0.0 {
            seg = boilerroom_stereo(&seg, wets[i - 1]);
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

        // ---- machine-shop rack per stem ----
        match i {
            1 => { crushdepth(&mut seg, 1.5, 0.6); caliper(&mut seg); }       // drums: crushdepth + caliper tone
            2 => { lathe(&mut seg, 700.0, 0.55, 0.5, 0.09); }     // bass: resonant sweep
            3 => { shard(&mut seg, 12.0, 85.0, 0.3, 0.12); turbine(&mut seg, 0.07, 0.6, 0.45); }  // pads: crystals -> phase drift
            4 => { gearshift(&mut seg, -7.0, 0.15); anvil(&mut seg, 0.3, 0.45); pendulum(&mut seg, 0.11, 0.8); }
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
        oxide(&mut seg, td.0, td.1, td.2);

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
        let ref_lo: f32 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(68.57);
        let ref_hi: f32 = std::env::args().nth(3).and_then(|s| s.parse().ok()).unwrap_or(102.86);
        let rs = (ref_lo * SR as f32) as usize + preroll;
        let re = ((ref_hi * SR as f32) as usize).min(seg.len());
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
        let mut stemlim = Press::new(80.0, 0.95);
        stemlim.process(&mut seg);
        // silence-restoration gate on dry stems: drums/bass gaps are compositional structure.
        // threshold relative to normalized material (~0.8 peak): open -42dB, close -54dB
        if i <= 2 {
            let mut gate = Bulkhead::new(-42.0, -54.0, 90.0);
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
        if preroll > 0 { seg.drain(..preroll); }
        // print-head time padding: 300ms of ADDED silence. the onset trim can
        // only subtract what exists — renders whose content starts at sample
        // ~zero get no headroom from it, and the file opens mid-attack: the
        // device unmute transient fuses with hit one into a single hot event
        // (the user-reported "first hit comes in hot" that survived every
        // amplitude fix). padding is additive and universal.
        if !chunked {
            let pad = (0.3 * SR as f32) as usize;
            let mut padded: Vec<[f32; 2]> = vec![[0.0, 0.0]; pad];
            padded.extend_from_slice(&seg);
            seg = padded;
        }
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
    oxide(&mut mix, 1.35, 0.06, 15000.0);
    // vinyl dust — texture layer, quiet but audible in the gaps
    dust(&mut mix, 0.004);
    // master M/S: mono everything below 120Hz — club/vinyl safety, then limit
    ms_process(&mut mix, 120.0, 1.0);
    let mut lim = Press::new(50.0, 0.89);
    lim.process(&mut mix);
    // print fade-in: raised-cosine over the first 1.5s. the ear accepts an
    // entrance that arrives from silence — and after the texture-first opening,
    // this is what makes the track EMERGE rather than start. applied post-limiter
    // so no downstream stage re-inflates it.
    {
        let fade_len = (1.5 * SR as f32) as usize;
        for (i, f) in mix.iter_mut().enumerate().take(fade_len) {
            let frac = i as f32 / fade_len as f32;
            let g = 0.5 - 0.5 * (frac * core::f32::consts::PI).cos();
            f[0] *= g;
            f[1] *= g;
        }
    }
    write_s16_wav("/tmp/sp1mix.wav", &mix);
    let mpeak = mix.iter().flat_map(|f| f.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
    eprintln!("mixdown: peak {:.3} limited at 0.89 ceiling", mpeak);
}
