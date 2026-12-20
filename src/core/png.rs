use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

/// Writes a 32-bit ARGB (0xAARRGGBB) pixel buffer as a standard RGBA PNG file
/// without requiring external image crates or OS-specific encoders.
pub fn write_argb_png<P: AsRef<Path>>(path: P, width: u32, height: u32, argb: &[u32]) -> io::Result<()> {
    let mut raw = Vec::with_capacity((height * (1 + width * 4)) as usize);
    for y in 0..height as usize {
        raw.push(0); // filter type 0 (None)
        let row = &argb[y * width as usize..(y + 1) * width as usize];
        for &px in row {
            let a = ((px >> 24) & 0xFF) as u8;
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;
            raw.push(r);
            raw.push(g);
            raw.push(b);
            raw.push(a);
        }
    }

    let zlib = wrap_zlib_stored(&raw);
    let mut out = Vec::with_capacity(64 + zlib.len());
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type: RGBA
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // interlace
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);

    let mut file = File::create(path)?;
    file.write_all(&out)
}

fn write_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn wrap_zlib_stored(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + 32);
    out.push(0x78); // CMF: deflate, 32K window
    out.push(0x01); // FLG: no dict, check bits

    let mut pos = 0usize;
    while pos < raw.len() || (pos == 0 && raw.is_empty()) {
        let remain = raw.len() - pos;
        let block_len = remain.min(65535);
        let is_final = pos + block_len >= raw.len();
        out.push(if is_final { 0x01 } else { 0x00 });
        let len16 = block_len as u16;
        out.extend_from_slice(&len16.to_le_bytes());
        out.extend_from_slice(&(!len16).to_le_bytes());
        out.extend_from_slice(&raw[pos..pos + block_len]);
        pos += block_len;
        if raw.is_empty() {
            break;
        }
    }

    let adler = adler32(raw);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}
