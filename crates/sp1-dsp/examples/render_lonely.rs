//! render_lonely — render the detroit synthesis stems to /tmp/sp1stem1-4.wav
//! for the mastering chain. usage: cargo run --release --example render_lonely

use sp1_dsp::render_lonely;
use sp1_dsp::wav::write_s16_wav;

fn main() {
    let sr = 48000.0f32;
    eprintln!("rendering lonely: 96 bars at {}bpm", sp1_dsp::lonely::TEMPO);
    let stems = render_lonely::render(sr, 0, 96);
    for (i, (name, stem)) in [("drums", &stems.drums), ("bass", &stems.bass),
                              ("pads", &stems.pads), ("lead", &stems.lead)].iter().enumerate() {
        let peak = stem.iter().map(|f| f[0].abs().max(f[1].abs())).fold(0.0f32, f32::max);
        let energy: f64 = stem.iter().map(|f| (f[0] as f64).powi(2) + (f[1] as f64).powi(2)).sum();
        eprintln!("{}: peak={:.3} energy={:.1}", name, peak, energy);
        write_s16_wav(&format!("/tmp/sp1stem{}.wav", i + 1), stem);
    }
    eprintln!("stems written to /tmp/sp1stem1-4.wav");
}
