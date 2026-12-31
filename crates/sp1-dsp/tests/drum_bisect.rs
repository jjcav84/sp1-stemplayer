use sp1_dsp::render::*;
use sp1_dsp::instruments::brk::{Brk, BrkRev};

#[test]
fn bisect_drum_explosion() {
    let bank = SampleBank::load("/home/orkidlabs/sp1-samples");
    // hammer each sample through brk at the arrangement's harshest params
    for (name, buf, rate, decay) in [
        ("kick1", &bank.kick1[..], 0.96f32, 0.3f32),
        ("snare1", &bank.snare1[..], 1.65, 0.28),
        ("hat_open", &bank.hat_open[..], 1.0, 0.5),
        ("clap", &bank.clap[..], 1.0, 0.4),
        ("amen0", &bank.amen[0][..], 1.35, 0.06),
    ] {
        let mut v = Brk::new(48000.0, buf, rate, 1.7, 0.0, decay, bank.file_sr);
        let mut peak = 0.0f32;
        for _ in 0..96_000 { peak = peak.max(v.tick()[0].abs()); }
        eprintln!("brk {} rate={} peak={}", name, rate, peak);
    }
    let mut r = BrkRev::new(48000.0, &bank.crash, 2.0, 0.8, 0.0, bank.file_sr);
    let mut peak = 0.0f32;
    for _ in 0..96_000 { peak = peak.max(r.tick()[0].abs()); }
    eprintln!("brkrev crash peak={}", peak);
    // overlap stress — 20 simultaneous kicks
    let mut voices: Vec<Brk> = (0..20).map(|i| Brk::new(48000.0, &bank.kick1, 0.96 + i as f32 * 0.001, 1.7, 0.0, 0.3, bank.file_sr)).collect();
    let mut peak = 0.0f32;
    for _ in 0..48_000 {
        let mut s = 0.0;
        for v in voices.iter_mut() { s += v.tick()[0]; }
        peak = peak.max(s.abs());
        voices.retain(|v| !v.done);
    }
    eprintln!("20x kicks peak={}", peak);
}
