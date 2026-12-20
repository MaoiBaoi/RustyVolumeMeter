/// Pure-Rust decoder for multi-size hybrid DIB+PNG `.ico` files.
/// Extracts uncompressed 32bpp `BITMAPINFOHEADER` entries directly into
/// top-down `0xAARRGGBB` `u32` buffers (for Linux X11 `_NET_WM_ICON`, tests, etc.).

#[derive(Debug, Clone)]
pub struct DecodedIcoBitmap {
    pub width: u32,
    pub height: u32,
    pub argb: Vec<u32>,
}

pub fn decode_ico_dibs(ico: &[u8]) -> Vec<DecodedIcoBitmap> {
    if ico.len() < 6 {
        return Vec::new();
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || ico_type != 1 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for i in 0..count {
        let entry = 6 + i * 16;
        if entry + 16 > ico.len() {
            break;
        }
        let bytes_in_res = u32::from_le_bytes([
            ico[entry + 8],
            ico[entry + 9],
            ico[entry + 10],
            ico[entry + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            ico[entry + 12],
            ico[entry + 13],
            ico[entry + 14],
            ico[entry + 15],
        ]) as usize;
        if offset + bytes_in_res > ico.len() || bytes_in_res < 40 {
            continue;
        }
        let blob = &ico[offset..offset + bytes_in_res];
        // Skip PNG-compressed entries (e.g. 256x256); decode standard BITMAPINFOHEADER DIBs
        if blob.starts_with(b"\x89PNG") {
            continue;
        }
        let bi_size = u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]);
        let w = i32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as u32;
        let h_raw = i32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]);
        let bpp = u16::from_le_bytes([blob[14], blob[15]]);
        let compression = u32::from_le_bytes([blob[16], blob[17], blob[18], blob[19]]);
        let h = (h_raw / 2).unsigned_abs();
        if bi_size != 40 || bpp != 32 || compression != 0 || w == 0 || h == 0 {
            continue;
        }
        let xor_bytes = (w * h * 4) as usize;
        if 40 + xor_bytes > blob.len() {
            continue;
        }

        let mut argb = vec![0u32; (w * h) as usize];
        for y in 0..h as usize {
            let src_y = h as usize - 1 - y; // DIB XOR rows are bottom-up
            for x in 0..w as usize {
                let p = 40 + (src_y * w as usize + x) * 4;
                let b = blob[p] as u32;
                let g = blob[p + 1] as u32;
                let r = blob[p + 2] as u32;
                let a = blob[p + 3] as u32;
                argb[y * w as usize + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
        out.push(DecodedIcoBitmap {
            width: w,
            height: h,
            argb,
        });
    }
    out
}

/// Builds an EWMH `_NET_WM_ICON` payload (`[w, h, pixels..., w2, h2, pixels...]`)
/// formatted as platform `usize` (`c_ulong` on X11) words for `XChangeProperty(..., 32, ...)`.
pub fn build_net_wm_icon_words(ico: &[u8], preferred_sizes: &[u32]) -> Vec<usize> {
    let dibs = decode_ico_dibs(ico);
    let mut words = Vec::new();
    for bmp in dibs {
        if preferred_sizes.contains(&bmp.width) && bmp.width == bmp.height {
            words.push(bmp.width as usize);
            words.push(bmp.height as usize);
            words.extend(bmp.argb.into_iter().map(|px| px as usize));
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_icons_decode_cleanly_for_all_platforms() {
        for bytes in [
            include_bytes!("../../assets/volumemeter.ico").as_slice(),
            include_bytes!("../../assets/settings.ico").as_slice(),
        ] {
            let dibs = decode_ico_dibs(bytes);
            let widths: Vec<u32> = dibs.iter().map(|d| d.width).collect();
            assert_eq!(widths, vec![16, 24, 32, 48, 64, 128]);

            // Center pixel must be opaque; outer corner outside squircle must be transparent
            let b48 = dibs.iter().find(|d| d.width == 48).unwrap();
            assert_eq!((b48.argb[0] >> 24) & 0xFF, 0);
            assert_eq!((b48.argb[24 * 48 + 24] >> 24) & 0xFF, 255);

            // EWMH _NET_WM_ICON payload for [32, 48, 64]: (2 + 32^2) + (2 + 48^2) + (2 + 64^2) = 7430 words
            let words = build_net_wm_icon_words(bytes, &[32, 48, 64]);
            assert_eq!(words.len(), (2 + 32 * 32) + (2 + 48 * 48) + (2 + 64 * 64));
        }
    }
}

