# SP-1 Stem Player

A four-stem synchronized streaming instrument — composition to mastering to
hardware. Inspired by the Kanye West Stem Player and rebuilt as an open
pipeline: the music is *composed* offline, mastered by a custom DSP chain,
and performed live on the device's faders.

## Architecture

```
composition/  SuperCollider — the score, sound design, and drum engine
mastering/    Rust — the offline mastering chain (sp1post)
device/       CircuitPython — the on-device four-stem streamer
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

### Mastering (Rust — `mastering/main.rs`)

Single-file zero-dependency mastering chain. Compile with rustc:

```
rustc -O main.rs -o sp1post
./sp1post 206    # target length in seconds
```

Per stem: EQ, machine-shop-rack coloring (Crushdepth/Lathe/Turbine/Anvil/
Pendulum/Gearshift/Caliper/Shard — see `crates/sp1-dsp/src/effects/`), tape saturation with bias,
then a gate that restores compositional silence the compressors filled in.
Stems are summed through a mid/side stage (lows mono-ized below ~120 Hz,
sides widened), vinyl-dust texture, and a lookahead brickwall limiter.
Output: four sector-aligned WAVs — the PCM payload starts exactly at
byte 512 so the device streams in its fast path.

### DSP crate workspace (crates/)

`sp1-dsp` — framework-independent zero-dependency DSP core extracted from the
mastering chain, with bit-exact parity tests. The machine-shop rack:
Crushdepth (slow-release crush compressor), Lathe (resonant SVF sweep),
Turbine (6-stage phaser), Anvil (tempo-synced delay), Pendulum (auto-pan),
Gearshift (pitch shifter), Caliper (tone EQ), Shard (granular reverse echo),
plus chain utilities: Boilerroom reverb, Oxide tape saturation, Dust vinyl
texture, Bulkhead silence gate, Press lookahead limiter, Sluice sidechain,
Span M/S width.

`sp1-cli` — the `sp1post` batch mastering binary, now a thin driver over sp1-dsp.

`sp1-fx-*` — the machine-shop rack and the mastering desk as plugins.
The rack: Crushdepth, Shard, Bulkhead, Lathe, Turbine, Anvil, Pendulum,
Gearshift, Caliper. The desk (analog emulation): VT-5 (DW Fearn passive LC
tube EQ), SLAM (Manley optical/FET limiter), Smithy (Neve channel), Forge
(Distressor topology), Foundry (Shadow Hills), Gauge (elysia alpha),
Nvelope (elysia transient shaper), EMT Plate, Micrometer (ATC monitoring
discipline) — plus the Mastering Chain, the whole wired rack as one plugin.
One cdylib each, built on nice-plug, exporting both CLAP and VST3; DSP lives
in framework-independent `sp1-dsp` and the plugin crates are thin adapters.
Headless — hosts render the parameter UI; parameters are smoothed
per-sample and automation-safe. All nineteen pass the CLAP validator's
conformance suite.

```
cargo build --release
cargo xtask bundle -p sp1-fx-crushdepth -p sp1-fx-shard -p sp1-fx-bulkhead \
  -p sp1-fx-lathe -p sp1-fx-turbine -p sp1-fx-anvil \
  -p sp1-fx-pendulum -p sp1-fx-gearshift -p sp1-fx-caliper --release
# bundles land in target/bundled/*.clap and *.vst3
```

Prebuilt bundles (Linux/macOS/Windows, no toolchain needed) are on the
[releases page](https://github.com/jjcav84/sp1-stemplayer/releases).

### Device (CircuitPython on ESP32-S3)

`device/sp1_wavplayer.py` — streams four synchronized mono-stem WAVs from
eMMC/SD, mixing live under fader control. `device/player_main.py`,
`sp1_controls.py`, `code.py` — hardware glue: faders, buttons, LEDs.

Prepared songs live in `songs/<name>/stem1..4.wav` on the data volume.

## Doctrine

- The pulse never stops, but it breathes.
- Arrangement contrast lives in density, not in hit level.
- Compositional silence is sacred — the chain must not fill it in.
- Drums are a lead instrument: terrorize samples, never quantize a drummer.
- Verify the measurement tool before measuring.

## License

MIT (code). Rendered audio is yours to make — the pipeline is the point.
