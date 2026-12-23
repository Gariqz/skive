//! Minimal deterministic pure-Rust PNG encoder (uncompressed DEFLATE blocks + Adler-32 + CRC-32).
//! Compiled only under `#[cfg(feature = "proof")]` — zero WIC, zero external crates.

use std::path::Path;

pub fn write_pbgra_png(path: &Path, w: u32, h: u32, pbgra: &[u8]) -> Result<(), String> {
    let row_bytes = (w as usize) * 4;
    if pbgra.len() < row_bytes * (h as usize) {
        return Err("PNG input buffer smaller than dimensions".to_string());
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    // Build filtered scanlines (filter byte 0 + straight RGBA pixels).
    let mut raw = Vec::with_capacity((row_bytes + 1) * (h as usize));
    for y in 0..h as usize {
        raw.push(0u8); // Filter type None
        let row = &pbgra[y * row_bytes..(y + 1) * row_bytes];
        for px in row.chunks_exact(4) {
            let b = px[0];
            let g = px[1];
            let r = px[2];
            let a = px[3];
            if a == 0 {
                raw.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                raw.extend_from_slice(&[r, g, b, 255]);
            } else {
                // Un-premultiply for standard straight-alpha PNG viewers.
                let af = a as f32 / 255.0;
                raw.push((r as f32 / af).round().clamp(0.0, 255.0) as u8);
                raw.push((g as f32 / af).round().clamp(0.0, 255.0) as u8);
                raw.push((b as f32 / af).round().clamp(0.0, 255.0) as u8);
                raw.push(a);
            }
        }
    }

    let zlib = zlib_store(&raw);
    let mut out = Vec::with_capacity(64 + zlib.len());
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);

    std::fs::write(path, &out).map_err(|e| format!("write PNG {}: {e}", path.display()))
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 6 + (data.len() / 65_535 + 1) * 5);
    out.extend_from_slice(&[0x78, 0x01]); // CMF/FLG (no compression, valid check bits)

    let mut offset = 0usize;
    while offset < data.len() || (data.is_empty() && offset == 0) {
        let end = (offset + 65_535).min(data.len());
        let is_last = end >= data.len();
        let len = (end - offset) as u16;
        out.push(if is_last { 0x01 } else { 0x00 });
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(&data[offset..end]);
        offset = end;
        if data.is_empty() {
            break;
        }
    }

    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    crc = crc32_update(crc, tag);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for chunk in data.chunks(5_552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= MOD;
        s2 %= MOD;
    }
    (s2 << 16) | s1
}
