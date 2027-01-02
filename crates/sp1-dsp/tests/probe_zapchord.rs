// probe: exact arrangement zap chord — 3 juno voices at midi 57/60/64
use sp1_dsp::instruments::juno::Juno;
use sp1_dsp::composition::midicps;

#[test]
fn probe_zap_chord() {
    let sr = 48000.0;
    let mut voices: Vec<Juno> = [57.0f32, 60.0, 64.0].iter().map(|&m| {
        let fenvdec: f32 = std::env::var("FENVDEC").ok().and_then(|s| s.parse().ok()).unwrap_or(0.16);
        let reso: f32 = std::env::var("RESO").ok().and_then(|s| s.parse().ok()).unwrap_or(0.35);
        let cut: f32 = std::env::var("CUTOFF").ok().and_then(|s| s.parse().ok()).unwrap_or(900.0);
        let mut v = Juno::new(sr, midicps(m) * 1.0046238, 0.35, reso, 0.004, 0.15, 0.003, 0.3, cut, 3800.0, fenvdec, 0.0, 0.1);
        v.level = 0.4 * 0.45;
        v
    }).collect();
    let n = sr as usize / 2;
    let mut mix = vec![0.0f32; n];
    for i in 0..n {
        for v in voices.iter_mut() {
            let o = v.tick();
            mix[i] += (o[0] + o[1]) * 0.5;
        }
    }
    // hf share via goertzel grid
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (i as f32 / n as f32 * 2.0 * core::f32::consts::PI).cos()).collect();
    let mut hf = 0.0f64; let mut tot = 0.0f64;
    let mut f = 20.0f32;
    while f < 20000.0 {
        let w = 2.0 * core::f32::consts::PI * f / sr;
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, &x) in mix.iter().enumerate() {
            let ph = w * i as f32;
            re += x * win[i] * ph.cos();
            im -= x * win[i] * ph.sin();
        }
        let p = (re * re + im * im) as f64;
        tot += p;
        if f > 2000.0 { hf += p; }
        f *= 1.26;
    }
    let peak = mix.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
    eprintln!("zap chord: hf(2k+) {:.1}% peak {:.3}", hf / tot * 100.0, peak);
}
