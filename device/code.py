# SP-1 first light: stem playback + expressive lights.
# track LEDs = per-stem mix level; play LEDs = beat-synced bar cycle.
import time
import board
import digitalio

import player_main

BPM = 112.0
BEAT = 60.0 / BPM

track_leds = []
play_leds = []
for pin in (board.LED_TRACK1, board.LED_TRACK2, board.LED_TRACK3, board.LED_TRACK4):
    led = digitalio.DigitalInOut(pin)
    led.direction = digitalio.Direction.OUTPUT
    led.value = False
    track_leds.append(led)
for pin in (board.LED_PLAY1, board.LED_PLAY2, board.LED_PLAY3, board.LED_PLAY4):
    led = digitalio.DigitalInOut(pin)
    led.direction = digitalio.Direction.OUTPUT
    led.value = False
    play_leds.append(led)

def ledwatch(player, st, mix):
    pos = st["blocks"] * 128 / 48000.0  # seconds into the song
    beat_idx = int(pos / BEAT) % 4
    in_beat = (pos % BEAT) / BEAT  # 0..1 position within the beat
    # play LEDs: current beat lit, fading illusion via early-off
    for i in range(4):
        play_leds[i].value = (i == beat_idx) and in_beat < 0.55
    # track LEDs: stem audible in the mix
    for i in range(min(4, len(mix.levels))):
        track_leds[i].value = mix.levels[i] > 0.12

try:
    player_main.run(output="both", watch=ledwatch, progress=0.0)
except KeyboardInterrupt:
    pass
finally:
    for led in track_leds + play_leds:
        led.value = False
