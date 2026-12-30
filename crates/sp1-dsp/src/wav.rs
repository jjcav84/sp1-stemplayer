//! WAV io: f32 stereo reader and the SP-1 sector-aligned s16 writer.
use std::fs;
use crate::SR;

pub fn read_f32_wav(path: &str) -> Vec<[f32; 2]> {
    let raw = fs::read(path).expect("read wav");
    let mut pos = 12usize;
    let mut data_off = 0usize;
    let mut data_len = 0usize;
    while pos + 8 <= raw.len() {
        let id = &raw[pos..pos + 4];
        let sz = u32::from_le_bytes(raw[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if id == b"data" {
            data_off = pos + 8;
            data_len = sz;
            break;
        }
        pos += 8 + sz + (sz & 1);
    }
    let n = data_len / 8; // stereo f32 = 8 bytes/frame
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let b = data_off + i * 8;
        if b + 8 > raw.len() { break; }
        let l = f32::from_le_bytes(raw[b..b + 4].try_into().unwrap());
        let r = f32::from_le_bytes(raw[b + 4..b + 8].try_into().unwrap());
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
