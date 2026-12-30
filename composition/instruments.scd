
// ============ INSTRUMENT LIBRARY — synthdef emulations ============
// Juno-60: single DCO + sub + THE chorus.
SynthDef(\juno, { |out=0, freq=110, amp=0.3, voice=1, sustain=1.0, resonance=0.3,
                    attack=0.05, release=0.4, detune=0.003, chorusmix=0.55,
                    cutoff=2400, fenvamt=0, fenvdec=0.2, lfoamt=0, lforate=0.1|
    var osc, sub, sig, env, chl, chr, fenv, lfo, fc;
    env = EnvGen.kr(Env.linen(attack, sustain, release), 1, amp * voice, 0, 1, doneAction: 2);
    osc = SawDPW.ar(freq) + SawDPW.ar(freq * (1 + detune)) * 0.7;
    sub = Pulse.ar(freq * 0.5, 0.5) * 0.4;
    fenv = EnvGen.kr(Env.perc(0.002, fenvdec), 1, 0, 1, doneAction: 0);
    lfo = SinOsc.kr(lforate).range(1 - lfoamt, 1 + lfoamt);
    fc = (cutoff + (fenv * fenvamt)) * lfo;
    fc = fc.clip(80, 12000);
    sig = RLPF.ar(osc + sub, fc, 1 - resonance * 0.7);
    chl = DelayC.ar(sig, 0.03, SinOsc.kr(0.5, 0).range(0.008, 0.016));
    chr = DelayC.ar(sig, 0.03, SinOsc.kr(0.5, pi).range(0.008, 0.016));
    sig = [XFade2.ar(sig, chl, chorusmix * 2 - 1), XFade2.ar(sig, chr, chorusmix * 2 - 1)];
    Out.ar(out, sig * env * 0.5);
}).add;

// Waldorf Pulse+: 3-osc mono, aggressive resonant filter
SynthDef(\pulseplus, { |out=0, freq=55, amp=0.4, sustain=0.085, resonance=0.5,
                        attack=0.002, release=0.08, slideup=1.0, slidedur=0.06|
    var osc, sig, env, fenv, fq;
    env = EnvGen.kr(Env.linen(attack, sustain, release), 1, amp, 0, 1, doneAction: 2);
    fenv = EnvGen.kr(Env.perc(attack, sustain * 2 + 0.06)) * 0.6;
    fq = freq * XLine.kr(slideup, 1.0, slidedur);
    osc = SawDPW.ar(fq) + SawDPW.ar(fq * 0.5) * 0.8 + Pulse.ar(fq, 0.35) * 0.6;
    sig = MoogFF.ar(osc, 900 * (1 + fenv * 3), resonance * 3.8);
    sig = (sig * 1.6).tanh;
    Out.ar(out, sig!2 * env * 0.5);
}).add;

// Jomox Xbase kick: resonant ping + click
// sub-weight kick: fast pitch drop -> stable fundamental with long exponential tail.
// energy must live at the fundamental, not in the sweep or the click.
SynthDef(\xbasekick, { |out=0, freq=52, amp=0.9, decay=0.42, click=0.22, snap=0.5|
    var body, knock, clk, sig, env, penv, pitch, kenv;
    env = EnvGen.kr(Env.perc(0.001, decay, curve: -2), 1, amp, 0, 1, doneAction: 2);
    penv = EnvGen.kr(Env.perc(0.0005, 0.016, curve: -6)) * snap * 5;
    pitch = freq * (1 + penv);
    body = SinOsc.ar(pitch);
    // octave-up knock: the harmonic that makes the sub audible on small speakers
    kenv = EnvGen.kr(Env.perc(0.001, decay * 0.5, curve: -3));
    knock = SinOsc.ar(pitch * 2) * kenv * 0.95 + SinOsc.ar(pitch * 3) * kenv * 0.42;
    clk = HPF.ar(WhiteNoise.ar, 3000) * EnvGen.kr(Env.perc(0.0005, 0.004)) * click;
    // knock crushed hard — its harmonics ARE the boom on small speakers
    sig = (body * 1.2 + (knock * 3.0).tanh * 1.15 + clk * 0.5);
    Out.ar(out, sig!2 * env);
}).add;

// Jomox snare: metal ringz + body. fq~190 from pattern.
SynthDef(\xsnare, { |out=0, fq=190, amp=0.6, sustain=0.19, metal=0.5|
    var body, noise, sig, env;
    env = EnvGen.kr(Env.perc(0.001, sustain), 1, amp, 0, 1, doneAction: 2);
    body = SinOsc.ar(fq) * EnvGen.kr(Env.perc(0.001, 0.12));
    noise = BPF.ar(WhiteNoise.ar, 1900, 0.6) * 0.65
          + Ringz.ar(WhiteNoise.ar, [fq * 2.1, fq * 3.3, fq * 4.7], 0.02).sum * metal * 0.4;
    sig = (body + noise) * 1.25;
    sig = sig.softclip * 1.1;
    Out.ar(out, sig!2 * env);
}).add;

// Jomox hat: metallic square cluster. fq = multiplier ~1.0.
SynthDef(\xhat, { |out=0, fq=1.0, amp=0.25, sustain=0.04, metal=0.7, pan=0|
    var sig, env;
    var base = 8000 * fq;
    env = EnvGen.kr(Env.perc(0.0005, sustain), 1, amp, 0, 1, doneAction: 2);
    sig = Mix.fill(6, { |i| Pulse.ar((base * 0.7 * (i + 1) * 1.02).min(18000), 0.5) }) / 6;
    sig = BPF.ar(sig, base.min(19000), 0.4) * 2 + HPF.ar(sig, 4000) * 0.5;
    sig = sig + BPF.ar(WhiteNoise.ar, 9000, 0.8) * (1 - metal) * 0.5;
    Out.ar(out, Pan2.ar(sig, pan, env * 0.7));
}).add;

// MBase01: deep sub kick — sine + sub ghost
SynthDef(\mbase, { |out=0, freq=45, amp=0.9, decay=0.45, attackv=0.5|
    var body, sig, env, penv;
    env = EnvGen.kr(Env.perc(0.001, decay), 1, amp, 0, 1, doneAction: 2);
    penv = EnvGen.kr(Env.perc(0.001, 0.09)) * attackv;
    body = SinOsc.ar(freq * (1 + penv * 8));
    body = body + SinOsc.ar(freq * 0.5 * (1 + penv * 4)) * 0.35;
    sig = (body * 1.9).tanh;
    Out.ar(out, sig!2 * env);
}).add;

// Matriarch: 4-osc paraphonic + ladder + stereo delay
SynthDef(\matriarch, { |out=0, freq=110, amp=0.3, sustain=0.35, resonance=0.35,
                       attack=0.01, release=0.5, delaymix=0.25, detune=0.008|
    var sig, env, dl, dr;
    env = EnvGen.kr(Env.linen(attack, sustain, release), 1, amp, 0, 1, doneAction: 2);
    sig = SawDPW.ar(freq) + SawDPW.ar(freq * (1 + detune))
        + SawDPW.ar(freq * 0.5) * 0.6 + SawDPW.ar(freq * 2.003) * 0.25;
    sig = RLPF.ar(sig / 4, 1800, 1 - resonance * 0.6) * 4;
    dl = CombC.ar(sig, 0.5, 0.321, 1.2);
    dr = CombC.ar(sig, 0.5, 0.429, 1.2);
    Out.ar(out, [sig * (1 - delaymix) + dl * delaymix,
                 sig * (1 - delaymix) + dr * delaymix] * env * 0.55);
}).add;

// perc blip — metallic ping texture
SynthDef(\apxperc, { |out=0, fq=800, amp=0.3, sustain=0.05, pan=0|
    var sig, env;
    env = EnvGen.kr(Env.perc(0.001, sustain), 1, amp, 0, 1, doneAction: 2);
    sig = Ringz.ar(WhiteNoise.ar, fq.min(18000), 0.02) * 2
        + SinOsc.ar(fq.min(18000)) * EnvGen.kr(Env.perc(0.001, sustain * 0.5)) * 0.5;
    Out.ar(out, Pan2.ar(sig, pan, env));
}).add;

// RDJ bell: naive music-box voice — sine + partials, long decay, wistful
SynthDef(\bell, { |out=0, freq=880, amp=0.2, sustain=1.6, pan=0, bright=0.4|
    var sig, env, partials;
    env = EnvGen.kr(Env.perc(0.002, sustain, 1, -6), 1, amp, 0, 1, doneAction: 2);
    partials = SinOsc.ar(freq) * 1.0
             + SinOsc.ar(freq * 2.01) * 0.4 * bright
             + SinOsc.ar(freq * 3.02) * 0.18 * bright
             + SinOsc.ar(freq * 4.7) * 0.07 * bright;
    sig = partials * 0.5;
    sig = Pan2.ar(sig, pan);
    Out.ar(out, sig * env);
}).add;

SynthDef(\brk, { |out=0, buf=0, rate=1, amp=0.5, pan=0, decay=10|
	var sig = PlayBuf.ar(1, buf, rate * BufRateScale.kr(buf), doneAction: 2);
	var env = EnvGen.ar(Env.linen(0.001, 0, decay, 1, -6));
	sig = sig * env;
	sig = HPF.ar(sig, 40);
	sig = sig + (sig * 3).softclip * 0.15;
	Out.ar(out, Pan2.ar(sig * amp, pan));
}).add;

SynthDef(\brkrev, { |out=0, buf=0, rate=1, amp=0.5, pan=0|
	var sig = PlayBuf.ar(1, buf, rate * BufRateScale.kr(buf) * -1, startPos: BufFrames.kr(buf) - 1, doneAction: 2);
	sig = HPF.ar(sig, 40);
	Out.ar(out, Pan2.ar(sig * amp, pan));
}).add;
