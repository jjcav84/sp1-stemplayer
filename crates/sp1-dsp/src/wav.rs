//! WAV io: f32 stereo reader and the SP-1 sector-aligned s16 writer.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use std::fs;
use crate::SR;

/// Format-aware reader: parses the fmt chunk — PCM16, PCM24, and f32,
/// mono or stereo — and always returns stereo f32 frames.
pub fn read_f32_wav(path: &str) -> Vec<[f32; 2]> {
    let raw = fs::read(path).expect("read wav");
    let mut pos = 12usize;
    let mut data_off = 0usize;
    let mut data_len = 0usize;
    let (mut fmt_tag, mut channels, mut bits) = (0u16, 0u16, 0u16);
    while pos + 8 <= raw.len() {
        let id = &raw[pos..pos + 4];
        let sz = u32::from_le_bytes(raw[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if id == b"fmt " {
            fmt_tag = u16::from_le_bytes(raw[pos + 8..pos + 10].try_into().unwrap());
            channels = u16::from_le_bytes(raw[pos + 10..pos + 12].try_into().unwrap());
            bits = u16::from_le_bytes(raw[pos + 22..pos + 24].try_into().unwrap());
        }
        if id == b"data" {
            data_off = pos + 8;
            data_len = sz.min(raw.len().saturating_sub(data_off));
        }
        pos += 8 + sz + (sz & 1);
    }
    let ch = channels.max(1) as usize;
    let bytes_per_samp = (bits / 8).max(1) as usize;
    let frame_bytes = ch * bytes_per_samp;
    if fmt_tag == 0 || frame_bytes == 0 { return Vec::new(); }
    let n = data_len / frame_bytes;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let base = data_off + i * frame_bytes;
        let read_samp = |ci: usize| -> f32 {
            let b = base + ci * bytes_per_samp;
            if b + bytes_per_samp > raw.len() { return 0.0; }
            match (fmt_tag, bits) {
                (1, 16) => i16::from_le_bytes(raw[b..b + 2].try_into().unwrap()) as f32 / 32768.0,
                (1, 24) => {
                    let v = ((raw[b + 2] as i32) << 16) | ((raw[b + 1] as i32) << 8) | raw[b] as i32;
                    v as f32 / 8_388_608.0
                }
                (1, 8) => (raw[b] as f32 - 128.0) / 128.0,
                (3, 32) => f32::from_le_bytes(raw[b..b + 4].try_into().unwrap()),
                _ => 0.0,
            }
        };
        let l = read_samp(0);
        let r = if ch > 1 { read_samp(1) } else { l };
        out.push([l, r]);
    }
    out
}

pub fn write_s16_wav(path: &str, frames: &[[f32; 2]]) {
    // SP-1 player contract: `data` payload MUST start at byte 512 (sector-aligned reads).
    // layout: RIFF(12) + fmt(24) + PAD (8+460) + data-header(8) = 512
    let n = frames.len();
    let data_len = (n * 4) as u32;
    let pad_payload = 460u32;
    let header_len = 12 + 24 + 8 + pad_payload as usize + 8;
    assert_eq!(header_len, 512);
    let mut v = Vec::with_capacity(header_len + n * 4);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(4 + 24 + 8 + pad_payload + 8 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // pcm
    v.extend_from_slice(&2u16.to_le_bytes()); // stereo
    v.extend_from_slice(&(SR as u32).to_le_bytes());
    v.extend_from_slice(&(SR as u32 * 4).to_le_bytes());
    v.extend_from_slice(&4u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"PAD ");
    v.extend_from_slice(&pad_payload.to_le_bytes());
    v.extend_from_slice(&vec![0u8; pad_payload as usize]);
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for f in frames {
        let l = (f[0].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let r = (f[1].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        v.extend_from_slice(&l.to_le_bytes());
        v.extend_from_slice(&r.to_le_bytes());
    }
    fs::write(path, &v).expect("write wav");
}
