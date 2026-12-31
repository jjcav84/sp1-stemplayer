# How It Actually Works
## A brutally honest technical monograph on the SP-1 DSP suite

*Every claim in this document is backed by a test that runs in the suite. Where
the mythology and the measurement disagreed, we print both.*

---

## Part I — The Method

This suite was not built by copying service manuals into code. It was built by
interrogating topologies: implement the physics, write the test that the
hardware's own documentation implies, and then watch what fails. The failures
are the content. Three lessons recurred so insistently they became method:

**1. Replicate the artifact, not the intention.** When the VT-5 mastering EQ
measured +19.6dB in its flat position, a Python replication of the intended
math passed perfectly — because the Python was written from the reference
textbook, while the Rust held a copy-paste error in one feedback coefficient
(`a2` was a verbatim clone of `a0` in the high shelf). The lesson generalizes:
verification harnesses must replicate the actual artifact under test, bug-
compatible or not, or they verify only what you meant to write.

**2. Where you point the instrument determines what truth you see.** The elysia
alpha compressor's Auto Fast feature tested as completely inert — until a
numerical probe of the exact loop showed the detector envelope 6.5× deeper with
the feature engaged. The test was measuring transient peaks, the one place
attack time cannot help by definition: even the analog original cannot compress
what has not happened yet. Auto Fast's real benefit is burst-window energy, and
measured there it is unmistakable.

**3. Some tests are wrong because the physics won't cooperate, and honest
engineering says so.** A mono-sum energy test on a detune harmonizer failed
catastrophically — because sustained pure tones beat through antiphase in *any*
detune widener, including the hardware H910 the test was implicitly
benchmarking. The test was redesigned to measure against the coherent
prediction instead of the input. Distinguishing "the DSP is wrong" from
"the test is asking for something physics forbids" is the core skill this
monograph documents.

---

## Part II — The Machines

### The vactrol remembers being lit (Manley ELOP / SLAM!)
The optical cell's release is two-stage and program-dependent: fast initial
decay, slow tail — and the tail *lengthens* after sustained exposure. Verified:
release time after a 3-second burst measurably exceeds release after a 50ms
burst. This memory is not a flaw in the optical element; it IS the opto sound,
and it is why crest-factor measurements on sparse material mislead: the cell
holds gain down between bursts, which is correct program-dependent behavior.

### The difference is the transient (elysia nvelope)
Ruben Tilgner's own account: two parallel envelope followers with different
time constants feed a differential amplifier. Their difference isolates the
transient — with no threshold anywhere. The verified consequence: identical
attack shaping at input amplitudes of 0.9 and 0.05, something no compressor
can do because compression is intrinsically level-referenced.

### Feedback and feedforward are different machines (elysia alpha)
Moving the sidechain tap changes the ratio characteristic itself: feedback
compresses smoothly toward moderate ratios; feedforward reaches limiting and
even negative ratios. Same knobs, different instrument — verified harder
gain reduction in feedforward at identical settings.

### Topology is tone (Millennia NSEQ-2)
The twin-topology test is really two opposing tests: frequency response must
match between the JFET and triode paths (verified within 2dB at the boost
center) AND harmonic texture must differ (verified — the triode path generates
measurably more 2nd harmonic). The EQ curve is not the tone. The gain stage is.

### Transformers are frequency-dependent saturators (Neve / Shadow Hills)
Core flux is proportional to V/f: low frequencies drive iron deep into its
curved region where high frequencies barely register. Verified in the Neve
channel: 60Hz distorts measurably harder than 4kHz at equal amplitude. The
Shadow Hills transformer matrix (nickel/iron/steel) verified as three distinct
harmonic signatures matching the manual's prose: nickel airy, iron smooth,
steel thick.

### The inductor rings (Neve mid EQ, VT-5, Pultec family)
Inductor-based EQ bands are resonant circuits, and the resonance is the sound:
the Neve mid band measures narrower than a capacitor biquad at the same nominal
boost. In the VT-5 the resonance is what makes the Pultec trick work:
simultaneous low boost and cut yields net bottom boost with a dip above
(+0.8dB @40Hz vs −0.7dB @150Hz) — because in the shared passive network the
cut floor does not extend below the boost resonance. Independent cascaded
biquads *cannot* reproduce this; the interaction must be modeled explicitly.

### Crossovers must sum back (ATC monitoring)
The physical invariant: crossover bands must reconstruct the input. The LR4
implementation initially included a polarity flip — correct for LR2, wrong for
LR4 — and the 77dB null at the crossover frequency was destructive proof.
Fourth-order Linkwitz-Riley outputs are phase-coherent as designed; the
corrected sum is flat within 1.5dB across the spectrum.

### The discrete world is not the continuous world (Rev2 Curtis filter)
Textbook continuous-time theory says a 4-pole cascade self-oscillates at
feedback 4.0. The discrete implementation's measured threshold is ~4.5, because
the integrator damping eats loop gain. The resonance scaling was corrected so
the manual's promise — self-oscillation at maximum — is actually kept rather
than approximated.

---

## Part III — The Verification Instrumentarium

- **Heterodyne measurement**: beat the output against the input reference and
  count the beat — immune to the granular artifacts that corrupt
  autocorrelation. Exposed the Gearshift pitch inversion that parity tests
  missed because both sides carried the same bug.
- **Parabolic peak interpolation**: integer-lag autocorrelation quantizes
  frequency resolution (~4Hz at 440Hz) — sub-sample interpolation is required
  before cents-level claims are even meaningful.
- **Born-diffuse density analysis**: a plate reverb must show energy in nearly
  every 5ms window of the first 50ms — no early-reflection gap — while a room
  shows discrete reflections. Different physics, different test.
- **Tick quantization verification**: the MPC swing engine's named positions
  collapse onto integer 48-PPQN ticks — 58% and 60% land on the same tick —
  a hardware property the tests verify rather than smooth over.

*(This document grows with the suite. Every commit that teaches something
adds a section.)*
