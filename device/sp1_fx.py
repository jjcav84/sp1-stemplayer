# SPDX-License-Identifier: MIT
# SP-1 performance FX — the machine-shop effects wired into the stock
# firmware's native audio chain. mixer -> Filter -> Echo -> output.
#
# The control surface truth: four faders are stem levels, LADDER2 is
# volume/rocker, so the performance layer lives on LADDER1 — TRACK1-4 as
# stem kills, PLAY as the FX punch. While the FX are engaged FADER4 stops
# being the stem-4 level and becomes the filter sweep — modal editing,
# the groovebox way. Release the punch and it is a stem level again.

import time

import synthio
import audiofilters
import audiodelays

try:
    import sp1core
    HAVE_NATIVE = True
except ImportError:
    sp1core = None
    HAVE_NATIVE = False

import sp1_controls

RATE = 48000

# the echo memory budget is the constraint: stereo 16-bit at 48k costs
# 192 bytes a millisecond. 268 ms is an 8th note at 112 bpm — 51 KB.
# if the heap refuses, the ladder degrades rather than bricking playback.
ECHO_LADDER_MS = (134, 100, 67)
# on native-core firmware the echo lives in static memory: the dotted-8th at
# 112bpm, the classic dub time, fits with room to spare.
NATIVE_ECHO_MS = 402.0
ECHO_DECAY = 0.42
ECHO_MIX = 0.45

FILTER_Q = 1.1
SWEEP_LO_HZ = 80.0
SWEEP_HI_HZ = 14000.0

# button feel — same discipline as Transport
HOLD_DELAY = 0.45
BUTTON_LOCKOUT = 0.08


def sweep_hz(fraction):
    """fader fraction 0..1 -> filter cutoff, log-ish across the sweep."""
    f = min(1.0, max(0.0, fraction))
    return SWEEP_LO_HZ * ((SWEEP_HI_HZ / SWEEP_LO_HZ) ** f)


class FXRack:
    """The chain and its state. Construct the nodes EARLY — before the
    player's chunk banks — so their big contiguous allocations win the
    heap, then `bind()` the mixer once the player exists.

    engaged/disengaged never re-wires anything: the nodes stay in the
    chain and `mix` crosses zero — no allocation, no glitch, the CPU
    cost is constant either way.
    """

    def __init__(self, echo_ms=None):
        self.biquad = synthio.Biquad(synthio.FilterMode.LOW_PASS, 14000.0, FILTER_Q)
        self.filter = audiofilters.Filter(
            filter=self.biquad,
            mix=0.0,  # dry until punched
            buffer_size=1024,
            sample_rate=RATE,
            channel_count=2,
        )
        # NOTE: when the fused native node is present the stock filter never
        # enters the chain — but construction is cheap and keeps the fallback
        # wiring simple.
        self.echo = None
        self.echo_ms = 0
        self.echo_native = False
        self.fused = None
        if HAVE_NATIVE and hasattr(sp1core, "FX"):
            try:
                native_ms = float(echo_ms) if echo_ms else NATIVE_ECHO_MS
                self.fused = sp1core.FX(
                    frequency=SWEEP_HI_HZ,
                    q=FILTER_Q,
                    delay_ms=native_ms,
                    decay=ECHO_DECAY,
                )
                self.echo_ms = int(native_ms)
                self.echo_native = True
            except (MemoryError, ValueError):
                self.fused = None
        if self.echo is None:
            for ms in (echo_ms,) if echo_ms else ECHO_LADDER_MS:
                try:
                    self.echo = audiodelays.Echo(
                        max_delay_ms=ms,
                        delay_ms=float(ms),
                        decay=ECHO_DECAY,
                        mix=0.0,  # dry until punched
                        sample_rate=RATE,
                        channel_count=2,
                    )
                    self.echo_ms = ms
                    break
                except (MemoryError, ValueError):
                    continue
        self.engaged = False
        self.mutes = [1.0, 1.0, 1.0, 1.0]  # per-stem kill state, multiplicative
        self.sweep = 1.0  # last sweep fraction — open at the top
        if self.fused is not None:
            self._tail = self.fused
        else:
            self._tail = self.echo if self.echo is not None else self.filter

    @property
    def tail(self):
        """what the output device plays instead of the bare mixer"""
        return self._tail

    def bind(self, mixer):
        """wire the mixer into the chain mouth. once, after construction."""
        if self.fused is not None:
            self.fused.play(mixer)
            return
        self.filter.play(mixer)
        if self.echo is not None:
            self.echo.play(self.filter)

    def punch(self, on):
        """engage/disengage — mix crosses, nothing re-wires."""
        self.engaged = bool(on)
        if self.fused is not None:
            if self.engaged:
                self.fused.filter_mix = 1.0
                self.fused.echo_mix = ECHO_MIX
            else:
                self.fused.filter_mix = 0.0
                self.fused.echo_mix = 0.0
                self.fused.frequency = SWEEP_HI_HZ
                self.sweep = 1.0
            return
        if self.engaged:
            self.filter.mix = 1.0
            if self.echo is not None:
                self.echo.mix = ECHO_MIX
        else:
            self.filter.mix = 0.0
            if self.echo is not None:
                self.echo.mix = 0.0
            # sweep resets open so the next punch starts clean
            self.biquad.frequency = SWEEP_HI_HZ
            self.sweep = 1.0

    def set_sweep(self, fraction):
        """fader4 while engaged -> the filter cutoff."""
        self.sweep = fraction
        hz = sweep_hz(fraction)
        if self.fused is not None:
            self.fused.frequency = hz
        else:
            self.biquad.frequency = hz


class PerformanceButtons:
    """LADDER1: TRACK1-4 kill the stems, PLAY punches the FX.

    Taps toggle — a kill stays down until it is tapped back up, and the
    punch stays engaged for the whole sweep gesture. No auto-repeat on
    either: holding a kill is one kill, not forty toggles a second.
    """

    def __init__(self, controls, rack, mix):
        if not controls._ladders:
            raise ValueError("PerformanceButtons needs Controls(buttons=True)")
        self.rack = rack
        self.mix = mix
        self._adc = controls._ladders[0][0]
        self._names = sp1_controls.LADDER1_NAMES
        self._decode = sp1_controls.decode
        self._held = None
        self._changed = -BUTTON_LOCKOUT
        self.kills = 0
        self.punches = 0

    def poll(self):
        """sample LADDER1 once per chunk. cheap on the idle path."""
        name = self._decode(self._adc.value, self._names)
        if name is None and self._held is None:
            return
        now = time.monotonic()
        if name != self._held:
            if now - self._changed < BUTTON_LOCKOUT:
                return
            self._changed = now
            self._held = name
            if name is None:
                return  # release arms the next press
            self._act(name)

    def _act(self, name):
        if name == "PLAY":
            self.rack.punch(not self.rack.engaged)
            self.punches += 1
            # modal handoff: fader4 stops writing stem level while engaged
            self.mix.fx_modal = self.rack.engaged
        elif name and name.startswith("TRACK"):
            i = int(name[-1]) - 1
            if 0 <= i < len(self.rack.mutes):
                self.rack.mutes[i] = 0.0 if self.rack.mutes[i] else 1.0
                self.kills += 1
                self._write_stem(i)

    def _write_stem(self, i):
        """a kill writes both banks now — fader movement is not required."""
        level = self.mix.levels[i] * self.rack.mutes[i]
        n = self.mix._n
        self.mix._voice[i].level = level
        self.mix._voice[n + i].level = level
