// probe: single kick hit through the production brk path
use sp1_dsp::render::SampleBank;
use sp1_dsp::instruments::brk::Brk;
use sp1_dsp::wav::write_s16_wav;

#[test]
fn probe_single_kick() {
    let sr = 48000.0;
    let bank = SampleBank::load("/home/orkidlabs/sp1-samples");
    // exact groove kick dispatch: amp 0.9*1.0*1.7, rate 0.96, decay 0.3, pan 0
    let mut v = Brk::new(sr, &bank.kick1[..], 0.96, 0.9 * 1.7, 0.0, 0.3, bank.file_sr);
    let mut out = vec![[0.0f32; 2]; (sr * 1.5) as usize];
    let mut peak = 0.0f32;
    let mut env_at = Vec::new();
    for (i, f) in out.iter_mut().enumerate() {
        let o = v.tick();
        *f = o;
        peak = peak.max(o[0].abs());
        if i % 4800 == 0 { env_at.push((i as f32 / sr, o[0])); }
    }
    eprintln!("single kick peak: {:.4}", peak);
    for (t, s) in env_at.iter().take(20) {
        eprintln!("  t={:.2}s sample={:.4}", t, s);
    }
    // band distribution of the isolated hit
    write_s16_wav("/tmp/probe_kick.wav", &out);
}
