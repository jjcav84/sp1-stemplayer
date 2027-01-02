// probe: isolated zap and bell hits — where do the lead stem highs go?
use sp1_dsp::instruments::{bell::Bell, juno::Juno};

fn spec_centroid(out: &[[f32; 2]], sr: f32) -> (f32, f32, f32) {
    let n = out.len();
    let mut mono: Vec<f32> = out.iter().map(|f| (f[0] + f[1]) * 0.5).collect();
    let peak = mono.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
    // naive dft magnitude at octave points
    let mut cent_num = 0.0f64;
    let mut cent_den = 0.0f64;
    let mut hf = 0.0f64;
    let mut tot = 0.0f64;
    let win: Vec<f32> = (0..n).map(|i| {
        let x = i as f32 / n as f32;
        0.5 - 0.5 * (x * 2.0 * core::f32::consts::PI).cos()
    }).collect();
    for (i, m) in mono.iter_mut().enumerate() { *m *= win[i]; }
    // goertzel across a frequency grid
    let mut f = 20.0f32;
    while f < 20000.0 {
        let w = 2.0 * core::f32::consts::PI * f / sr;
        let (mut re, mut im) = (0.0f32, 0.0f32);
        // naive — short probes only
        for (i, &x) in mono.iter().enumerate() {
            let ph = w * i as f32;
            re += x * ph.cos();
            im -= x * ph.sin();
        }
        let p = (re * re + im * im) as f64;
        cent_num += f as f64 * p;
        cent_den += p;
        tot += p;
        if f > 2000.0 { hf += p; }
        f *= 1.26;
    }
    ((cent_num / cent_den.max(1e-12)) as f32, (hf / tot.max(1e-12)) as f32, peak)
}

#[test]
fn probe_zap_and_bell() {
    let sr = 48000.0;
    // exact zap dispatch from render.rs
    let mut zap = Juno::new(sr, 440.0, 0.35, 0.35, 0.004, 0.15, 0.003, 0.3, 900.0, 3800.0, 0.16, 0.0, 0.1);
    zap.level = 0.4 * 0.45;
    let mut zout = Vec::new();
    for _ in 0..(sr as usize / 2) { zout.push(zap.tick()); }
    let (zc, zhf, zp) = spec_centroid(&zout, sr);
    eprintln!("zap: centroid {:.0}hz hf(2k+) {:.1}% peak {:.3}", zc, zhf * 100.0, zp);

    // exact bell dispatch
    let mut bell = Bell::new(sr, 880.0, 1.9, 0.0, 0.5);
    let mut bout = Vec::new();
    for _ in 0..sr as usize { bout.push(bell.tick()); }
    let (bc, bhf, bp) = spec_centroid(&bout, sr);
    eprintln!("bell: centroid {:.0}hz hf(2k+) {:.1}% peak {:.3}", bc, bhf * 100.0, bp);
}
