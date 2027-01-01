//! Scoped FTZ+DAZ guard for audio processing.
//!
//! nice-plug's process wrapper sets FTZ (bit 15 of x86 MXCSR) when built
//! with `unsafe_flush_denormals` — but FTZ only flushes denormal *results*.
//! Denormal *inputs* still incur the microcode assist unless DAZ (bit 6)
//! is also set. Measured on the x86_64 build host with recursive-filter
//! math fed pure-denormal input: 54x slowdown with no flags, 15x with FTZ
//! alone, 1x with FTZ+DAZ. clap-validator's process-audio-denormals test
//! warns past a 2x ratio, so FTZ alone cannot pass it.
//!
//! aarch64 needs no separate input flag: FPCR bit 24 (FZ) flushes denormal
//! inputs and outputs both, which nice-plug already covers — but entering
//! it here too costs nothing and keeps the plugin correct if the wrapper
//! feature is ever off.

use std::marker::PhantomData;

pub struct ScopedFtzDaz {
    #[allow(unused)]
    restore: Option<u64>,
    // the guard owns per-thread FP state — it must not move across threads
    _not_send_sync: PhantomData<*const ()>,
}

impl ScopedFtzDaz {
    pub fn enter() -> Self {
        #[cfg(target_feature = "sse")]
        {
            let mut mxcsr: u32 = 0;
            unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &mut mxcsr) };
            const FTZ: u32 = 1 << 15;
            const DAZ: u32 = 1 << 6;
            if mxcsr & (FTZ | DAZ) != (FTZ | DAZ) {
                unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &(mxcsr | FTZ | DAZ)) };
                return Self {
                    restore: Some(mxcsr as u64),
                    _not_send_sync: PhantomData,
                };
            }
        }
        #[cfg(all(target_arch = "aarch64", not(target_feature = "sse")))]
        {
            let mut fpcr: u64;
            unsafe { std::arch::asm!("mrs {}, fpcr", out(reg) fpcr) };
            const FZ: u64 = 1 << 24;
            if fpcr & FZ == 0 {
                unsafe { std::arch::asm!("msr fpcr, {}", in(reg) fpcr | FZ) };
                return Self {
                    restore: Some(fpcr),
                    _not_send_sync: PhantomData,
                };
            }
        }
        Self {
            restore: None,
            _not_send_sync: PhantomData,
        }
    }
}

impl Drop for ScopedFtzDaz {
    fn drop(&mut self) {
        if let Some(prev) = self.restore {
            #[cfg(target_feature = "sse")]
            unsafe {
                let v = prev as u32;
                std::arch::asm!("ldmxcsr [{}]", in(reg) &v)
            };
            #[cfg(all(target_arch = "aarch64", not(target_feature = "sse")))]
            unsafe {
                std::arch::asm!("msr fpcr, {}", in(reg) prev)
            };
        }
    }
}
