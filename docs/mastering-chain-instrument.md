# The mastering chain as an instrument

Design doc — written before the implementation, per the workflow. The chain
being redesigned is `sp1post` (`crates/sp1-cli`), the offline stem
post-production path that turns composition stems into the print.

## The problem, precisely

The current chain is a single 317-line `main()` in which every musical
decision is baked in, and every stem is identified by POSITION, not name:

- exactly 4 stems, exactly `/tmp/sp1stem{1..4}.wav`, stem1=drums stem2=bass
  stem3=pads stem4=stabs — a positional contract shared with the renderers
- 8-section chunked mode hardcoded to `[8,16,8,16,8,16,8,16]` bars at 112bpm
- per-stem EQ curves, warmth drives, machine racks, tape drives, M/S widths,
  compressor chains, gates, duck depths — all positional arrays
- normalization reference window defaulted to cavazos112's grooveB in seconds
- one reverb total: boilerroom, positional wet amounts

Every one of those decisions is a piece of encoded judgment — the EQ
territories, the 2s-release compressor doctrine, the sidechain pump. The
problem is not the judgment; the judgment is good. The problem is that it is
inaccessible: a user who is not cavazos cannot render a track whose stems are
named differently, whose tempo is not 112, whose arrangement is not
drums-first, without editing Rust. The 40 years are in the walls, but the
walls only fit one house.

And the reverb palette sits mostly silent: the machine shop has emtplate
(the EMT-250 plate), spaces (the FDN tank), boilerroom (darkened freeverb),
and the System-700 spring — but the print path instantiates exactly one of
them. The composition renderers hand-wire their own plate sends privately,
per-song, invisibly to the chain.

## What the session's ears taught (the requirements in disguise)

Four defects were caught by ear this session that measurement alone could not
locate. Their fixes are now chain doctrine and must survive the redesign:

1. **compressor warm-up pre-roll** — long-release compressors must bed their
   gain reduction before hit one, or the first transient passes measurably
   hotter than every later hit
2. **print-head padding** — 300ms additive: device unmute transients must
   fire into silence, never fuse with the first onset
3. **unified onset trim** — keyed off earliest content across ALL stems, and
   only when real leading silence exists (texture-first arrangements break
   drums-keyed trimming)
4. **print fade-in** — 1.5s raised-cosine, post-limiter so nothing reinflates

And the psychoacoustic doctrine that emerged, which the reverb matrix encodes:

- a naked transient in silence is perceptually maximal at any amplitude —
  arrangement, not gain, is the fix (texture-first entrances)
- sounds fed into a SHARED acoustic space read as a co-located ensemble —
  this is why four stems can sound like an orchestra, and why the routing
  matrix needs a glue send every stem contributes to
- reverb machines are perceptually distinct instruments, not interchangeable
  "reverb": density, tail, space, and trash are different jobs

## The design

### Three layers of access

The schema serves three users at once:

- **the novice**: `sp1post track.toml` — the file names stems, roles, and a
  preset. Nothing else. The preset carries the doctrine.
- **the producer**: overrides intent-level keys — `pump`, `space` sends,
  width, warmth — phrased as what they are FOR
- **the smith**: every leaf parameter of every stage is overridable — the
  full corrective surface, for evolving the doctrine itself

### Roles carry the doctrine

A stem declares a role (`drums`, `bass`, `pads`, `stabs` — the four with
evidence behind them). The preset defines what each role RECEIVES: the EQ
territory, warmth, machine rack, tape drive, M/S width, compressor chain,
gate, duck depth. Unknown role = loud error naming the available roles. No
guessing, no silent flat processing.

The `detroit` preset IS the current chain, expressed exactly — regression by
construction. New presets are new doctrine, versioned as files, iterated by
ear.

### The reverb routing matrix

Reverbs are instantiated once per print as named buses with their own
machine parameters; stems send into them; returns sum onto the mix bus:

```toml
[reverb.plate]
machine = "emtplate"
decay_seconds = 1.0
predelay_ms = 36.0
send_lowpass_hz = 12000.0   # band-shape the send, not just the level
send_highpass_hz = 420.0    # kick body stays out of the wall
return_level = 0.10
```

Per-stem, the send matrix:

```toml
[stem.sends]
plate = 0.10    # density/size — transient smoothing
hall  = 0.0     # spaces: lush tails for sustained material
glue  = 0.05    # the shared room: ensemble illusion — every stem contributes
```

Roles: **plate** = born-diffuse density (drums, size). **hall** = spaces FDN
(pads/stabs, sustained material). **glue** = the shared space — the
orchestration trick. **spring** = trashy character, spot effects. Boilerroom
remains available as the dark vibe option — the legacy preset maps the old
positional wets onto it so existing prints reproduce exactly.

### The manifest contract

Composition renderers know their stems' names, roles, tempo, and section
structure. They emit a manifest TOML next to the stems; the chain consumes
it. The positional `/tmp/sp1stemN.wav` contract dies. v1 ships handwritten
configs for the two existing tracks; render-side emission lands as renderers
get touched.

### Schema sketch

```toml
preset = "detroit"            # inherits the doctrine; everything below overrides

[print]
head_pad_seconds = 0.3
fade_in_seconds = 1.5
headroom = 0.68
limiter_ceiling = 0.89
master_tape = { drive = 1.35, bias = 0.06, rolloff_hz = 15000 }
dust = 0.004
mono_below_hz = 120.0

[normalize]                   # the densest section, in musical units
tempo = 117.0
bar_start = 32
bar_end = 48
target_peak = 0.8

[sidechain]
key_stem = "drums"
key_lowpass_hz = 100.0
release_ms = 240.0

[[stem]]
name = "drums"
file = "/tmp/sp1stem1.wav"
role = "drums"
[stem.sends]
plate = 0.10
glue = 0.04

[[stem]]
name = "bass"
file = "/tmp/sp1stem2.wav"
role = "bass"
duck_depth = 0.55             # intent-level: how hard it breathes with the kick
```

### The mastering desk hook

`sp1-dsp/src/mastering.rs` is a fully wired console — VT5 → NSEQ-2 → nvelope
→ SLAM! → CUTTER, the corrective-before-dynamics discipline — with zero
callers. It was built and never plugged in. The new chain gets an optional
`[desk]` stage on the 2-bus, default-off in the detroit preset (regression),
available to new presets. Voicing the desk by ear is its own session — v2.

## The regression contract

Both existing compositions render through the new chain and measure
identical-or-better against their current prints:

- lonely: the v8 print is the reference — RMS-per-bar profile, peak,
  spectral centroid, onset positions must match within measurement noise
- cavazos112: the chunked path included — section lengths at 112bpm,
  seam tails, the works

Byte-exactness is NOT the target (the matrix reorders summation); the target
is no audible difference, evidenced numerically.

## Staging

- **v1 (this branch)**: TOML config, role doctrine, reverb matrix, glue send,
  configs for both tracks, regression harness, the desk hook wired but
  default-off
- **v2**: desk voicing by ear, new presets beyond detroit, render-side
  manifest emission, spring/hall roles validated on real material
