//! denormal survey: impulse -> silence tail -> scan output for subnormals.

fn scan(name: &str, out: &[f32]) {
    let mut first = None;
    let mut count = 0usize;
    for (i, &x) in out.iter().enumerate() {
        if x != 0.0 && x.abs() < 1.18e-38 {
            count += 1;
            if first.is_none() { first = Some(i); }
        }
    }
    if count > 0 {
        println!("{:14} DENORMALS: {} samples, first at {}", name, count, first.unwrap());
    } else {
        println!("{:14} clean", name);
    }
}

fn drive<F: FnMut(f32) -> f32>(name: &str, mut tick: F) {
    let mut out = Vec::with_capacity(96000);
    for i in 0..96000 {
        let x = if i == 0 { 0.8 } else { 0.0 };
        out.push(tick(x));
    }
    scan(name, &out);
}

fn drive_arr<F: FnMut(f32, f32) -> [f32; 2]>(name: &str, mut tick: F) {
    let mut out = Vec::with_capacity(96000);
    for i in 0..96000 {
        let x = if i == 0 { 0.8 } else { 0.0 };
        let s = tick(x, x);
        out.push(s[0]);
        out.push(s[1]);
    }
    scan(name, &out);
}

fn drive_stereo<F: FnMut(f32, f32) -> (f32, f32)>(name: &str, mut tick: F) {
    let mut out = Vec::with_capacity(96000);
    for i in 0..96000 {
        let x = if i == 0 { 0.8 } else { 0.0 };
        let (l, r) = tick(x, x);
        out.push(l);
        out.push(r);
    }
    scan(name, &out);
}

fn drive_mono_in_stereo_out<F: FnMut(f32) -> (f32, f32)>(name: &str, mut tick: F) {
    let mut out = Vec::with_capacity(96000);
    for i in 0..96000 {
        let x = if i == 0 { 0.8 } else { 0.0 };
        let (l, r) = tick(x);
        out.push(l);
        out.push(r);
    }
    scan(name, &out);
}

fn main() {
    let sr = 48000.0;
    drive("crushdepth", {
        let mut m = sp1_dsp::effects::crushdepth::Crushdepth::with_sr(sr, 1.5, 0.6);
        move |x| m.tick(x)
    });
    drive("lathe-svf", {
        let mut m = sp1_dsp::effects::lathe::Svf::with_sr(sr, 800.0, 0.7, 0.5, 0.3);
        move |x| m.tick(x)
    });
    drive_arr("turbine", {
        let mut m = sp1_dsp::effects::turbine::TurbineFx::with_sr(sr, 0.4, 0.7, 0.5);
        move |l, r| m.tick(l, r)
    });
    drive_arr("anvil", {
        let mut m = sp1_dsp::effects::anvil::AnvilFx::with_sr(sr, 120.0, 0.5, 0.4);
        move |l, r| m.tick(l, r)
    });
    drive_arr("caliper", {
        let mut m = sp1_dsp::effects::caliper::CaliperFx::with_sr(sr);
        move |l, r| m.tick(l, r)
    });
    drive_arr("pendulum", {
        let mut m = sp1_dsp::effects::pendulum::PendulumFx::with_sr(sr, 0.5, 0.8);
        move |l, r| m.tick(l, r)
    });
    drive_arr("shard", {
        let mut m = sp1_dsp::effects::shard::ShardFx::with_sr(sr, 0.0, 80.0, 0.4, 0.5);
        move |l, r| m.tick(l, r)
    });
    drive("gearshift", {
        let mut m = sp1_dsp::effects::gearshift::PitchShift::with_sr(sr, 2.0);
        move |x| m.tick(x, 0.0)
    });
    drive_stereo("vt5", {
        let mut m = sp1_dsp::machines::vt5::Vt5::new(sr);
        move |l, r| m.tick(l, r)
    });
    drive_stereo("slam", {
        let mut m = sp1_dsp::machines::manley_slam::Slam::new(sr);
        move |l, r| m.tick(l, r)
    });
    drive_mono_in_stereo_out("emtplate", {
        let mut m = sp1_dsp::machines::emtplate::EmtPlate::new(sr);
        move |x| m.tick(x)
    });
    drive("foundry", {
        let mut m = sp1_dsp::machines::foundry::FoundryChannel::new(sr);
        move |x| m.tick(x)
    });
    drive("gauge", {
        let mut m = sp1_dsp::machines::gauge::GaugeChannel::new(sr);
        move |x| m.tick(x)
    });
    drive("smithy", {
        let mut m = sp1_dsp::machines::smithy::SmithyChannel::new(sr);
        move |x| m.tick(x)
    });
    drive("forge", {
        let mut m = sp1_dsp::effects::forge::Forge::new(sr);
        move |x| m.tick(x)
    });
}
