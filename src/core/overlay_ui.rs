use crate::core::{sd_rounded_box, BAR_H, BAR_W, BAR_X, BAR_Y, PILL_H, PILL_W, SS};

/// Renders the recessed track groove, 8-stop spectrum bar, animated speaker icon,
/// and (optionally) percentage label directly into `pill_pixels` using pure-Rust 2x SS SDF.
pub fn draw_osd_foreground(
    pill_pixels: &mut [u32],
    muted: bool,
    display_vol: f32,
    pulse: f32,
    light_bg: bool,
    fill_w: i32,
) {
    draw_osd_foreground_opt(pill_pixels, muted, display_vol, pulse, light_bg, fill_w, true);
}

pub fn draw_osd_foreground_opt(
    pill_pixels: &mut [u32],
    muted: bool,
    display_vol: f32,
    pulse: f32,
    light_bg: bool,
    fill_w: i32,
    draw_text: bool,
) {
    let w = PILL_W * SS;
    let h = PILL_H * SS;
    let fg_color: u32 = if light_bg { 0xE416181E } else { 0xF0F6F8FF };
    let track_color: u32 = if light_bg { 0x26000000 } else { 0x34FFFFFF };

    // 1. Speaker icon (cone + sound waves or mute cross)
    draw_speaker_icon(
        pill_pixels,
        w,
        h,
        15.0,
        13.0,
        muted || display_vol <= 0.001,
        display_vol,
        pulse,
        fg_color,
    );

    // 2. Recessed track groove
    draw_rounded_rect_solid(
        pill_pixels,
        w,
        h,
        BAR_X as f32,
        BAR_Y as f32,
        BAR_W as f32,
        BAR_H as f32,
        BAR_H as f32 * 0.5,
        track_color,
    );

    // 3. Spectrum bar with exact 8-stop color blend
    if fill_w > 0 {
        let actual_w = fill_w.max(BAR_H) as f32;
        draw_spectrum_bar(
            pill_pixels,
            w,
            h,
            BAR_X as f32,
            BAR_Y as f32,
            actual_w,
            BAR_H as f32,
            BAR_H as f32 * 0.5,
            BAR_X as f32,
            (BAR_X + BAR_W) as f32,
        );
    }

    // 4. Right-aligned percentage or "Mute" label
    if draw_text {
        let label = if muted {
            "Mute".to_string()
        } else {
            format!("{}", (display_vol * 100.0).round() as i32)
        };
        let box_right = (PILL_W - 16) as f32;
        let center_y = PILL_H as f32 * 0.5;
        draw_vector_text_right(pill_pixels, w, h, &label, box_right, center_y, fg_color);
    }
}

#[inline]
pub(crate) fn blend_pixel_over(dst: &mut u32, r: f32, g: f32, b: f32, a_norm: f32) {
    if a_norm <= 0.002 {
        return;
    }
    let old = *dst;
    let oa = ((old >> 24) & 0xFF) as f32;
    if oa <= 0.5 {
        return;
    }
    let or = ((old >> 16) & 0xFF) as f32;
    let og = ((old >> 8) & 0xFF) as f32;
    let ob = (old & 0xFF) as f32;

    let inv = 1.0 - a_norm;
    let nr = (or * inv + r * a_norm).round().clamp(0.0, 255.0) as u32;
    let ng = (og * inv + g * a_norm).round().clamp(0.0, 255.0) as u32;
    let nb = (ob * inv + b * a_norm).round().clamp(0.0, 255.0) as u32;
    let na = (oa + (255.0 - oa) * a_norm * 0.45)
        .round()
        .clamp(0.0, 255.0) as u32;
    *dst = (na << 24) | (nr << 16) | (ng << 8) | nb;
}

pub(crate) fn draw_rounded_rect_solid(
    buf: &mut [u32],
    w: i32,
    h: i32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    rad: f32,
    argb: u32,
) {
    let inv_ss = 1.0 / SS as f32;
    let cx = rx + rw * 0.5;
    let cy = ry + rh * 0.5;
    let hw = rw * 0.5;
    let hh = rh * 0.5;
    let src_a = ((argb >> 24) & 0xFF) as f32 / 255.0;
    let sr = ((argb >> 16) & 0xFF) as f32;
    let sg = ((argb >> 8) & 0xFF) as f32;
    let sb = (argb & 0xFF) as f32;

    let min_x = (((rx - 1.5) * SS as f32).floor() as i32).max(0);
    let max_x = (((rx + rw + 1.5) * SS as f32).ceil() as i32).min(w - 1);
    let min_y = (((ry - 1.5) * SS as f32).floor() as i32).max(0);
    let max_y = (((ry + rh + 1.5) * SS as f32).ceil() as i32).min(h - 1);

    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let sd = sd_rounded_box(px - cx, py - cy, hw, hh, rad);
            if sd < 0.35 {
                let cov = ((0.28 - sd) / 0.56).clamp(0.0, 1.0);
                blend_pixel_over(&mut buf[row + x as usize], sr, sg, sb, src_a * cov);
            }
        }
    }
}

pub(crate) fn spectrum_gradient_color(t: f32) -> (f32, f32, f32) {
    const STOPS: [(f32, u32); 8] = [
        (0.000, 0xFF12D2FF),
        (0.380, 0xFF1C9EFF),
        (0.620, 0xFF1AD0CD),
        (0.740, 0xFFF6CA3A),
        (0.820, 0xFFFF9224),
        (0.890, 0xFFFF4C26),
        (0.945, 0xFFFF202E),
        (1.000, 0xFFF5142A),
    ];
    let t = t.clamp(0.0, 1.0);
    for pair in STOPS.windows(2) {
        let (t0, c0) = pair[0];
        let (t1, c1) = pair[1];
        if t <= t1 {
            let f = if (t1 - t0) > 1e-5 { (t - t0) / (t1 - t0) } else { 0.0 };
            let r0 = ((c0 >> 16) & 0xFF) as f32;
            let g0 = ((c0 >> 8) & 0xFF) as f32;
            let b0 = (c0 & 0xFF) as f32;
            let r1 = ((c1 >> 16) & 0xFF) as f32;
            let g1 = ((c1 >> 8) & 0xFF) as f32;
            let b1 = (c1 & 0xFF) as f32;
            return (r0 + (r1 - r0) * f, g0 + (g1 - g0) * f, b0 + (b1 - b0) * f);
        }
    }
    (245.0, 20.0, 42.0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_spectrum_bar(
    buf: &mut [u32],
    w: i32,
    h: i32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    rad: f32,
    grad_x0: f32,
    grad_x1: f32,
) {
    let inv_ss = 1.0 / SS as f32;
    let cx = rx + rw * 0.5;
    let cy = ry + rh * 0.5;
    let hw = rw * 0.5;
    let hh = rh * 0.5;
    let span = (grad_x1 - grad_x0).max(1.0);

    let min_x = (((rx - 1.5) * SS as f32).floor() as i32).max(0);
    let max_x = (((rx + rw + 1.5) * SS as f32).ceil() as i32).min(w - 1);
    let min_y = (((ry - 1.5) * SS as f32).floor() as i32).max(0);
    let max_y = (((ry + rh + 1.5) * SS as f32).ceil() as i32).min(h - 1);

    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let sd = sd_rounded_box(px - cx, py - cy, hw, hh, rad);
            if sd < 0.35 {
                let cov = ((0.28 - sd) / 0.56).clamp(0.0, 1.0);
                let (sr, sg, sb) = spectrum_gradient_color((px - grad_x0) / span);
                blend_pixel_over(&mut buf[row + x as usize], sr, sg, sb, cov);
            }
        }
    }
}

#[inline]
fn dist_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay + 1e-6)).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn draw_capsule_stroke(
    buf: &mut [u32],
    w: i32,
    h: i32,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    half_thick: f32,
    r: f32,
    g: f32,
    b: f32,
    a_norm: f32,
) {
    let pad = half_thick + 1.5;
    let min_x = (((ax.min(bx) - pad) * SS as f32).floor() as i32).max(0);
    let max_x = (((ax.max(bx) + pad) * SS as f32).ceil() as i32).min(w - 1);
    let min_y = (((ay.min(by) - pad) * SS as f32).floor() as i32).max(0);
    let max_y = (((ay.max(by) + pad) * SS as f32).ceil() as i32).min(h - 1);
    let inv_ss = 1.0 / SS as f32;

    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let d = dist_segment(px, py, ax, ay, bx, by) - half_thick;
            if d < 0.35 {
                let cov = ((0.28 - d) / 0.56).clamp(0.0, 1.0);
                blend_pixel_over(&mut buf[row + x as usize], r, g, b, a_norm * cov);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_arc_stroke(
    buf: &mut [u32],
    w: i32,
    h: i32,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    max_angle_rad: f32,
    half_thick: f32,
    r: f32,
    g: f32,
    b: f32,
    a_norm: f32,
) {
    let pad = half_thick + 1.5;
    let min_x = (((cx - rx - pad) * SS as f32).floor() as i32).max(0);
    let max_x = (((cx + rx + pad) * SS as f32).ceil() as i32).min(w - 1);
    let min_y = (((cy - ry - pad) * SS as f32).floor() as i32).max(0);
    let max_y = (((cy + ry + pad) * SS as f32).ceil() as i32).min(h - 1);
    let inv_ss = 1.0 / SS as f32;

    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let dy = py - cy;
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let dx = px - cx;
            let angle = (dy / ry.max(0.01)).atan2(dx / rx.max(0.01));
            let clamped = angle.clamp(-max_angle_rad, max_angle_rad);
            let ex = cx + rx * clamped.cos();
            let ey = cy + ry * clamped.sin();
            let d = ((px - ex).powi(2) + (py - ey).powi(2)).sqrt() - half_thick;
            if d < 0.35 {
                let cov = ((0.28 - d) / 0.56).clamp(0.0, 1.0);
                blend_pixel_over(&mut buf[row + x as usize], r, g, b, a_norm * cov);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_speaker_icon(
    buf: &mut [u32],
    w: i32,
    h: i32,
    x: f32,
    y: f32,
    muted: bool,
    volume: f32,
    pulse: f32,
    fg_color: u32,
) {
    let base_a = ((fg_color >> 24) & 0xFF) as f32 / 255.0;
    let a_norm = if muted { base_a * (145.0 / 255.0) } else { base_a };
    let r = ((fg_color >> 16) & 0xFF) as f32;
    let g = ((fg_color >> 8) & 0xFF) as f32;
    let b = (fg_color & 0xFF) as f32;

    // Speaker polygon points (closed 6-vertex cone)
    let pts = [
        (x + 1.5, y + 6.8),
        (x + 4.8, y + 6.8),
        (x + 8.8, y + 3.2),
        (x + 8.8, y + 14.8),
        (x + 4.8, y + 11.2),
        (x + 1.5, y + 11.2),
    ];

    let min_x = (((x + 0.5) * SS as f32).floor() as i32).max(0);
    let max_x = (((x + 10.0) * SS as f32).ceil() as i32).min(w - 1);
    let min_y = (((y + 2.0) * SS as f32).floor() as i32).max(0);
    let max_y = (((y + 16.0) * SS as f32).ceil() as i32).min(h - 1);
    let inv_ss = 1.0 / SS as f32;

    for py_i in min_y..=max_y {
        let py = py_i as f32 * inv_ss;
        let row = (py_i * w) as usize;
        for px_i in min_x..=max_x {
            let px = px_i as f32 * inv_ss;
            let mut inside = false;
            let mut min_d = f32::MAX;
            for i in 0..pts.len() {
                let (ax, ay) = pts[i];
                let (bx, by) = pts[(i + 1) % pts.len()];
                if ((ay > py) != (by > py))
                    && (px < (bx - ax) * (py - ay) / (by - ay + 1e-6) + ax)
                {
                    inside = !inside;
                }
                min_d = min_d.min(dist_segment(px, py, ax, ay, bx, by));
            }
            let sd = if inside { -min_d } else { min_d };
            if sd < 0.35 {
                let cov = ((0.28 - sd) / 0.56).clamp(0.0, 1.0);
                blend_pixel_over(&mut buf[row + px_i as usize], r, g, b, a_norm * cov);
            }
        }
    }

    if muted {
        draw_capsule_stroke(buf, w, h, x + 11.8, y + 6.8, x + 16.2, y + 11.2, 0.70, r, g, b, a_norm);
        draw_capsule_stroke(buf, w, h, x + 16.2, y + 6.8, x + 11.8, y + 11.2, 0.70, r, g, b, a_norm);
    } else {
        let wave_a = 220.0 / 255.0;
        let expand = pulse * 1.0;
        let rad_55 = 55.0f32.to_radians();
        if volume > 0.01 {
            let rx = 2.1;
            let ry = 3.2 + expand * 0.25;
            let cx = x + 9.5 + expand * 0.3 + rx;
            let cy = y + 5.8 - expand * 0.25 + ry;
            draw_arc_stroke(buf, w, h, cx, cy, rx, ry, rad_55, 0.70, r, g, b, wave_a);
        }
        if volume > 0.50 {
            let rx = 3.6;
            let ry = 5.4 + expand * 0.4;
            let cx = x + 10.6 + expand * 0.75 + rx;
            let cy = y + 3.6 - expand * 0.4 + ry;
            draw_arc_stroke(buf, w, h, cx, cy, rx, ry, rad_55, 0.70, r, g, b, wave_a);
        }
    }
}

pub(crate) fn draw_vector_text_right(
    buf: &mut [u32],
    w: i32,
    h: i32,
    text: &str,
    right_x: f32,
    center_y: f32,
    argb: u32,
) {
    let a = ((argb >> 24) & 0xFF) as f32 / 255.0;
    let r = ((argb >> 16) & 0xFF) as f32;
    let g = ((argb >> 8) & 0xFF) as f32;
    let b = (argb & 0xFF) as f32;

    let glyph_w = if text.len() >= 4 { 4.8f32 } else { 5.8f32 };
    let glyph_h = 9.2f32;
    let spacing = if text.len() >= 4 { 1.7f32 } else { 2.2f32 };
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return;
    }
    let total_w = chars.len() as f32 * glyph_w + (chars.len() as f32 - 1.0) * spacing;
    let start_x = right_x - total_w;
    let top_y = center_y - glyph_h * 0.5 - 0.3;

    for (i, &ch) in chars.iter().enumerate() {
        let gx = start_x + i as f32 * (glyph_w + spacing);
        draw_glyph(buf, w, h, ch, gx, top_y, glyph_w, glyph_h, r, g, b, a);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glyph(
    buf: &mut [u32],
    w: i32,
    h: i32,
    ch: char,
    gx: f32,
    gy: f32,
    gw: f32,
    gh: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) {
    let thick = 0.62f32;
    // Normalized [0..1] polyline segments for crisp modern sans-serif glyphs
    let segs: &[((f32, f32), (f32, f32))] = match ch {
        '0' => &[
            ((0.20, 0.05), (0.80, 0.05)),
            ((0.80, 0.05), (0.95, 0.22)),
            ((0.95, 0.22), (0.95, 0.78)),
            ((0.95, 0.78), (0.80, 0.95)),
            ((0.80, 0.95), (0.20, 0.95)),
            ((0.20, 0.95), (0.05, 0.78)),
            ((0.05, 0.78), (0.05, 0.22)),
            ((0.05, 0.22), (0.20, 0.05)),
        ],
        '1' => &[
            ((0.22, 0.22), (0.58, 0.05)),
            ((0.58, 0.05), (0.58, 0.95)),
            ((0.22, 0.95), (0.92, 0.95)),
        ],
        '2' => &[
            ((0.08, 0.22), (0.26, 0.05)),
            ((0.26, 0.05), (0.76, 0.05)),
            ((0.76, 0.05), (0.94, 0.22)),
            ((0.94, 0.22), (0.94, 0.40)),
            ((0.94, 0.40), (0.06, 0.95)),
            ((0.06, 0.95), (0.96, 0.95)),
        ],
        '3' => &[
            ((0.10, 0.14), (0.30, 0.05)),
            ((0.30, 0.05), (0.78, 0.05)),
            ((0.78, 0.05), (0.94, 0.20)),
            ((0.94, 0.20), (0.94, 0.36)),
            ((0.94, 0.36), (0.76, 0.49)),
            ((0.38, 0.49), (0.76, 0.49)),
            ((0.76, 0.49), (0.95, 0.63)),
            ((0.95, 0.63), (0.95, 0.80)),
            ((0.95, 0.80), (0.76, 0.95)),
            ((0.76, 0.95), (0.26, 0.95)),
            ((0.26, 0.95), (0.08, 0.84)),
        ],
        '4' => &[
            ((0.74, 0.95), (0.74, 0.05)),
            ((0.74, 0.05), (0.05, 0.66)),
            ((0.05, 0.66), (0.96, 0.66)),
        ],
        '5' => &[
            ((0.90, 0.05), (0.12, 0.05)),
            ((0.12, 0.05), (0.10, 0.46)),
            ((0.10, 0.46), (0.76, 0.46)),
            ((0.76, 0.46), (0.94, 0.60)),
            ((0.94, 0.60), (0.94, 0.81)),
            ((0.94, 0.81), (0.76, 0.95)),
            ((0.76, 0.95), (0.24, 0.95)),
            ((0.24, 0.95), (0.08, 0.84)),
        ],
        '6' => &[
            ((0.84, 0.14), (0.68, 0.05)),
            ((0.68, 0.05), (0.26, 0.05)),
            ((0.26, 0.05), (0.06, 0.25)),
            ((0.06, 0.25), (0.06, 0.80)),
            ((0.06, 0.80), (0.24, 0.95)),
            ((0.24, 0.95), (0.78, 0.95)),
            ((0.78, 0.95), (0.95, 0.80)),
            ((0.95, 0.80), (0.95, 0.60)),
            ((0.95, 0.60), (0.78, 0.47)),
            ((0.78, 0.47), (0.06, 0.47)),
        ],
        '7' => &[
            ((0.06, 0.05), (0.95, 0.05)),
            ((0.95, 0.05), (0.36, 0.95)),
        ],
        '8' => &[
            ((0.24, 0.05), (0.76, 0.05)),
            ((0.76, 0.05), (0.92, 0.20)),
            ((0.92, 0.20), (0.92, 0.36)),
            ((0.92, 0.36), (0.76, 0.48)),
            ((0.76, 0.48), (0.24, 0.48)),
            ((0.24, 0.48), (0.08, 0.36)),
            ((0.08, 0.36), (0.08, 0.20)),
            ((0.08, 0.20), (0.24, 0.05)),
            ((0.24, 0.48), (0.06, 0.62)),
            ((0.06, 0.62), (0.06, 0.80)),
            ((0.06, 0.80), (0.24, 0.95)),
            ((0.24, 0.95), (0.76, 0.95)),
            ((0.76, 0.95), (0.94, 0.80)),
            ((0.94, 0.80), (0.94, 0.62)),
            ((0.94, 0.62), (0.76, 0.48)),
        ],
        '9' => &[
            ((0.14, 0.86), (0.30, 0.95)),
            ((0.30, 0.95), (0.74, 0.95)),
            ((0.74, 0.95), (0.94, 0.76)),
            ((0.94, 0.76), (0.94, 0.22)),
            ((0.94, 0.22), (0.76, 0.05)),
            ((0.76, 0.05), (0.24, 0.05)),
            ((0.24, 0.05), (0.06, 0.22)),
            ((0.06, 0.22), (0.06, 0.41)),
            ((0.06, 0.41), (0.24, 0.54)),
            ((0.24, 0.54), (0.94, 0.54)),
        ],
        'M' => &[
            ((0.06, 0.95), (0.06, 0.05)),
            ((0.06, 0.05), (0.50, 0.56)),
            ((0.50, 0.56), (0.94, 0.05)),
            ((0.94, 0.05), (0.94, 0.95)),
        ],
        't' => &[
            ((0.46, 0.08), (0.46, 0.84)),
            ((0.46, 0.84), (0.64, 0.95)),
            ((0.64, 0.95), (0.86, 0.95)),
            ((0.16, 0.34), (0.82, 0.34)),
        ],
        'e' => &[
            ((0.10, 0.62), (0.90, 0.62)),
            ((0.90, 0.62), (0.90, 0.44)),
            ((0.90, 0.44), (0.72, 0.32)),
            ((0.72, 0.32), (0.28, 0.32)),
            ((0.28, 0.32), (0.10, 0.46)),
            ((0.10, 0.46), (0.10, 0.80)),
            ((0.10, 0.80), (0.28, 0.95)),
            ((0.28, 0.95), (0.84, 0.95)),
        ],
        'A' => &[
            ((0.06, 0.95), (0.50, 0.05)),
            ((0.50, 0.05), (0.94, 0.95)),
            ((0.20, 0.64), (0.80, 0.64)),
        ],
        'u' => &[
            ((0.10, 0.34), (0.10, 0.80)),
            ((0.10, 0.80), (0.28, 0.95)),
            ((0.28, 0.95), (0.72, 0.95)),
            ((0.72, 0.95), (0.90, 0.80)),
            ((0.90, 0.34), (0.90, 0.95)),
        ],
        's' => &[
            ((0.88, 0.40), (0.72, 0.32)),
            ((0.72, 0.32), (0.28, 0.32)),
            ((0.28, 0.32), (0.12, 0.44)),
            ((0.12, 0.44), (0.12, 0.54)),
            ((0.12, 0.54), (0.88, 0.68)),
            ((0.88, 0.68), (0.88, 0.83)),
            ((0.88, 0.83), (0.72, 0.95)),
            ((0.72, 0.95), (0.28, 0.95)),
            ((0.28, 0.95), (0.10, 0.85)),
        ],
        _ => &[],
    };

    for &((ax, ay), (bx, by)) in segs {
        draw_capsule_stroke(
            buf,
            w,
            h,
            gx + ax * gw,
            gy + ay * gh,
            gx + bx * gw,
            gy + by * gh,
            thick,
            r,
            g,
            b,
            a,
        );
    }
}
