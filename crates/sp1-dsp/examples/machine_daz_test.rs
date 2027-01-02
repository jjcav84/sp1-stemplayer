// machine-level denormal penalty test: does FTZ+DAZ restore full speed?
// runs each config 3x, reports MIN (noise-asymmetric: noise only adds time)
use std::time::Instant;

fn set_mxcsr(bits: u32) {
    unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &bits) };
}
fn get_mxcsr() -> u32 {
    let mut v: u32 = 0;
    unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &mut v) };
    v
}

fn measure<F: FnMut(f32) -> f32>(input: &[f32], mut tick: F) -> f64 {
    let mut best = f64::INFINITY;
    for _rep in 0..3 {
        for &x in input.iter().take(256) { tick(x); }
        let t = Instant::now();
        let mut acc = 0.0f32;
        for _ in 0..50 {
            for &x in input.iter() { acc += tick(x); }
        }
        let el = t.elapsed().as_secs_f64() * 1000.0;
        if el < best { best = el; }
        if acc == 12345.0 { println!("impossible"); }
    }
    best
}

fn report(name: &str, mk: impl Fn() -> Box<dyn FnMut(f32) -> f32>) {
    let n = 8192usize;
    let normal: Vec<f32> = (0..n).map(|i| (i as f32 * 0.013).sin() * 0.5).collect();
    let denorm: Vec<f32> = (0..n).map(|i| if i % 2 == 0 { 1e-39 } else { -1e-39 }).collect();
    let base = get_mxcsr();
    let fz = base | (1 << 15) | (1 << 6);

    let t_normal = measure(&normal, mk());
    set_mxcsr(base);
    let t_denorm_raw = measure(&denorm, mk());
    set_mxcsr(fz);
    let t_denorm_fz = measure(&denorm, mk());
    set_mxcsr(base);
    println!("{:12} normal {:5.1}ms | denorm-raw {:6.1}ms ({:4.1}x) | denorm-ftzdaz {:5.1}ms ({:4.2}x)",
        name, t_normal, t_denorm_raw, t_denorm_raw / t_normal, t_denorm_fz, t_denorm_fz / t_normal);
}

fn main() {
    let sr = 48000.0;
    report("anvil", || {
        let mut m = sp1_dsp::effects::anvil::AnvilFx::with_sr(sr, 120.0, 0.5, 0.4);
        Box::new(move |x| m.tick(x, x)[0])
    });
    report("pendulum", || {
        let mut m = sp1_dsp::effects::pendulum::PendulumFx::with_sr(sr, 0.5, 0.8);
        Box::new(move |x| m.tick(x, x)[0])
    });
    report("forge", || {
        let mut m = sp1_dsp::effects::forge::Forge::new(sr);
        Box::new(move |x| m.tick(x))
    });
    report("micrometer", || {
        let mut m = sp1_dsp::machines::micrometer::Micrometer::new(sr, 300.0, 3000.0);
        Box::new(move |x| { let t = m.split(x); t.0 + t.1 + t.2 })
    });
    report("lathe", || {
        let mut m = sp1_dsp::effects::lathe::Svf::with_sr(sr, 800.0, 0.7, 0.5, 0.3);
        Box::new(move |x| m.tick(x))
    });
    report("emtplate", || {
        let mut m = sp1_dsp::machines::emtplate::EmtPlate::new(sr);
        Box::new(move |x| m.tick(x).0)
    });
}
