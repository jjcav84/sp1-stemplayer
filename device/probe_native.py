# probe_native — validation for the sp1core custom firmware.
# run from the REPL: import probe_native
import gc
import sys

out = []

def log(*a):
    s = " ".join(str(x) for x in a)
    print(s)
    out.append(s)

log("== sp1core validation ==")
gc.collect()
log("heap free at boot:", gc.mem_free())

try:
    import sp1core
    log("sp1core: PRESENT")
except ImportError:
    log("sp1core: ABSENT — stock firmware")
    sys.exit()
    raise

# constructor + properties
e = sp1core.Echo(delay_ms=402.0, decay=0.45, mix=0.0)
log("echo constructed: delay", e.delay_ms, "decay", e.decay, "mix", e.mix)
log("format:", e.sample_rate, "hz", e.bits_per_sample, "bit", e.channel_count, "ch")
gc.collect()
log("heap free after echo:", gc.mem_free(), "(static arena: should be ~unchanged)")

# live property writes
e.delay_ms = 268.0
e.decay = 0.5
log("live retune: delay now", e.delay_ms)

# chain wiring — the decisive test
import audiobusio
import audiomixer
import board

try:
    audio = audiobusio.I2SOut(board.I2S_BCLK, board.I2S_LRCLK, board.I2S_DOUT)
except Exception as ex:
    log("i2s construct:", type(ex).__name__, ex)
    audio = None

if audio is not None:
    try:
        m = audiomixer.Mixer(voice_count=2, sample_rate=48000, channel_count=2,
                             bits_per_sample=16, samples_signed=True)
        e.play(m)
        audio.play(e)
        log("chain: mixer -> sp1core.Echo -> I2S PLAYING")
        log("echo playing:", e.playing)
        audio.stop()
        log("stopped cleanly")
    except Exception as ex:
        log("chain FAILED:", type(ex).__name__, ex)

gc.collect()
log("heap free at end:", gc.mem_free())
log("== done ==")

try:
    with open("/probe_native_out.txt", "w") as f:
        f.write("\n".join(out))
except OSError:
    pass
