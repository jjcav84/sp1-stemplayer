# SP-1 Stem Player

A four-stem synchronized streaming instrument — composition to mastering to
hardware — and a **machine shop of audio plugins** built from the same DSP.
Inspired by the Kanye West Stem Player and rebuilt as an open pipeline: the
music is *composed* offline, mastered by a custom DSP chain, performed live
on the device's faders — and every machine in the chain also ships as a
CLAP/VST3 plugin for your DAW.

## The Machine Shop (plugins — start here)

**[Download v0.3.0](https://github.com/jjcav84/sp1-stemplayer/releases/latest)** —
Linux x86_64, macOS universal, Windows x86_64. Each zip carries nineteen
effects, every one in both **VST3** and **CLAP**. No toolchain needed —
unzip, copy into your plug-in folders, rescan (`dist/INSTALL.txt` in the
repo has per-platform instructions). Plugins are headless: your DAW renders
the knobs in its own generic interface, and parameters automate like any
other plugin.

**The machine-shop rack** — color and movement:
Crushdepth (slow-release crush compressor), Lathe (resonant SVF sweep),
Turbine (6-stage phaser), Anvil (tempo-synced delay), Pendulum (auto-pan),
Gearshift (pitch shifter), Caliper (tone EQ), Shard (granular reverse echo),
Bulkhead (silence gate).

**The mastering desk** — analog emulation:
VT-5 (DW Fearn passive LC tube EQ), SLAM (Manley optical/FET limiter),
Smithy (Neve channel), Forge (Distressor topology), Foundry (Shadow Hills),
Gauge (elysia alpha), Nvelope (elysia transient shaper), EMT Plate,
Micrometer (ATC monitoring discipline) — plus the **Mastering Chain**, the
whole wired rack as one plugin.

All nineteen pass the CLAP validator's conformance suite (44 tests each).

### Building the plugins yourself

```
cargo build --release
cargo xtask bundle -p sp1-fx-crushdepth -p sp1-fx-vt5 --release   # any subset
# one command emits both target/bundled/*.clap and *.vst3 per crate
```

The crates are thin adapters over `sp1-dsp`, built on
[nice-plug](https://codeberg.org/RustAudio/nice-plug): the DSP is
framework-independent, so every fix lands in every format at once.

## Architecture

```
composition/  SuperCollider — the score, sound design, and drum engine
mastering/    Rust — the offline mastering chain (sp1post)
crates/       Rust — the DSP core, CLI, and plugin workspace
device/       CircuitPython + native C — the on-device four-stem streamer
```

### Composition (SuperCollider)

`composition/instruments.scd` — the voices: Juno-style pads with filter
envelopes, a sliding acid bass, sine-partial bells, and break-sample players
(`\brk` / `\brkrev`) that fire sliced drummer one-shots with per-hit
playback-rate control.

`composition/render_sec0..7.scd` — the arrangement in eight sections
(96 bars at 112 BPM). The drums are not grid-programmed: an event engine
places every hit in continuous time — flams, buzzes, accelerando rushes,
±24ms deterministic microtiming, ghost notes that move position per bar.
A violence layer post-processes the event lists: back-half dropouts,
displaced "drunk" bars, amen-slice machine-gun stutter edits, reverse
cymbal suck-ins, false-start intrusions in the breaks, and rushes that get
cut off before resolving.

Break slices come from the Dirt-Samples banks (`jungle`, `amencutup`) that
ship with SuperDirt.

`composition/render_all.sh` — renders each section to float32 stems
(four parallel buses: drums / bass / pads / stabs).

### Mastering (Rust — `sp1post`, the chain as an instrument)

The mastering chain is config-driven: a track TOML names stems, roles, and
routing, and the doctrine lives in the roles, not in hardcoded positions.
Design: `docs/mastering-chain-instrument.md`.

```
cargo run --release -p sp1-cli -- configs/lonely.toml
```

Per stem (resolved from its role — drums/bass/pads/stabs — with every leaf
overridable): EQ territory, machine-shop-rack coloring, tape saturation with
bias, then a gate that restores compositional silence the compressors filled
in. The reverb matrix routes by name — plate for density, spaces for tails,
the glue send every stem feeds for the shared-space ensemble illusion.
Stems sum through a mid/side stage (lows mono-ized below ~120 Hz), vinyl-dust
texture, and a lookahead brickwall limiter, with the session-ear lessons
encoded as defaults: compressor warm-up pre-roll, print-head padding, and a
post-limiter fade-in. Output: sector-aligned WAVs — the PCM payload starts
exactly at byte 512 so the device streams in its fast path.

`mastering/main.rs` is the original single-file chain, kept as historical
reference. `configs/` carries the track configs — lonely.toml is both the
production config and the regression proof: stems bit-identical to the
legacy chain, mixdown within the ulp-level noise floor documented in
parity-check.sh.

### DSP crate workspace (crates/)

`sp1-dsp` — framework-independent zero-dependency DSP core extracted from the
mastering chain, with bit-exact parity tests. Everything the plugins and the
offline chain share: the machine-shop rack, the mastering desk, plus chain
utilities (Boilerroom reverb, Oxide tape saturation, Dust vinyl texture,
Bulkhead silence gate, Press lookahead limiter, Sluice sidechain,
Span M/S width).

`sp1-cli` — the `sp1post` mastering instrument: TOML-driven stem post-production over sp1-dsp.

`sp1-fx-*` — the nineteen plugins. One cdylib each, exporting both CLAP and
VST3; parameters are smoothed per-sample and automation-safe.

### Device (custom CircuitPython firmware on nRF52840)

The hardware is the community stem-player clone (nRF52840, eMMC storage,
four track buttons, faders, LEDs). It runs a **custom CircuitPython
firmware** — stock firmware can't stream four synchronized stems without
dropouts, because Python in the audio path can't meet the I2S deadline.

`device/sp1core/` — the native streaming core, a C module compiled into the
firmware:

- `sp1ring.c` — `sp1core.RingPlayer`: a 16 KiB ring per stem (×4 = 64 KiB
  static, ~85 ms of slack). A pump task reads the stem files natively in
  2 KiB slices from the Nordic port's background tick; the consumer
  implements CircuitPython's audiosample protocol and **mixes all four stems
  in C** with live level properties. Stems advance in lockstep — a starved
  ring holds its last frame and counts the starvation rather than drifting
  out of sync.
- `sp1fx.c` — the fused performance-FX node (filter + echo in one native
  pass) behind the device's live controls.

Python's job shrinks to what it's good at: parse the WAV headers, hand the
files to the ring player, then run controls — faders, buttons, LEDs, the
performance surface (`device/player_main.py`, `sp1_controls.py`,
`sp1_fx.py`, `code.py`) — with no audio deadlines at all.

`device/flash_sp1.sh` — one-shot flash from the macOS side: bootloader
trigger over the REPL, port discovery, firmware write. Firmware builds live
in the `cp-sp1` CircuitPython tree (Nordic port) with `sp1core` linked in
via `micropython.mk`.

Prepared songs live in `songs/<name>/stem1..4.wav` on the data volume.

## Doctrine

- The pulse never stops, but it breathes.
- Arrangement contrast lives in density, not in hit level.
- Compositional silence is sacred — the chain must not fill it in.
- Drums are a lead instrument: terrorize samples, never quantize a drummer.
- Verify the measurement tool before measuring.

## License

MIT (code). Rendered audio is yours to make — the pipeline is the point.
