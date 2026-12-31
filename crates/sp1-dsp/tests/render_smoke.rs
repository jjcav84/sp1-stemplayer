//! Phase 4d smoke: render real sections through the ported engine.

use sp1_dsp::render::*;
use sp1_dsp::wav::write_s16_wav;

#[test]
fn render_groove_section() {
    let bank = SampleBank::load("/home/orkidlabs/sp1-samples");
    let stems = render(48000.0, &bank, 8, 16);
    for (name, stem) in [("drums", &stems.drums), ("bass", &stems.bass),
                         ("pads", &stems.pads), ("lead", &stems.lead)] {
        let peak = stem.iter().map(|f| f[0].abs().max(f[1].abs())).fold(0.0f32, f32::max);
        let energy: f64 = stem.iter().map(|f| (f[0] as f64).powi(2) + (f[1] as f64).powi(2)).sum();
        eprintln!("{}: peak={:.3} energy={:.1}", name, peak, energy);
        assert!(peak > 0.001, "{} stem silent (peak {})", name, peak);
        assert!(peak.is_finite(), "{} stem diverged", name);
    }
    write_s16_wav("/tmp/rstem_drums.wav", &stems.drums);
    write_s16_wav("/tmp/rstem_bass.wav", &stems.bass);
    write_s16_wav("/tmp/rstem_pads.wav", &stems.pads);
    write_s16_wav("/tmp/rstem_lead.wav", &stems.lead);
}

#[test]
fn render_full_length_bounded() {
    let bank = SampleBank::load("/home/orkidlabs/sp1-samples");
    let stems = render(48000.0, &bank, 0, 96);
    let peak = stems.drums.iter().chain(stems.bass.iter()).chain(stems.pads.iter()).chain(stems.lead.iter())
        .map(|f| f[0].abs().max(f[1].abs())).fold(0.0f32, f32::max);
    eprintln!("full render peak: {}", peak);
    assert!(peak.is_finite() && peak > 0.01);
    write_s16_wav("/tmp/rfull_drums.wav", &stems.drums);
    write_s16_wav("/tmp/rfull_bass.wav", &stems.bass);
    write_s16_wav("/tmp/rfull_pads.wav", &stems.pads);
    write_s16_wav("/tmp/rfull_lead.wav", &stems.lead);
}
