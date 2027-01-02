# The Machine Shop — reference spec

Every machine in sp1-dsp, what it models, what it does to sound, and where it's
used. Organized by function. Sources of truth: each machine's own doc header
in `crates/sp1-dsp/src/{machines,effects,instruments,frontend}/`.

---

## 1. Sound sources — instruments (`instruments/`)

Drum/percussion voices and synths. Two paradigms:

- **score-paradigm** (construction IS the trigger): you instantiate the voice
  with its full envelope and it plays itself out — juno, jupiter, matriarch,
  bell, apxperc, brk, mbase, xdrum family
- **MIDI-brain** (persistent voices, note_on/note_off): rev2. And **tb303**,
  which is a sustained monophonic voice driven by `note()`/`release()` calls

### Synths

| machine | models | character / use |
|---|---|---|
| **juno** | Roland Juno-60 | DCO pair + sub through resonant lowpass, then THE chorus. The pad/stab voice of cavazos112 — warm, instant house chords |
| **jupiter** | Roland Jupiter (JP-8) | dual-VCO unison stack, width from DETUNE not chorus, brighter cleaner IR3109 filter. Big sustained beds — the pad voice of `lonely`. 6-saw unison + sub per note: watch gain staging, chords sum hot |
| **matriarch** | Moog Matriarch | 4-osc stack into a true transistor ladder — the squelch machine — with stereo comb delays built in (ping-pong width). Lead/atmospheric voice, self-spatializing |
| **rev2** | DSI Prophet Rev2 | 16-voice poly: 2 DCOs + sub + noise, Curtis 2/4-pole filter, per-voice ADSRs. Velocity shapes filter envelope amount, not just loudness — the playable chord-stab brain. MIDI-driven, sustained notes |
| **tb303** | TB-303 | saw/square into diode ladder (18dB, NOT moog 24dB) — the squelch is diode asymmetry. Slide = fixed-constant pitch glide on legato; accent does three jobs at once (VCA + filter-env depth + longer decay); decay-only envelope, no release stage. Basslines, acid or (filter low) deep sub-weight roundness |
| **pulseplus** | Waldorf Pulse+ mono | 3-osc stack through aggressive resonant ladder, tanh'd. The cavazos112 bass voice — harder-edged than a low-filtered 303 |
| **bell** | RDJ music-box voice | sine + partials, long exponential decay. Sparse top-line sparkle |
| **apxperc** | metallic ping texture | Ringz'd noise + enveloped sine — percussive metallic sprinkles |

### Drum voices

| machine | models | character / use |
|---|---|---|
| **tanzmaus** | MFB Tanzmaus analog drums | TanzKick (deep body + clicky drivable attack — famously aggressive), TanzSnare (twin resonant shell peaks + noise), TanzTom (sine with pitch fall), TanzHat (metallic cluster, open/close). Machine-synthesized drums — house/techno kit without samples |
| **linndrum** | LinnDrum | 8-bit companded sample memory through nonlinear DAC ~28kHz. NOT a bitcrusher: companding keeps quiet material clean while hot transients take grit — the asymmetry IS the punch. Embedded ROM: kick + hats + realclaps |
| **brk / brkrev** | amen slice player | rate-shifted mono sample slices, HPF40, parallel softclip crunch. The cavazos112 drum bus — breakbeat vocabulary, forward/reverse/colorize variants |
| **mbase** | Jomox-style sub kick | sine body + big pitch-drop, half-frequency sub reinforcement, tanh drive |
| **xbasekick** | synth kick | octave-up knock partials crushed through tanh — audible on small speakers; body is clean sine so it can be played MELODICALLY like a bass synth |
| **xsnare** | synth snare | sine body + bandpassed noise + metallic Ringz cluster, softclipped |
| **xhat** | synth hat | six-pulse metallic cluster band-limited into hat territory |

### Sequencer machines

| machine | what it is |
|---|---|
| **sequencer303** | the 303's pattern memory as a machine: 16 steps of pitch/accent/slide/rest, host-synced. Slide is a per-step TIE (legato articulation), accent wired to the voice's three jobs, rests are written silence. The acid composition language itself |

---

## 2. Processors — effects (`effects/`)

### Dynamics

| machine | models | what it does |
|---|---|---|
| **forge** | Distressor topology | multi-mode harmonic crush compressor: fast VCA, soft/hard knee to "nuke" brickwall, hp detector, harmonic generation in the audio path (even "Dist2"/odd "Dist3") |
| **press** | lookahead brickwall limiter | smoothed gain trajectory — clean peak control |
| **comp** | stereo-linked compressors | arrangement-safe LONG releases (2s+) so sparse hits don't pass uncompressed — the inverted-arrangement fix |
| **crushdepth** | brutal slow-release crush | heavy compression-as-effect — drums through a wall |
| **bulkhead** | hysteresis noise gate | open/close thresholds with RAMPED gain — decays end in fades, never mid-sample chops. NOTE: a gate, not a filter — the trailing `RBJ biquad` comment in the file is vestigial |
| **ds404** | Drawmer DS404 quad gate | frequency-conscious gating: key filters in the sidechain open for the INSTRUMENT you tune to. Duck mode inverted |

### Tone / EQ / filter

| machine | models | what it does |
|---|---|---|
| **vt5** | D.W. Fearn VT-5 tube mastering EQ | passive LC networks, class-A triode makeup. CUT equalizer at heart; bands interact through the shared network; simultaneous low boost+cut = the Pultec dip-then-boost trick; LC resonance rings slightly at boost centers. **The machine that shapes both ends of the spectrum** — stepped everything |
| **nseq2** | Millennia NSEQ-2 parametric | TWIN TOPOLOGY: identical EQ through J-FET solid state OR class-A triode tube — topology is tone, not EQ curves. Narrow surgical correction |
| **caliper** | passive-style presence/air EQ | two wide bells: presence ~900Hz, air ~10kHz. Upper-mid polish only |
| **lathe** | SVF resonant sweep | state-variable filter sweep — bass resonant movement in the mastering chain |
| **gauge (niveau)** | elysia alpha compressor | includes the NIVEAU filter: tilt EQ — pivot the whole spectrum around a center frequency (not both-ends rolloff: one end up, other down) |

### Space / time

| machine | models | what it does |
|---|---|---|
| **emtplate** | EMT 140/250 plate | steel-sheet reverb: born diffuse (2D modes pack densely), no metallic ring, frequency-dependent decay. Decay 0.5-5s adjustable without changing timbre. The drum-bus dimension |
| **spaces** | Lexicon 224/480L topology | modulated FDN reverb: input diffusion, Hadamard-mixed tank, per-line damping, "spin" modulation kills static-FDN ringing. RT60/damping/spin in plain units |
| **boilerroom** | darkened Freeverb | L/R tuning spread — the wet/dark room used on pads/stabs stems |
| **anvil** | tempo-synced multitap feedback delay | rhythmic echo |
| **chorus** | CE-1/Dimension-D BBD ensemble | companded, bandwidth-limited, gently saturated delay — clock noise and pre/de-emphasis are half the character |
| **harmonizer** | H910/H3000 MicroPitch | dual static micro-detunes (±9-25 cents) with ASYMMETRIC short delays panned apart — widening that stays mono-compatible. Not a chorus |
| **gearshift** | dual modulated-delay pitch shifter | pitch movement |
| **turbine** | 6-stage allpass phaser | phase drift |
| **pendulum** | sine-law auto-panner | spatial movement |
| **shard** | granular reverse pitch-shifted echo | crystalline texture — pads in the mastering chain |

### Texture / grit

| machine | models | what it does |
|---|---|---|
| **sp1200** | E-mu SP-1200 output stage ("Punchpress") | NOT a bitcrusher — the full signal path: steep analog AA in, 12-bit linear quantization at fixed 26.04kHz, zero-order-hold resampling with ALL aliasing images preserved, SSM2044 lowpass out. Drive hits ADC headroom asymmetrically. **Omar-S runs whole mixes through this chain; the drums of `lonely` pass through it before the plate** |
| **oxide** | tape | biased tanh saturation with HF rolloff — warmth + even harmonics. Bass/drums driven hardest in the chain |
| **dust** | vinyl dust | deterministic fixed-seed hiss floor + sparse decaying pops |
| **transfer** | wax suite | transfer-console/lathe prepping — mechanical groove/cutterhead constraints as literal math |

### Movement/modulation misc

| machine | what it does |
|---|---|
| **nvelope** | elysia transient shaper | differential envelope principle: two followers with different time constants, the DIFFERENCE is the transient — no threshold, level-independent. Attack and sustain independently boost/cut |

---

## 3. The mastering console — wired chain (`mastering.rs`)

The machine-shop mastering order, fixed by discipline:

```
source → VT-5 (broad tonal shaping, passive LC)
       → NSEQ-2 (narrow parametric surgery)
       → nvelope (transient sculpting before dynamics)
       → SLAM! (ELOP optical glue → FET brickwall loudness)
       → CUTTER (vinyl transfer M/S matrix — width discipline LAST)
```

| machine | models | role |
|---|---|---|
| **manley_slam** | Manley SLAM! | ELOP optical limiter FIRST (vactrol memory — the cell remembers being lit), then FET brickwall. Tube gain stages + Manley iron in/out |
| **gauge** | elysia alpha | topology-switching compressor: feedforward vs feedback changes the RATIO CHARACTER; auto-fast attack; M/S matrix; niveau tilt; soft clip |
| **foundry** | Shadow Hills mastering compressor | optical stage (LA-2A lineage) then discrete VCA with stepped ratios, then THREE SWITCHABLE OUTPUT TRANSFORMERS: nickel=airy upper mids, iron=smooth mids, steel=thick warm bottom |
| **smithy** | the Neve channel | transformer input saturation (LF hits hardest, ∝V/f), inductor mid-EQ that RINGS, class-A even harmonics. Transformer iron band-limits both ends as physics |
| **cutter** | Dangerous CUTTER transfer console | a wire with gain + the M/S width matrix: collapse sides toward mono because out-of-phase LF destroys vinyl grooves. Stepped everything |
| **micrometer** | ATC monitoring DSP | 4th-order Linkwitz-Riley crossover that must SUM BACK FLAT (physical verification invariant), plus dim/mono/cut truth tools |

### The per-stem chain in sp1-cli (the song-mastering pipeline)

Stems 1-4 (drums/bass/pads/lead) each pass: boilerroom wet (pads/lead only) →
per-stem EQ cascade (hp → bells → lp — **this is the literal lows+highs
rolloff per stem**: drums 30Hz/16k, bass 32Hz/3k, pads 100Hz/7.5k, stabs
140Hz/9k) → warmth drive → machine rack per stem (drums: crushdepth+caliper;
bass: lathe; pads: shard+turbine; lead: gearshift+anvil+pendulum) → oxide tape
per stem (bass hottest) → M/S width per stem → serial compressor chains →
mixdown through brickwall.

---

## 4. Front-end capture (`frontend/`)

| machine | what it models |
|---|---|
| **mic** | capsule physics: on-axis response, proximity effect, slew rounding, polar pattern |
| **preamp** | electrical stage: transformer saturation (lows saturate first), class-A/tube even vs push-pull odd harmonics, impedance loading tilt |
| **room** | parametric geometric acoustics: image-source early reflections into FDN late tail — geometry + absorption only, no IRs |

---

## 5. Modular primitive families

| family | contents |
|---|---|
| **moog** | 900-series blocks: 914 fixed filter bank (14 bands, inherently shapes the spectrum window), 902 VCA/ring-mod, 911 envelope, noise. The 904A ladder lives in synth::filter as MoogFF |
| **roland** | System-100M/700-era: reset-integrator saw edge, IR3109 OTA filter cascade — NO saturation in the feedback loop, resonance stays clean/bright where moog gets juicy |
| **system700** | the big 1976 modular: 702 VCO, 703 VCF, 704 VCA, 705 ADSR, 707 preamp/env-follower, 711 spring reverb+phaser out, 720 phaser, 721 delay, 717 3×12 sequencer, 709 S&H, 706 LFO |
| **synth/** primitives | SawDPW/bandlimited pulse/sine/noise oscillators, SC-exact filter coefficient ports, EnvGen linen/perc segment machine, DelayC/CombC Hermite delays, Pan2/XFade2 equal-power laws |

---

## 6. Usage map — who plays in which composition

| machine | cavazos112 | lonely (detroit synthesis) |
|---|---|---|
| brk/brkrev | the entire drum bus | — |
| tanzmaus | — | the entire drum kit, through sp1200 |
| sp1200 | — | drum-bus chain, before the plate |
| tb303 | — | the bassline (filter pinned low, per-note automation) |
| pulseplus | bass | — |
| juno | pads + zaps | — |
| jupiter | — | pad beds (root-carrying voicings) |
| rev2 | — | rootless maj9 stabs |
| matriarch | — | the blues lead, peak section only |
| bell | sparse top | — |
| apxperc | percussion | — |
| linndrum / mbase / xdrums / roland / moog / system700 / sequencer303 | — | — (still unheard in composition) |

## 7. The never-heard machines

Committed, validator-clean, and never played in a composition yet:
**linndrum, mbase, xbasekick, xsnare, xhat, roland primitives, moog modular,
system700, sequencer303** (the standalone host-synced acid machine).
The sp1200 was in this list until `lonely`.
