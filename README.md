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

Per stem: EQ, Devil-Loc-style compression, tape saturation with bias,
then a gate that restores compositional silence the compressors filled in.
Stems are summed through a mid/side stage (lows mono-ized below ~120 Hz,
sides widened), vinyl-dust texture, and a lookahead brickwall limiter.
Output: four sector-aligned WAVs — the PCM payload starts exactly at
byte 512 so the device streams in its fast path.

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
