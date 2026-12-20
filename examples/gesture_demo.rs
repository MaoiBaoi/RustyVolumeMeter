use std::f32::consts::TAU;
use std::fs::File;
use std::io::{BufWriter, Write};

use rustyvolumemeter_core::config::AppSettings;
use rustyvolumemeter_core::core::mixer_ui::{
    render_mixer_frame, AppAudioItem, MAX_VISIBLE_APPS, MIXER_APPS_TOP, MIXER_BAR_W,
    MIXER_MAX_CANVAS_H, MIXER_OX, MIXER_OY, MIXER_PILL_H_EXPANDED, MIXER_ROW_H, MIXER_SB_BOTTOM,
    MIXER_SB_CENTER_X, MIXER_SB_TOP, MIXER_W,
};
use rustyvolumemeter_core::core::{
    OsdEngine, BAR_H, BAR_X, BAR_Y, BG_H, BG_PAD, BG_W, CANVAS_H, CANVAS_W, PILL_W,
};

const W: i32 = 520;
const H: i32 = 340;
const FPS: usize = 25;
const TOTAL_FRAMES: usize = 216; // 8.64 s seamless loop
const CORNER_R: f32 = 22.0;

// Pill/mixer window placement inside 520x340 canvas (centered horizontally, room to expand down)
const MIXER_WIN_X: i32 = (W - MIXER_W) / 2; // 112
const MIXER_WIN_Y: i32 = 42;
// Align collapsed pill's top-left pixel EXACTLY with expanded mixer's pill top-left pixel!
// Mixer pill starts at (MIXER_WIN_X + MIXER_OX, MIXER_WIN_Y + MIXER_OY).
// Collapsed pill starts at (osd_x + (CANVAS_W - PILL_W)/2, osd_y + (CANVAS_H - PILL_H)/2).
const OSD_WIN_X: i32 = MIXER_WIN_X;
const OSD_WIN_Y: i32 = MIXER_WIN_Y; // Both have OX=24, OY=20!

const PILL_LEFT: f32 = (MIXER_WIN_X + MIXER_OX) as f32; // 136
const PILL_TOP: f32 = (MIXER_WIN_Y + MIXER_OY) as f32; // 62

fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
    }
}

fn sd_rounded_box(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn build_backdrop() -> (Vec<u32>, Vec<f32>) {
    let mut bg = vec![0xFF00_0000u32; (W * H) as usize];
    let mut mask = vec![0.0f32; (W * H) as usize];
    let hw = W as f32 * 0.5;
    let hh = H as f32 * 0.5;

    for y in 0..H {
        let fy = y as f32 / H as f32;
        for x in 0..W {
            let fx = x as f32 / W as f32;
            let idx = (y * W + x) as usize;
            let sd = sd_rounded_box(x as f32 - hw + 0.5, y as f32 - hh + 0.5, hw, hh, CORNER_R);
            mask[idx] = (0.75 - sd).clamp(0.0, 1.0);

            // Base dark studio slate
            let mut r = 13.0 + 9.0 * fy + 4.0 * fx;
            let mut g = 16.0 + 9.0 * fy + 2.0 * fx;
            let mut b = 26.0 + 16.0 * fy + 8.0 * fx;

            // Soft aurora orbs so LiquidGlass refraction & caustics pop richly
            let d1 = ((fx - 0.24) * 1.15).hypot(fy - 0.28);
            let o1 = (-d1 * d1 / 0.085).exp();
            r += o1 * 18.0;
            g += o1 * 68.0;
            b += o1 * 112.0;

            let d2 = ((fx - 0.78) * 1.10).hypot(fy - 0.36);
            let o2 = (-d2 * d2 / 0.095).exp();
            r += o2 * 96.0;
            g += o2 * 38.0;
            b += o2 * 108.0;

            let d3 = ((fx - 0.52) * 1.05).hypot(fy - 0.80);
            let o3 = (-d3 * d3 / 0.110).exp();
            r += o3 * 22.0;
            g += o3 * 64.0;
            b += o3 * 88.0;

            let d4 = ((fx - 0.20) * 1.25).hypot(fy - 0.74);
            let o4 = (-d4 * d4 / 0.060).exp();
            r += o4 * 62.0;
            g += o4 * 28.0;
            b += o4 * 78.0;

            // Subtle vignette
            let vx = (fx - 0.5) * 2.0;
            let vy = (fy - 0.5) * 2.0;
            let vig = (1.0 - (vx * vx * 0.14 + vy * vy * 0.16)).clamp(0.72, 1.0);
            r *= vig;
            g *= vig;
            b *= vig;

            let ir = r.round().clamp(0.0, 255.0) as u32;
            let ig = g.round().clamp(0.0, 255.0) as u32;
            let ib = b.round().clamp(0.0, 255.0) as u32;
            bg[idx] = 0xFF00_0000 | (ir << 16) | (ig << 8) | ib;
        }
    }
    (bg, mask)
}

fn crop_bg(scene: &[u32], x0: i32, y0: i32, bw: i32, bh: i32) -> Vec<u32> {
    let mut out = vec![0xFF141822u32; (bw * bh) as usize];
    for yy in 0..bh {
        let sy = (y0 + yy).clamp(0, H - 1);
        for xx in 0..bw {
            let sx = (x0 + xx).clamp(0, W - 1);
            out[(yy * bw + xx) as usize] = scene[(sy * W + sx) as usize];
        }
    }
    out
}

fn make_icon(kind: usize) -> (Vec<u32>, u32) {
    let sz = 40i32;
    let mut buf = vec![0u32; (sz * sz) as usize];
    let c = sz as f32 * 0.5;
    for y in 0..sz {
        for x in 0..sz {
            let px = x as f32 + 0.5 - c;
            let py = y as f32 + 0.5 - c;
            let dist = px.hypot(py);
            let idx = (y * sz + x) as usize;
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            match kind {
                0 => {
                    // Browser: cyan/blue globe ring
                    let outer = (19.0 - dist).clamp(0.0, 1.0);
                    if outer > 0.0 {
                        let t = (py + 19.0) / 38.0;
                        r = 26.0 + 18.0 * t;
                        g = 132.0 + 62.0 * (1.0 - t);
                        b = 248.0;
                        a = outer;
                        let ring = (1.6 - (dist - 10.5).abs()).clamp(0.0, 1.0);
                        let lat = (1.3 - (py.abs() - 0.0)).clamp(0.0, 1.0) * (11.5 - dist).clamp(0.0, 1.0);
                        let el = ((px / 5.5).powi(2) + (py / 10.5).powi(2)).sqrt();
                        let lon = (0.24 - (el - 1.0).abs()).clamp(0.0, 1.0) / 0.24;
                        let line = ring.max(lat * 0.85).max(lon * 0.85);
                        r = r * (1.0 - line) + 240.0 * line;
                        g = g * (1.0 - line) + 250.0 * line;
                        b = b * (1.0 - line) + 255.0 * line;
                    }
                }
                1 => {
                    // Discord-style blurple squircle with clean headset/chat emblem
                    let sd = sd_rounded_box(px, py, 17.5, 17.5, 7.5);
                    let outer = (0.8 - sd).clamp(0.0, 1.0);
                    if outer > 0.0 {
                        r = 88.0;
                        g = 101.0;
                        b = 242.0;
                        a = outer;
                        let body = (0.8 - sd_rounded_box(px, py + 0.5, 10.5, 7.0, 4.5)).clamp(0.0, 1.0);
                        let eye_l = (2.6 - (px + 4.0).hypot(py + 0.5)).clamp(0.0, 1.0);
                        let eye_r = (2.6 - (px - 4.0).hypot(py + 0.5)).clamp(0.0, 1.0);
                        let glyph = (body - eye_l.max(eye_r)).clamp(0.0, 1.0);
                        r = r * (1.0 - glyph) + 255.0 * glyph;
                        g = g * (1.0 - glyph) + 255.0 * glyph;
                        b = b * (1.0 - glyph) + 255.0 * glyph;
                    }
                }
                2 => {
                    // Music: emerald disc with 3 white sound arcs
                    let outer = (19.0 - dist).clamp(0.0, 1.0);
                    if outer > 0.0 {
                        r = 30.0;
                        g = 215.0;
                        b = 96.0;
                        a = outer;
                        let mut arc = 0.0f32;
                        for &(ry, rad, hw) in &[(-2.5f32, 11.0f32, 1.6f32), (2.0, 9.2, 1.4), (6.2, 7.4, 1.2)] {
                            if px.abs() < hw * 5.2 && py < ry + 3.0 {
                                let d = px.hypot(py - (ry + rad)) - rad;
                                let m = (hw - d.abs()).clamp(0.0, 1.0);
                                arc = arc.max(m);
                            }
                        }
                        r = r * (1.0 - arc) + 18.0 * arc;
                        g = g * (1.0 - arc) + 24.0 * arc;
                        b = b * (1.0 - arc) + 20.0 * arc;
                    }
                }
                3 => {
                    // Game / Studio app: crisp deep teal-steel squircle with play triangle
                    let sd = sd_rounded_box(px, py, 17.5, 17.5, 8.0);
                    let outer = (0.8 - sd).clamp(0.0, 1.0);
                    if outer > 0.0 {
                        let t = (px + py + 36.0) / 72.0;
                        r = 24.0 + 28.0 * t;
                        g = 52.0 + 58.0 * t;
                        b = 88.0 + 78.0 * t;
                        a = outer;
                        // Simple white rounded play button
                        if px >= -5.5 && px <= 8.5 {
                            let half = (8.5 - px) * 0.56;
                            let tri = (1.0 - (py.abs() - half).max(0.0)).clamp(0.0, 1.0)
                                * (px + 6.0).clamp(0.0, 1.0);
                            r = r * (1.0 - tri) + 236.0 * tri;
                            g = g * (1.0 - tri) + 246.0 * tri;
                            b = b * (1.0 - tri) + 255.0 * tri;
                        }
                    }
                }
                _ => {
                    // Wallpaper Engine (bottom row!): warm slate/gold diamond frame
                    let sd = sd_rounded_box(px, py, 17.5, 17.5, 7.5);
                    let outer = (0.8 - sd).clamp(0.0, 1.0);
                    if outer > 0.0 {
                        r = 44.0;
                        g = 52.0;
                        b = 76.0;
                        a = outer;
                        let diam = px.abs() + py.abs();
                        let rim = (1.7 - (diam - 10.5).abs()).clamp(0.0, 1.0);
                        let inner = (1.0 - (diam - 4.8).max(0.0)).clamp(0.0, 1.0);
                        let m = rim.max(inner * 0.9);
                        r = r * (1.0 - m) + 248.0 * m;
                        g = g * (1.0 - m) + 206.0 * m;
                        b = b * (1.0 - m) + 92.0 * m;
                    }
                }
            }
            if a > 0.0 {
                buf[idx] = ((a * 255.0).round().clamp(0.0, 255.0) as u32) << 24
                    | ((r.round().clamp(0.0, 255.0) as u32) << 16)
                    | ((g.round().clamp(0.0, 255.0) as u32) << 8)
                    | (b.round().clamp(0.0, 255.0) as u32);
            }
        }
    }
    (buf, sz as u32)
}

fn blend_layer(scene: &mut [u32], layer: &[u32], lw: i32, lh: i32, dx: i32, dy: i32, opacity: f32) {
    if opacity <= 0.002 {
        return;
    }
    for y in 0..lh {
        let sy = dy + y;
        if sy < 0 || sy >= H {
            continue;
        }
        for x in 0..lw {
            let sx = dx + x;
            if sx < 0 || sx >= W {
                continue;
            }
            let fg = layer[(y * lw + x) as usize];
            let fa = (((fg >> 24) & 0xFF) as f32 / 255.0) * opacity;
            if fa <= 0.002 {
                continue;
            }
            let di = (sy * W + sx) as usize;
            let bg = scene[di];
            let inv = 1.0 - fa;
            let r = (((bg >> 16) & 0xFF) as f32 * inv + ((fg >> 16) & 0xFF) as f32 * fa).round().clamp(0.0, 255.0) as u32;
            let g = (((bg >> 8) & 0xFF) as f32 * inv + ((fg >> 8) & 0xFF) as f32 * fa).round().clamp(0.0, 255.0) as u32;
            let b = ((bg & 0xFF) as f32 * inv + (fg & 0xFF) as f32 * fa).round().clamp(0.0, 255.0) as u32;
            scene[di] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
        }
    }
}

fn blend_pixel(scene: &mut [u32], x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
    if x < 0 || x >= W || y < 0 || y >= H || a <= 0.002 {
        return;
    }
    let a = a.clamp(0.0, 1.0);
    let idx = (y * W + x) as usize;
    let bg = scene[idx];
    let inv = 1.0 - a;
    let nr = (((bg >> 16) & 0xFF) as f32 * inv + r * a).round().clamp(0.0, 255.0) as u32;
    let ng = (((bg >> 8) & 0xFF) as f32 * inv + g * a).round().clamp(0.0, 255.0) as u32;
    let nb = ((bg & 0xFF) as f32 * inv + b * a).round().clamp(0.0, 255.0) as u32;
    scene[idx] = 0xFF00_0000 | (nr << 16) | (ng << 8) | nb;
}

#[allow(dead_code)]
fn draw_glow_seg(scene: &mut [u32], ax: f32, ay: f32, bx: f32, by: f32, r: f32, g: f32, b: f32, alpha: f32) {
    if alpha <= 0.004 {
        return;
    }
    let pad = 10.0;
    let min_x = (ax.min(bx) - pad).floor().max(0.0) as i32;
    let max_x = (ax.max(bx) + pad).ceil().min((W - 1) as f32) as i32;
    let min_y = (ay.min(by) - pad).floor().max(0.0) as i32;
    let max_y = (ay.max(by) + pad).ceil().min((H - 1) as f32) as i32;
    let vx = bx - ax;
    let vy = by - ay;
    let len2 = (vx * vx + vy * vy).max(1e-4);

    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let t = (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0);
            let dx = px - (ax + vx * t);
            let dy = py - (ay + vy * t);
            let d2 = dx * dx + dy * dy;
            if d2 < 64.0 {
                let glow = (-d2 / 14.0).exp() * 0.28 * alpha;
                let core = (-d2 / 2.2).exp() * 0.85 * alpha;
                let tot = glow + core;
                if tot > 0.004 {
                    let cr = r + (255.0 - r) * (core * 0.45);
                    let cg = g + (255.0 - g) * (core * 0.45);
                    let cb = b + (255.0 - b) * (core * 0.45);
                    blend_pixel(scene, x, y, cr, cg, cb, tot.min(0.95));
                }
            }
        }
    }
}

fn draw_ring(scene: &mut [u32], cx: f32, cy: f32, radius: f32, thick: f32, r: f32, g: f32, b: f32, alpha: f32) {
    if alpha <= 0.003 {
        return;
    }
    let pad = radius + thick + 3.0;
    let min_x = (cx - pad).floor().max(0.0) as i32;
    let max_x = (cx + pad).ceil().min((W - 1) as f32) as i32;
    let min_y = (cy - pad).floor().max(0.0) as i32;
    let max_y = (cy + pad).ceil().min((H - 1) as f32) as i32;
    for y in min_y..=max_y {
        let dy = y as f32 + 0.5 - cy;
        for x in min_x..=max_x {
            let dx = x as f32 + 0.5 - cx;
            let d = (dx.hypot(dy) - radius).abs();
            if d < thick + 1.5 {
                let cov = (1.0 - (d / thick)).clamp(0.0, 1.0);
                let halo = (-d * d / (thick * thick * 2.5)).exp() * 0.35;
                blend_pixel(scene, x, y, r, g, b, (cov * 0.85 + halo) * alpha);
            }
        }
    }
}

// Crisp anti-aliased arrow cursor pointing exactly at (cx, cy)
fn draw_cursor(scene: &mut [u32], cx: f32, cy: f32, scale: f32, opacity: f32) {
    if opacity <= 0.005 {
        return;
    }
    // Classic clean pointer polygon relative to tip (0,0)
    let pts: [(f32, f32); 7] = [
        (0.0, 0.0),
        (0.0, 16.2),
        (4.1, 12.6),
        (7.2, 18.8),
        (9.6, 17.6),
        (6.5, 11.5),
        (11.6, 11.3),
    ];
    let scaled: Vec<(f32, f32)> = pts.iter().map(|&(px, py)| (px * scale, py * scale)).collect();

    let min_x = (cx - 4.0).floor().max(0.0) as i32;
    let max_x = (cx + 16.0 * scale).ceil().min((W - 1) as f32) as i32;
    let min_y = (cy - 4.0).floor().max(0.0) as i32;
    let max_y = (cy + 24.0 * scale).ceil().min((H - 1) as f32) as i32;

    let poly_sd = |px: f32, py: f32| -> f32 {
        let mut inside = false;
        let mut min_d2 = f32::MAX;
        let n = scaled.len();
        let mut j = n - 1;
        for i in 0..n {
            let (ax, ay) = scaled[j];
            let (bx, by) = scaled[i];
            if ((ay > py) != (by > py)) && (px < (bx - ax) * (py - ay) / (by - ay + 1e-6) + ax) {
                inside = !inside;
            }
            let vx = bx - ax;
            let vy = by - ay;
            let t = (((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy + 1e-6)).clamp(0.0, 1.0);
            let dx = px - (ax + vx * t);
            let dy = py - (ay + vy * t);
            min_d2 = min_d2.min(dx * dx + dy * dy);
            j = i;
        }
        let d = min_d2.sqrt();
        if inside { -d } else { d }
    };

    for y in min_y..=max_y {
        let ly = y as f32 + 0.5 - cy;
        for x in min_x..=max_x {
            let lx = x as f32 + 0.5 - cx;
            // Soft shadow
            let sd_sh = poly_sd(lx - 1.2, ly - 1.8);
            if sd_sh < 3.5 {
                let s = (1.0 - sd_sh.max(-0.5) / 3.5).clamp(0.0, 1.0);
                blend_pixel(scene, x, y, 0.0, 0.0, 0.0, s * s * 0.42 * opacity);
            }
            // Crisp dark border + white fill
            let sd = poly_sd(lx, ly);
            if sd < 1.35 {
                let border_cov = (1.25 - sd).clamp(0.0, 1.0);
                let fill_cov = (0.15 - sd).clamp(0.0, 1.0);
                blend_pixel(scene, x, y, 16.0, 20.0, 30.0, border_cov * 0.92 * opacity);
                blend_pixel(scene, x, y, 252.0, 253.0, 255.0, fill_cov * opacity);
            }
        }
    }
}

fn master_knob_pos(vol: f32) -> (f32, f32) {
    let cap_w = 25.0f32;
    let cx = PILL_LEFT + BAR_X as f32 + cap_w * 0.5 + (MIXER_BAR_W as f32 - cap_w) * vol.clamp(0.0, 1.0);
    let cy = PILL_TOP + BAR_Y as f32 + BAR_H as f32 * 0.5;
    (cx, cy)
}

fn app_knob_pos(slot: usize, vol: f32) -> (f32, f32) {
    let cap_w = 22.0f32;
    let cx = PILL_LEFT + BAR_X as f32 + cap_w * 0.5 + (MIXER_BAR_W as f32 - cap_w) * vol.clamp(0.0, 1.0);
    let cy = PILL_TOP + MIXER_APPS_TOP as f32 + (slot as f32 + 0.5) * MIXER_ROW_H as f32;
    (cx, cy)
}

fn scrollbar_thumb_pos(scroll: usize, total_apps: usize) -> (f32, f32) {
    let max_scroll = total_apps.saturating_sub(MAX_VISIBLE_APPS);
    let track_h = (MIXER_SB_BOTTOM - MIXER_SB_TOP).max(40.0);
    let ratio = (MAX_VISIBLE_APPS as f32 / total_apps as f32).clamp(0.20, 1.0);
    let thumb_h = (track_h * ratio).max(20.0);
    let travel = (track_h - thumb_h).max(0.0);
    let frac = if max_scroll > 0 { scroll as f32 / max_scroll as f32 } else { 0.0 };
    (PILL_LEFT + MIXER_SB_CENTER_X, PILL_TOP + MIXER_SB_TOP + travel * frac + thumb_h * 0.5)
}

fn main() -> std::io::Result<()> {
    let out_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "frames.rgba".to_string());
    let file = File::create(&out_path)?;
    let mut writer = BufWriter::with_capacity(4 * 1024 * 1024, file);

    let (backdrop, round_mask) = build_backdrop();
    let pill_bg = crop_bg(&backdrop, OSD_WIN_X - BG_PAD, OSD_WIN_Y - BG_PAD, BG_W, BG_H);
    let mixer_bg = crop_bg(
        &backdrop,
        MIXER_WIN_X - BG_PAD,
        MIXER_WIN_Y - BG_PAD,
        MIXER_W + BG_PAD * 2,
        MIXER_MAX_CANVAS_H + BG_PAD * 2,
    );

    let mut settings = AppSettings::default();
    settings.gaming_mode = false;
    settings.disable_refraction = false;
    settings.live_blur_mode = false;
    settings.use_gpu = false;

    let mut engine = OsdEngine::new(settings);
    engine.set_background_from_pixels(&pill_bg);

    let master_vol = 0.72f32;
    let (mk_x, mk_y) = master_knob_pos(master_vol);

    let icons: Vec<(Vec<u32>, u32)> = (0..5).map(make_icon).collect();
    let mut apps = vec![
        AppAudioItem { pid: 1001, volume: 0.84, muted: false, icon_argb: Some(icons[0].0.clone()), icon_size: icons[0].1 },
        AppAudioItem { pid: 1002, volume: 1.00, muted: false, icon_argb: Some(icons[1].0.clone()), icon_size: icons[1].1 },
        AppAudioItem { pid: 1003, volume: 0.62, muted: false, icon_argb: Some(icons[2].0.clone()), icon_size: icons[2].1 },
        AppAudioItem { pid: 1004, volume: 0.90, muted: false, icon_argb: Some(icons[3].0.clone()), icon_size: icons[3].1 },
        AppAudioItem { pid: 1005, volume: 0.25, muted: false, icon_argb: Some(icons[4].0.clone()), icon_size: icons[4].1 },
    ];

    let mut mixer_buf = vec![0u32; (MIXER_W * MIXER_MAX_CANVAS_H) as usize];
    let mut rgba_frame = vec![0u8; (W * H * 4) as usize];

    // Circle gesture geometry centered right around the Master knob position!
    let circle_cx = mk_x;
    let circle_cy = mk_y + 12.0;
    let circle_rx = 56.0f32;
    let circle_ry = 44.0f32;
    let mut trail: Vec<(f32, f32, usize)> = Vec::new();

    let mut cur_x = mk_x;
    let mut cur_y = mk_y;
    let mut mixer_expand_t = 0.0f32;
    let mut mixer_fade = 1.0f32;
    let mut sb_hover = 0.0f32;
    let mut scroll_offset = 0usize;
    let mut active_row: Option<usize> = None;
    let mut orbit_anchor_x = mk_x;
    let mut orbit_anchor_y = mk_y;
    let mut mouse_nx = 0.0f32;
    let mut mouse_ny = 0.0f32;

    let circle_pos = |u: f32| -> (f32, f32) {
        let ang = -std::f32::consts::FRAC_PI_2 + u * 2.0 * TAU;
        let wobble = (u * 13.0).sin() * 2.6;
        (
            circle_cx + (circle_rx + wobble) * ang.cos(),
            circle_cy + (circle_ry - wobble * 0.6) * ang.sin(),
        )
    };

    let (row1_start_x, row1_y) = app_knob_pos(1, 1.00);
    let (row1_low_x, _) = app_knob_pos(1, 0.34);
    let (row1_end_x, _) = app_knob_pos(1, 0.68);
    let (sb_x, sb_top_y) = scrollbar_thumb_pos(0, apps.len());
    let (_, sb_bot_y) = scrollbar_thumb_pos(1, apps.len());
    // Outside-click dismiss spot ~64 px (1-2 cm) to the right of the expanded mixer box
    let click_out_x = PILL_LEFT + PILL_W as f32 + 64.0;
    let click_out_y = PILL_TOP + MIXER_PILL_H_EXPANDED as f32 * 0.5;

    let dt = 1.0f32 / FPS as f32;

    for f in 0..TOTAL_FRAMES {
        let mut scene = backdrop.clone();
        let mut cursor_op = 1.0f32;
        let mut cursor_scale = 1.0f32;
        let mut show_pill = false;
        let mut show_mixer = false;

        // 1. Cursor & Timeline choreography
        if f < 10 {
            let (sx, sy) = circle_pos(0.0);
            cur_x = sx;
            cur_y = sy;
            cursor_op = smoothstep(f as f32 / 8.0);
        } else if f < 42 {
            // Draw 2 smooth clockwise circles with sub-frame points so the trail is silky smooth
            let u_prev = if f == 10 { 0.0 } else { (f - 11) as f32 / 31.0 };
            let u_curr = (f - 10) as f32 / 31.0;
            for s in 1..=4 {
                let u = u_prev + (u_curr - u_prev) * (s as f32 / 4.0);
                let (px, py) = circle_pos(u);
                trail.push((px, py, f));
            }
            let (px, py) = circle_pos(u_curr);
            cur_x = px;
            cur_y = py;
        } else if f < 48 {
            // Settle right onto the Master knob position
            let t = ease_in_out_cubic((f - 42) as f32 / 5.0);
            let (sx, sy) = circle_pos(1.0);
            cur_x = sx + (mk_x - sx) * t;
            cur_y = sy + (mk_y - sy) * t;
        } else if f < 74 {
            // Real pill pops in directly under cursor with 50% slowed hopser tilt!
            if f == 48 {
                engine.show_volume(master_vol, false, 1);
                engine.gesture_hop_active = true;
                engine.fade_linear = 0.0;
                engine.hold_remaining_ms = 5000.0;
            }
            show_pill = true;
            cur_x = mk_x;
            cur_y = mk_y;
        } else if f < 82 {
            // Subtle right-click press + ripple on the pill
            show_pill = true;
            cur_x = mk_x;
            cur_y = mk_y;
            let rt = (f - 74) as f32 / 7.0;
            cursor_scale = if f < 78 { 0.88 } else { 1.0 };
            let _ = rt;
        } else if f < 100 {
            // Smooth expansion into real Per-App LiquidGlass mixer (synced orbit!)
            if f == 82 {
                orbit_anchor_x = cur_x;
                orbit_anchor_y = cur_y;
                mouse_nx = 0.0;
                mouse_ny = 0.0;
                mixer_fade = 1.0;
            }
            show_mixer = true;
            let diff = 1.0 - mixer_expand_t;
            mixer_expand_t += diff * 0.28;
            if mixer_expand_t > 0.992 {
                mixer_expand_t = 1.0;
            }
            cur_x = mk_x;
            cur_y = mk_y;
        } else if f < 114 {
            // Glide down to App Row 2 (Discord, 100%) knob
            show_mixer = true;
            mixer_expand_t = 1.0;
            let t = ease_in_out_cubic((f - 100) as f32 / 13.0);
            cur_x = mk_x + (row1_start_x - mk_x) * t;
            cur_y = mk_y + (row1_y - mk_y) * t;
        } else if f < 140 {
            // Grab and smoothly drag App Row 2 fader: 100% -> 34% -> 68%
            show_mixer = true;
            mixer_expand_t = 1.0;
            active_row = Some(2);
            cursor_scale = 0.90;
            let (target_vol, target_x) = if f < 126 {
                let t = ease_in_out_cubic((f - 114) as f32 / 11.0);
                (1.00 + (0.34 - 1.00) * t, row1_start_x + (row1_low_x - row1_start_x) * t)
            } else if f < 130 {
                (0.34, row1_low_x)
            } else {
                let t = ease_in_out_cubic((f - 130) as f32 / 9.0);
                (0.34 + (0.68 - 0.34) * t, row1_low_x + (row1_end_x - row1_low_x) * t)
            };
            apps[1].volume = target_vol;
            cur_x = target_x;
            cur_y = row1_y;
        } else if f < 152 {
            // Release knob & glide to scrollbar -> smooth hover swell!
            show_mixer = true;
            mixer_expand_t = 1.0;
            active_row = None;
            let t = ease_in_out_cubic((f - 140) as f32 / 11.0);
            cur_x = row1_end_x + (sb_x - row1_end_x) * t;
            cur_y = row1_y + (sb_top_y - row1_y) * t;
        } else if f < 174 {
            // Drag scrollbar smoothly down (reveals Wallpaper Engine at bottom!) & back
            show_mixer = true;
            mixer_expand_t = 1.0;
            cursor_scale = 0.90;
            if f < 160 {
                let t = ease_in_out_cubic((f - 152) as f32 / 7.0);
                cur_x = sb_x;
                cur_y = sb_top_y + (sb_bot_y - sb_top_y) * t;
                scroll_offset = if t > 0.45 { 1 } else { 0 };
            } else if f < 166 {
                cur_x = sb_x;
                cur_y = sb_bot_y;
                scroll_offset = 1;
            } else {
                let t = ease_in_out_cubic((f - 166) as f32 / 7.0);
                cur_x = sb_x;
                cur_y = sb_bot_y + (sb_top_y - sb_bot_y) * t;
                scroll_offset = if t < 0.55 { 1 } else { 0 };
            }
        } else if f < 188 {
            // Release scrollbar and glide to empty space ~1-2 cm right of the mixer card
            show_mixer = true;
            mixer_expand_t = 1.0;
            mixer_fade = 1.0;
            let t = ease_in_out_cubic((f as f32 - 174.0) / 13.0);
            cur_x = sb_x + (click_out_x - sb_x) * t;
            cur_y = sb_top_y + (click_out_y - sb_top_y) * t;
        } else if f < 204 {
            // Click into empty space -> immediate smooth fade-out of the entire card
            show_mixer = true;
            mixer_expand_t = 1.0;
            cur_x = click_out_x;
            cur_y = click_out_y;
            cursor_scale = if (188..193).contains(&f) { 0.86 } else { 1.0 };
            mixer_fade = (1.0 - smoothstep((f as f32 - 190.0) / 11.0)).max(0.0);
            cursor_op = (1.0 - smoothstep((f as f32 - 196.0) / 7.0)).max(0.0);
        } else {
            // Clean backdrop pause for seamless loop
            mixer_fade = 0.0;
            cursor_op = 0.0;
        }

        // Scrollbar hover target & smooth expansion
        let over_sb = f >= 148 && f < 176;
        let sb_target = if over_sb { 1.0 } else { 0.0 };
        sb_hover += (sb_target - sb_hover) * (1.0 - (-18.0 * dt).exp());

        // Relative glass parallax inside mixer (zero jump at f=82!)
        if show_mixer {
            let tnx = ((cur_x - orbit_anchor_x) / (PILL_W as f32 * 0.5) * 0.65).clamp(-0.9, 0.9);
            let tny = ((cur_y - orbit_anchor_y) / (MIXER_PILL_H_EXPANDED as f32 * 0.5) * 0.65).clamp(-0.9, 0.9);
            mouse_nx += (tnx - mouse_nx) * 0.22;
            mouse_ny += (tny - mouse_ny) * 0.22;
        }

        // Draw continuous luminous fading circle trail (zero joint hotspots)
        if trail.len() >= 2 {
            let min_x = (trail.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor() - 10.0).max(0.0) as i32;
            let max_x = (trail.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() + 10.0).min((W - 1) as f32) as i32;
            let min_y = (trail.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor() - 10.0).max(0.0) as i32;
            let max_y = (trail.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() + 10.0).min((H - 1) as f32) as i32;
            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let mut best_tot = 0.0f32;
                    let mut best_core = 0.0f32;
                    let mut best_t = 0.0f32;
                    for i in 1..trail.len() {
                        let (ax, ay, af) = trail[i - 1];
                        let (bx, by, bf) = trail[i];
                        let vx = bx - ax;
                        let vy = by - ay;
                        let len2 = (vx * vx + vy * vy).max(1e-4);
                        let t = (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0);
                        let dx = px - (ax + vx * t);
                        let dy = py - (ay + vy * t);
                        let d2 = dx * dx + dy * dy;
                        if d2 < 64.0 {
                            let seg_f = af as f32 + (bf as f32 - af as f32) * t;
                            let age = (f as f32 - seg_f).max(0.0);
                            let a = (1.0 - age / 28.0).clamp(0.0, 1.0);
                            if a > 0.008 {
                                let glow = (-d2 / 14.0).exp() * 0.28 * a * a;
                                let core = (-d2 / 2.2).exp() * 0.88 * a * a;
                                let tot = (glow + core).min(0.95);
                                if tot > best_tot {
                                    best_tot = tot;
                                    best_core = core;
                                    best_t = (i as f32 + t) / trail.len() as f32;
                                }
                            }
                        }
                    }
                    if best_tot > 0.004 {
                        let r0 = 34.0 + 124.0 * best_t;
                        let g0 = 216.0 - 94.0 * best_t;
                        let b0 = 255.0;
                        let cr = r0 + (255.0 - r0) * (best_core * 0.45);
                        let cg = g0 + (255.0 - g0) * (best_core * 0.45);
                        let cb = b0 + (255.0 - b0) * (best_core * 0.45);
                        blend_pixel(&mut scene, x, y, cr, cg, cb, best_tot);
                    }
                }
            }
        }

        // Step real OsdEngine physics deterministically (25 FPS -> dt = 0.04s)
        if show_pill || show_mixer {
            if show_pill {
                let hop_dt = if engine.gesture_hop_active { dt * 0.5 } else { dt };
                let target_decay = (-7.0 * hop_dt).exp();
                engine.target_pitch_deg *= target_decay;
                engine.target_yaw_deg *= target_decay;
                let tilt_lerp = 1.0 - (-16.0 * hop_dt).exp();
                engine.pitch_deg += (engine.target_pitch_deg - engine.pitch_deg) * tilt_lerp;
                engine.yaw_deg += (engine.target_yaw_deg - engine.yaw_deg) * tilt_lerp;
                engine.orbit_angle += engine.orbit_velocity * hop_dt;
                engine.orbit_velocity *= (-1.9 * hop_dt).exp();
                engine.pulse = (engine.pulse - hop_dt * 3.8).max(0.0);
                engine.fade_linear = (engine.fade_linear + dt * 6.0).min(1.0);
                engine.frame_dirty = true;
                engine.compose_frame_pixels();
                blend_layer(
                    &mut scene,
                    &engine.out_pixels,
                    CANVAS_W,
                    CANVAS_H,
                    OSD_WIN_X,
                    OSD_WIN_Y,
                    engine.fade_linear,
                );
            } else if show_mixer && mixer_fade > 0.002 {
                // Continue residual orbit velocity smoothly from pill!
                engine.orbit_angle += engine.orbit_velocity * dt;
                engine.orbit_velocity *= (-1.9 * dt).exp();
                engine.pulse = (engine.pulse - dt * 3.8).max(0.0);

                render_mixer_frame(
                    &mut mixer_buf,
                    &mixer_bg,
                    MIXER_W + BG_PAD * 2,
                    MIXER_MAX_CANVAS_H + BG_PAD * 2,
                    mixer_expand_t,
                    master_vol,
                    false,
                    engine.pulse,
                    mouse_nx,
                    mouse_ny,
                    engine.orbit_angle,
                    false,
                    false,
                    false,
                    &apps,
                    scroll_offset,
                    active_row,
                    sb_hover,
                );
                blend_layer(
                    &mut scene,
                    &mixer_buf,
                    MIXER_W,
                    MIXER_MAX_CANVAS_H,
                    MIXER_WIN_X,
                    MIXER_WIN_Y,
                    mixer_fade,
                );
            }
        }

        // Subtle right-click ripple ring on the pill
        if (74..85).contains(&f) {
            let rt = (f - 74) as f32 / 10.0;
            draw_ring(
                &mut scene,
                mk_x,
                mk_y,
                5.0 + 18.0 * smoothstep(rt),
                1.8,
                168.0,
                224.0,
                255.0,
                (1.0 - rt) * 0.90,
            );
        }

        // Subtle left-click pulse when grabbing App Row 2 fader
        if (114..122).contains(&f) {
            let rt = (f as f32 - 114.0) / 7.0;
            draw_ring(
                &mut scene,
                row1_start_x,
                row1_y,
                4.0 + 12.0 * smoothstep(rt),
                1.4,
                255.0,
                110.0,
                92.0,
                (1.0 - rt) * 0.72,
            );
        }

        // Crisp left-click ripple in empty space right of the box -> triggers dismiss fade-out
        if (188..199).contains(&f) {
            let rt = (f as f32 - 188.0) / 10.0;
            draw_ring(
                &mut scene,
                click_out_x,
                click_out_y,
                4.0 + 18.0 * smoothstep(rt),
                1.7,
                180.0,
                224.0,
                255.0,
                (1.0 - rt) * 0.90,
            );
        }

        // Draw crisp cursor arrow on top
        draw_cursor(&mut scene, cur_x, cur_y, cursor_scale, cursor_op);

        // Apply rounded-corner alpha mask and pack RGBA8888
        for i in 0..(W * H) as usize {
            let px = scene[i];
            let a = (round_mask[i] * 255.0).round().clamp(0.0, 255.0) as u8;
            let o = i * 4;
            if a == 0 {
                rgba_frame[o] = 0;
                rgba_frame[o + 1] = 0;
                rgba_frame[o + 2] = 0;
                rgba_frame[o + 3] = 0;
            } else {
                rgba_frame[o] = ((px >> 16) & 0xFF) as u8;
                rgba_frame[o + 1] = ((px >> 8) & 0xFF) as u8;
                rgba_frame[o + 2] = (px & 0xFF) as u8;
                rgba_frame[o + 3] = a;
            }
        }
        writer.write_all(&rgba_frame)?;
    }

    writer.flush()?;
    println!("Rendered {TOTAL_FRAMES} frames ({W}x{H} @ {FPS} FPS) -> {out_path}");
    Ok(())
}
