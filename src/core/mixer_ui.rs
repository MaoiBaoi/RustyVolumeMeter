use crate::core::overlay_ui::{
    blend_pixel_over, draw_rounded_rect_solid, draw_speaker_icon, draw_spectrum_bar,
    draw_vector_text_right,
};
use crate::core::{
    box_blur_h, box_blur_v, liquid_caustic_spectrum, render_liquid_glass_capsule_knob,
    rounded_box_gradient, sd_rounded_box, BAR_H, BAR_W, BAR_X, BAR_Y, BG_PAD, PILL_H, PILL_W, SS,
};

pub const MAX_VISIBLE_APPS: usize = 4;
pub const MIXER_W: i32 = crate::core::CANVAS_W; // 296
pub const MIXER_OX: i32 = (MIXER_W - PILL_W) / 2; // 24
pub const MIXER_OY: i32 = 20;
pub const MIXER_ROW_H: i32 = 38;
pub const MIXER_DIVIDER_Y: i32 = PILL_H + 5; // relative to pill top (49)
pub const MIXER_APPS_TOP: i32 = MIXER_DIVIDER_Y + 9; // relative to pill top (58)
pub const MIXER_PILL_H_EXPANDED: i32 = MIXER_APPS_TOP + (MAX_VISIBLE_APPS as i32) * MIXER_ROW_H + 10; // 220
pub const MIXER_MAX_CANVAS_H: i32 = MIXER_OY + MIXER_PILL_H_EXPANDED + 18; // 258
pub const MIXER_BAR_W: i32 = BAR_W; // 148 — exact 1:1 match with collapsed pill bar width
pub const MIXER_SB_TOP: f32 = MIXER_APPS_TOP as f32 + 16.0;
pub const MIXER_SB_BOTTOM: f32 = MIXER_PILL_H_EXPANDED as f32 - 30.0;
pub const MIXER_SB_CENTER_X: f32 = PILL_W as f32 - 6.75;

#[derive(Clone, Debug)]
pub struct AppAudioItem {
    pub pid: u32,
    pub volume: f32,
    pub muted: bool,
    /// Optional straight-alpha ARGB8888 square icon bitmap (`size * size`).
    pub icon_argb: Option<Vec<u32>>,
    pub icon_size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerHit {
    Outside,
    /// Mute icon click on row (`0` = Master, `1..=4` = visible app slot).
    RowIcon(usize),
    /// Slider bar/knob drag on row (`0` = Master, `1..=4` = visible app slot).
    RowBar(usize),
    /// Anywhere else inside the expanded bubble (scroll wheel works everywhere here).
    Body,
}

pub fn hit_test_mixer(
    client_x: i32,
    client_y: i32,
    pill_h: i32,
    visible_apps: usize,
) -> MixerHit {
    let px = client_x as f32 - MIXER_OX as f32;
    let py = client_y as f32 - MIXER_OY as f32;
    if px < -2.0 || px > PILL_W as f32 + 2.0 || py < -2.0 || py > pill_h as f32 + 2.0 {
        return MixerHit::Outside;
    }

    // Master row (row 0)
    if py >= 0.0 && py <= PILL_H as f32 {
        if px < BAR_X as f32 - 4.0 {
            return MixerHit::RowIcon(0);
        }
        if px <= (BAR_X + MIXER_BAR_W) as f32 + 12.0 {
            return MixerHit::RowBar(0);
        }
        return MixerHit::Body;
    }

    // App rows (1..=visible_apps)
    if visible_apps > 0 && py >= MIXER_APPS_TOP as f32 {
        let rel = py - MIXER_APPS_TOP as f32;
        let idx = (rel / MIXER_ROW_H as f32).floor() as usize;
        if idx < visible_apps && idx < MAX_VISIBLE_APPS {
            let row_slot = idx + 1;
            if px < BAR_X as f32 - 4.0 {
                return MixerHit::RowIcon(row_slot);
            }
            if px <= (BAR_X + MIXER_BAR_W) as f32 + 12.0 {
                return MixerHit::RowBar(row_slot);
            }
        }
    }

    MixerHit::Body
}

pub fn volume_for_mixer_x(client_x: i32, is_master: bool) -> f32 {
    let px = client_x as f32 - MIXER_OX as f32;
    let cap_w = if is_master { 25.0 } else { 22.0 };
    let half_cap = cap_w * 0.5;
    let usable = (MIXER_BAR_W as f32 - cap_w).max(1.0);
    ((px - BAR_X as f32 - half_cap) / usable).clamp(0.0, 1.0)
}

/// Returns true when the cursor is hovering/clicking the scrollbar grab zone.
pub fn is_over_scrollbar(client_x: i32, client_y: i32, pill_h: i32, total_apps: usize) -> bool {
    if total_apps <= MAX_VISIBLE_APPS || pill_h <= MIXER_APPS_TOP + 54 {
        return false;
    }
    let px = client_x as f32 - MIXER_OX as f32;
    let py = client_y as f32 - MIXER_OY as f32;
    px >= PILL_W as f32 - 15.0
        && px <= PILL_W as f32 + 1.0
        && py >= MIXER_SB_TOP - 6.0
        && py <= MIXER_SB_BOTTOM + 6.0
}

/// Maps a client Y position along the mixer scrollbar track to the scroll row index.
pub fn scroll_index_for_mixer_y(client_y: i32, total_apps: usize) -> usize {
    let max_scroll = total_apps.saturating_sub(MAX_VISIBLE_APPS);
    if max_scroll == 0 {
        return 0;
    }
    let py = client_y as f32 - MIXER_OY as f32;
    let track_h = (MIXER_SB_BOTTOM - MIXER_SB_TOP).max(40.0);
    let ratio = (MAX_VISIBLE_APPS as f32 / total_apps as f32).clamp(0.20, 1.0);
    let thumb_h = (track_h * ratio).max(20.0);
    let travel = (track_h - thumb_h).max(1.0);
    let frac = ((py - (MIXER_SB_TOP + thumb_h * 0.5)) / travel).clamp(0.0, 1.0);
    (frac * max_scroll as f32).round() as usize
}

/// Target expanded mixer height tailored to the actual number of app rows (capped at 4 visible).
pub fn mixer_expanded_height_for_apps(app_count: usize) -> i32 {
    let shown = app_count.min(MAX_VISIBLE_APPS) as i32;
    if shown == 0 {
        PILL_H
    } else {
        MIXER_APPS_TOP + shown * MIXER_ROW_H + 10
    }
}

#[allow(clippy::too_many_arguments)]
/// Reusable scratch & blurred-backdrop cache so live-blur mixer updates avoid per-frame
/// heap allocations and skip redundant blur passes when the background hasn't changed.
#[derive(Default)]
pub struct MixerBlurCache {
    tmp: Vec<u32>,
    blurred: Vec<u32>,
    prev_bg_src: Vec<u32>,
    prev_bg_w: i32,
    prev_bg_h: i32,
    prev_blur_h: i32,
    prev_live_blur: bool,
    prev_pill_h: i32,
    bg_luma: f32,
    locked_light_bg: Option<bool>,
    valid: bool,
    pill_buf: Vec<u32>,
    knob_buf: Vec<u32>,
    skip_text: bool,
    last_light_bg: bool,
}

impl MixerBlurCache {
    pub fn set_locked_light_bg(&mut self, locked: Option<bool>) {
        self.locked_light_bg = locked;
    }

    pub fn set_skip_text(&mut self, skip: bool) {
        self.skip_text = skip;
    }

    pub fn last_light_bg(&self) -> bool {
        self.last_light_bg
    }

    pub fn pill_pixels(&self) -> &[u32] {
        &self.pill_buf
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_mixer_frame(
    out_pixels: &mut [u32],
    bg_src: &[u32],
    bg_w: i32,
    bg_h: i32,
    expand_t: f32,
    master_vol: f32,
    master_muted: bool,
    pulse: f32,
    mouse_nx: f32,
    mouse_ny: f32,
    base_orbit: f32,
    gaming_mode: bool,
    disable_refraction: bool,
    live_blur_mode: bool,
    apps: &[AppAudioItem],
    scroll_offset: usize,
    active_row: Option<usize>,
    scrollbar_hover: f32,
) -> i32 {
    let mut cache = MixerBlurCache::default();
    render_mixer_frame_cached(
        &mut cache,
        out_pixels,
        bg_src,
        bg_w,
        bg_h,
        expand_t,
        master_vol,
        master_muted,
        pulse,
        mouse_nx,
        mouse_ny,
        base_orbit,
        gaming_mode,
        disable_refraction,
        live_blur_mode,
        apps,
        scroll_offset,
        active_row,
        scrollbar_hover,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_mixer_frame_cached(
    cache: &mut MixerBlurCache,
    out_pixels: &mut [u32],
    bg_src: &[u32],
    bg_w: i32,
    bg_h: i32,
    expand_t: f32,
    master_vol: f32,
    master_muted: bool,
    pulse: f32,
    mouse_nx: f32,
    mouse_ny: f32,
    base_orbit: f32,
    gaming_mode: bool,
    disable_refraction: bool,
    live_blur_mode: bool,
    apps: &[AppAudioItem],
    scroll_offset: usize,
    active_row: Option<usize>,
    scrollbar_hover: f32,
) -> i32 {
    let t = expand_t.clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - t).powi(3);
    let target_h = mixer_expanded_height_for_apps(apps.len());
    let pill_h = (PILL_H as f32 + (target_h - PILL_H) as f32 * ease)
        .round()
        .clamp(PILL_H as f32, target_h as f32) as i32;

    if !cache.skip_text {
        out_pixels.fill(0);
    }

    // Prepare blurred background & estimate luminance (only re-blur when source changed).
    // Note: blur_h already covers the FULL expanded target_h, so do NOT rebuild per pill_h frame.
    let bg_count = (bg_w * bg_h) as usize;
    let blur_h = (BG_PAD + MIXER_OY + target_h + BG_PAD).min(bg_h);
    let mut bg_luma = 0.25f32;
    let has_blur = if !gaming_mode && bg_src.len() == bg_count {
        let blur_count = (bg_w * blur_h) as usize;
        let need_rebuild = !cache.valid
            || cache.prev_bg_w != bg_w
            || cache.prev_bg_h != bg_h
            || cache.prev_blur_h != blur_h
            || cache.prev_live_blur != live_blur_mode
            || cache.prev_bg_src.len() != blur_count
            || cache.prev_bg_src.as_slice() != &bg_src[..blur_count];
        if need_rebuild {
            if cache.tmp.len() != blur_count {
                cache.tmp.resize(blur_count, 0);
            }
            if cache.blurred.len() != blur_count {
                cache.blurred.resize(blur_count, 0);
            }
            if cache.prev_bg_src.len() != blur_count {
                cache.prev_bg_src.resize(blur_count, 0);
            }
            cache.prev_bg_src.copy_from_slice(&bg_src[..blur_count]);
            // Match core/mod.rs exact blur radii (3+2 live blur, 6+4 static blur)
            let (r1, r2) = if live_blur_mode { (3, 2) } else { (6, 4) };
            box_blur_h(&bg_src[..blur_count], &mut cache.tmp, bg_w, blur_h, r1);
            box_blur_v(&cache.tmp, &mut cache.blurred, bg_w, blur_h, r1);
            box_blur_h(&cache.blurred, &mut cache.tmp, bg_w, blur_h, r2);
            box_blur_v(&cache.tmp, &mut cache.blurred, bg_w, blur_h, r2);

            let mut sum = 0.0f32;
            let mut cnt = 0usize;
            for yy in (BG_PAD + MIXER_OY..BG_PAD + MIXER_OY + pill_h).step_by(6) {
                if yy >= blur_h {
                    break;
                }
                for xx in (BG_PAD + MIXER_OX..BG_PAD + MIXER_OX + PILL_W).step_by(6) {
                    if xx >= bg_w {
                        break;
                    }
                    let px = cache.blurred[(yy * bg_w + xx) as usize];
                    let r = ((px >> 16) & 0xFF) as f32;
                    let g = ((px >> 8) & 0xFF) as f32;
                    let b = (px & 0xFF) as f32;
                    sum += (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
                    cnt += 1;
                }
            }
            cache.bg_luma = if cnt > 0 { sum / cnt as f32 } else { 0.25 };
            cache.prev_bg_w = bg_w;
            cache.prev_bg_h = bg_h;
            cache.prev_blur_h = blur_h;
            cache.prev_live_blur = live_blur_mode;
            cache.prev_pill_h = pill_h;
            cache.valid = true;
        }
        bg_luma = cache.bg_luma;
        true
    } else {
        false
    };
    let blurred: Option<&[u32]> = if has_blur {
        Some(cache.blurred.as_slice())
    } else {
        None
    };

    let light_bg = cache.locked_light_bg.unwrap_or(bg_luma > 0.52);
    cache.last_light_bg = light_bg && !gaming_mode;
    let skip_text = cache.skip_text;
    let knob_scratch = &mut cache.knob_buf;
    let knob_pitch = mouse_ny * 0.4;
    let knob_yaw = mouse_nx * 0.4;
    let pw = PILL_W * SS;
    let ph = pill_h * SS;
    let pill_len = (pw * ph) as usize;
    if cache.pill_buf.len() != pill_len {
        cache.pill_buf.resize(pill_len, 0);
    } else {
        cache.pill_buf.fill(0);
    }
    let pill = &mut cache.pill_buf[..pill_len];
    let inv_ss = 1.0 / SS as f32;
    let half_w = PILL_W as f32 * 0.5;
    let half_h = pill_h as f32 * 0.5;
    let rad = 22.0f32;

    // Exact LiquidGlass rim/caustic shader anchored to the pill's orbit angle so switching
    // between collapsed pill and expanded mixer never jumps the light reflection.
    let orbit = base_orbit + mouse_nx * 0.90 + mouse_ny * 0.55;
    let (sin_o, cos_o) = orbit.sin_cos();
    let (sin_2o, cos_2o) = (2.0 * orbit).sin_cos();
    let (sin_3o, cos_3o) = (3.0 * orbit).sin_cos();
    let two_orbit = 2.0 * orbit;
    let caustic_scale = if disable_refraction {
        0.0
    } else if light_bg {
        34.0
    } else {
        56.0
    };
    let hot_scale = if disable_refraction {
        0.0
    } else if light_bg {
        52.0
    } else {
        86.0
    };
    let rim_scale = if light_bg { 125.0 } else { 148.0 };

    // 1. Glass surface (1:1 match to core/mod.rs init_pill_geometry & build_pill_base_cache)
    const BEZEL_WIDTH: f32 = 10.5;
    for y in 0..ph {
        let py = y as f32 * inv_ss;
        let row = (y * pw) as usize;
        for x in 0..pw {
            let px = x as f32 * inv_ss;
            let lx = px - half_w;
            let ly = py - half_h;
            let sd = sd_rounded_box(lx, ly, half_w - 1.5, half_h - 1.5, rad - 1.5);
            if sd > 0.8 {
                continue;
            }
            let cov = (0.8 - sd).clamp(0.0, 1.0);
            let depth = (-sd).max(0.0);
            let t_bez = (1.0 - depth / BEZEL_WIDTH).max(0.0);
            let lens_curve = t_bez * t_bez * (3.0 - 2.0 * t_bez);

            let (mut r, mut g, mut b, alpha) = if gaming_mode {
                let rim_line = if depth < 1.35 {
                    (-((depth - 0.45) / 0.45).powi(2)).exp() * 46.0
                } else {
                    0.0
                };
                (
                    16.0 + rim_line,
                    19.0 + rim_line,
                    27.0 + rim_line * 1.05,
                    168.0 + rim_line * 0.8,
                )
            } else {
                let (nx, ny) = if depth < BEZEL_WIDTH && !disable_refraction {
                    rounded_box_gradient(lx, ly, half_w - 1.5, half_h - 1.5, rad - 1.5)
                } else {
                    (0.0, 0.0)
                };
                let bend = if disable_refraction { 0.0 } else { lens_curve * 10.2 };
                let disp = if disable_refraction { 0.0 } else { lens_curve * 1.65 };
                let eff_clarity = if live_blur_mode {
                    if disable_refraction { 0.14 } else { 0.22 + lens_curve * 0.74 }
                } else {
                    0.06 + lens_curve * 0.56
                };
                let sx = (px - nx * bend) + (BG_PAD + MIXER_OX) as f32;
                let sy = (py - ny * bend) + (BG_PAD + MIXER_OY) as f32;
                let sample = |buf: &[u32], fx: f32, fy: f32| -> (f32, f32, f32) {
                    let ix = (fx.round() as i32).clamp(0, bg_w - 1);
                    let iy = (fy.round() as i32).clamp(0, bg_h - 1);
                    let c = buf[(iy * bg_w + ix) as usize];
                    (((c >> 16) & 0xFF) as f32, ((c >> 8) & 0xFF) as f32, (c & 0xFF) as f32)
                };
                let (br, bg_c, bb) = blurred
                    .map(|buf| {
                        let iy = sy.round().clamp(0.0, (blur_h - 1) as f32) as i32;
                        let ix = sx.round().clamp(0.0, (bg_w - 1) as f32) as i32;
                        let c = buf[(iy * bg_w + ix) as usize];
                        (((c >> 16) & 0xFF) as f32, ((c >> 8) & 0xFF) as f32, (c & 0xFF) as f32)
                    })
                    .unwrap_or((18.0, 22.0, 30.0));
                let (mut tr, mut tg, mut tb) = if disp <= 0.01 || bg_src.len() != bg_count {
                    let (sr, sg, sb) = if bg_src.len() == bg_count {
                        sample(bg_src, sx, sy)
                    } else {
                        (br, bg_c, bb)
                    };
                    (
                        br + (sr - br) * eff_clarity,
                        bg_c + (sg - bg_c) * eff_clarity,
                        bb + (sb - bb) * eff_clarity,
                    )
                } else {
                    let (sr_r, _, _) = sample(bg_src, sx + nx * disp, sy + ny * disp);
                    let (_, sr_g, _) = sample(bg_src, sx, sy);
                    let (_, _, sr_b) = sample(bg_src, sx - nx * disp, sy - ny * disp);
                    (
                        br + (sr_r - br) * eff_clarity,
                        bg_c + (sr_g - bg_c) * eff_clarity,
                        bb + (sr_b - bb) * eff_clarity,
                    )
                };

                let lum = 0.299 * tr + 0.587 * tg + 0.114 * tb;
                tr = lum + (tr - lum) * 1.15;
                tg = lum + (tg - lum) * 1.15;
                tb = lum + (tb - lum) * 1.15;

                if light_bg {
                    let frost = 0.060 * (1.0 - lens_curve * 0.55);
                    tr = tr * (1.0 - frost) + 255.0 * frost;
                    tg = tg * (1.0 - frost) + 255.0 * frost;
                    tb = tb * (1.0 - frost) + 255.0 * frost;
                } else {
                    let frost = 0.115 - lens_curve * 0.068;
                    tr = tr * (1.0 - frost) + 14.0 * frost;
                    tg = tg * (1.0 - frost) + 16.0 * frost;
                    tb = tb * (1.0 - frost) + 24.0 * frost;
                }
                (tr, tg, tb, 183.0)
            };

            if !gaming_mode {
                let theta = ly.atan2(lx * 0.20);
                let (sin_t, cos_t) = theta.sin_cos();
                let sin_2t = 2.0 * sin_t * cos_t;
                let cos_2t = cos_t * cos_t - sin_t * sin_t;

                // Exact razor-thin Gaussian rim from core/mod.rs init_pill_geometry()
                let rim_base = if depth < 3.2 {
                    let d_rim = (depth - 0.55) / 0.65;
                    (-(d_rim * d_rim)).exp()
                } else {
                    0.0
                };

                let cos1 = cos_t * cos_o + sin_t * sin_o;
                let cos2 = cos_2t * cos_2o + sin_2t * sin_2o;
                let u2 = 0.5 + 0.5 * cos2;
                let u1 = 0.5 + 0.5 * cos1;
                let dual_lobe = u2 * (0.62 + 0.38 * u2);
                let primary_lobe = u1 * (0.62 + 0.38 * u1);

                let (caustic_field, caustic_ridge) = if caustic_scale > 0.0 {
                    let (sin_w1, cos_w1) = (2.0 * theta + depth * 0.24).sin_cos();
                    let (sin_w2, cos_w2) = (3.0 * theta - ly * 0.12).sin_cos();
                    let wave1 = sin_w1 * cos_2o - cos_w1 * sin_2o;
                    let wave2 = cos_w2 * cos_3o + sin_w2 * sin_3o;
                    let cf = (wave1 + wave2) * 0.5;
                    let cr = if cf > 0.0 { cf * (0.62 + 0.38 * cf) } else { 0.0 };
                    (cf, cr)
                } else {
                    (0.0, 0.0)
                };

                let (cr, cg, cb) = if disable_refraction || (caustic_scale <= 0.0 && rim_base <= 0.0) {
                    (1.0, 1.0, 1.0)
                } else {
                    let spec_t = (2.0 * theta + lx * 0.014 - two_orbit) + caustic_field * 1.35;
                    liquid_caustic_spectrum(spec_t)
                };

                if caustic_scale > 0.0 {
                    let caustic_zone = (0.36 + 0.64 * lens_curve) * (0.44 + 0.56 * dual_lobe);
                    let caustic_gain = caustic_ridge * caustic_zone * caustic_scale;
                    r += cr * caustic_gain;
                    g += cg * caustic_gain;
                    b += cb * caustic_gain;

                    if caustic_field > 0.05 && lens_curve > 0.02 {
                        let c2 = caustic_field * caustic_field;
                        let hot_ridge = (c2 * c2) * lens_curve * (0.55 + 0.45 * dual_lobe);
                        let hot_white = hot_ridge * hot_scale;
                        r += hot_white;
                        g += hot_white;
                        b += hot_white;
                    }
                }

                if rim_base > 0.0 {
                    let base_diag = (0.5 + 0.5 * (2.0 * (theta - 0.65)).cos()).powf(2.2);
                    let corner_energy = dual_lobe * 0.72 + primary_lobe * 0.22 + base_diag * 0.24;
                    let rim_boost = rim_base * (0.18 + corner_energy) * rim_scale;
                    if disable_refraction {
                        r += rim_boost * 0.95;
                        g += rim_boost * 0.97;
                        b += rim_boost * 1.00;
                    } else {
                        r += rim_boost * (0.86 + 0.24 * cr);
                        g += rim_boost * (0.88 + 0.20 * cg);
                        b += rim_boost * (0.90 + 0.24 * cb);
                    }
                }
            }

            let ia = (alpha * cov).round().clamp(0.0, 255.0) as u32;
            let ir = r.round().clamp(0.0, 255.0) as u32;
            let ig = g.round().clamp(0.0, 255.0) as u32;
            let ib = b.round().clamp(0.0, 255.0) as u32;
            pill[row + x as usize] = (ia << 24) | (ir << 16) | (ig << 8) | ib;
        }
    }

    let fg_color: u32 = if light_bg && !gaming_mode { 0xE416181E } else { 0xF0F6F8FF };
    let track_color: u32 = if light_bg && !gaming_mode { 0x26000000 } else { 0x34FFFFFF };
    let divider_color: u32 = if light_bg && !gaming_mode { 0x22000000 } else { 0x26FFFFFF };

    // 2. Master System Sound row
    let master_fill = if master_muted { 0.0 } else { master_vol.clamp(0.0, 1.0) };
    let m_cap_w = 25.0 + pulse * 1.0;
    let m_cap_h = 15.0 + pulse * 0.5;
    let m_cap_cx = BAR_X as f32 + m_cap_w * 0.5 + (MIXER_BAR_W as f32 - m_cap_w) * master_fill;
    let m_cap_cy = BAR_Y as f32 + BAR_H as f32 * 0.5;
    let m_fill_w = if master_fill <= 0.004 {
        0
    } else {
        ((m_cap_cx + m_cap_w * 0.5 - 1.5) - BAR_X as f32).round().min(MIXER_BAR_W as f32) as i32
    };

    draw_speaker_icon(
        pill,
        pw,
        ph,
        15.0,
        13.0,
        master_muted || master_vol <= 0.001,
        master_vol,
        if active_row == Some(0) { 0.6 } else { pulse },
        fg_color,
    );
    draw_rounded_rect_solid(
        pill,
        pw,
        ph,
        BAR_X as f32,
        BAR_Y as f32,
        MIXER_BAR_W as f32,
        BAR_H as f32,
        BAR_H as f32 * 0.5,
        track_color,
    );
    if m_fill_w > 0 {
        draw_spectrum_bar(
            pill,
            pw,
            ph,
            BAR_X as f32,
            BAR_Y as f32,
            m_fill_w.max(BAR_H) as f32,
            BAR_H as f32,
            BAR_H as f32 * 0.5,
            BAR_X as f32,
            (BAR_X + MIXER_BAR_W) as f32,
        );
    }
    if !master_muted {
        render_liquid_glass_capsule_knob(
            pill,
            pw,
            ph,
            m_cap_cx,
            m_cap_cy,
            m_cap_w,
            m_cap_h,
            master_fill,
            orbit,
            knob_pitch,
            knob_yaw,
            light_bg && !gaming_mode,
            gaming_mode,
            knob_scratch,
        );
    }
    let m_label = if master_muted {
        "Mute".to_string()
    } else {
        format!("{}", (master_vol.clamp(0.0, 1.0) * 100.0).round() as i32)
    };
    if !skip_text {
        draw_vector_text_right(
            pill,
            pw,
            ph,
            &m_label,
            (PILL_W - 18) as f32,
            PILL_H as f32 * 0.5,
            fg_color,
        );
    }

    // 3. Subtle divider + up to 4 visible app rows (clipped by pill_h during expand animation)
    if !apps.is_empty() && pill_h > MIXER_DIVIDER_Y + 4 {
        draw_rounded_rect_solid(
            pill,
            pw,
            ph,
            16.0,
            MIXER_DIVIDER_Y as f32,
            (PILL_W - 32) as f32,
            1.0,
            0.5,
            divider_color,
        );
    }

    let max_scroll = apps.len().saturating_sub(MAX_VISIBLE_APPS);
    let scroll = scroll_offset.min(max_scroll);

    for (slot, app) in apps.iter().skip(scroll).take(MAX_VISIBLE_APPS).enumerate() {
        let row_top = MIXER_APPS_TOP + (slot as i32) * MIXER_ROW_H;
        if row_top + 14 >= pill_h {
            break;
        }
        let row_cy = row_top as f32 + MIXER_ROW_H as f32 * 0.5;
        let bar_y = row_cy - BAR_H as f32 * 0.5;

        // App icon (no text label!) or fallback speaker icon
        if let Some(ref icon) = app.icon_argb {
            let dim = if app.muted { 0.42 } else { 1.0 };
            draw_app_icon(
                pill,
                pw,
                ph,
                14.0,
                row_cy - 10.0,
                20.0,
                icon,
                app.icon_size,
                dim,
            );
            if app.muted {
                // Crisp subtle mute dot/cross corner indicator
                draw_rounded_rect_solid(pill, pw, ph, 27.0, row_cy + 3.0, 8.0, 8.0, 4.0, 0xE8F53B45);
                draw_rounded_rect_solid(pill, pw, ph, 29.0, row_cy + 6.3, 4.0, 1.4, 0.7, 0xFFFFFFFF);
            }
        } else {
            draw_speaker_icon(
                pill,
                pw,
                ph,
                15.0,
                row_cy - 9.0,
                app.muted || app.volume <= 0.001,
                app.volume,
                0.0,
                fg_color,
            );
        }

        let fill = if app.muted { 0.0 } else { app.volume.clamp(0.0, 1.0) };
        let cap_w = if active_row == Some(slot + 1) { 23.0 } else { 22.0 };
        let cap_h = if active_row == Some(slot + 1) { 14.5 } else { 13.5 };
        let cap_cx = BAR_X as f32 + cap_w * 0.5 + (MIXER_BAR_W as f32 - cap_w) * fill;
        let fill_w = if fill <= 0.004 {
            0
        } else {
            ((cap_cx + cap_w * 0.5 - 1.5) - BAR_X as f32).round().min(MIXER_BAR_W as f32) as i32
        };

        draw_rounded_rect_solid(
            pill,
            pw,
            ph,
            BAR_X as f32,
            bar_y,
            MIXER_BAR_W as f32,
            BAR_H as f32,
            BAR_H as f32 * 0.5,
            track_color,
        );
        if fill_w > 0 {
            draw_spectrum_bar(
                pill,
                pw,
                ph,
                BAR_X as f32,
                bar_y,
                fill_w.max(BAR_H) as f32,
                BAR_H as f32,
                BAR_H as f32 * 0.5,
                BAR_X as f32,
                (BAR_X + MIXER_BAR_W) as f32,
            );
        }
        if !app.muted {
            render_liquid_glass_capsule_knob(
                pill,
                pw,
                ph,
                cap_cx,
                row_cy,
                cap_w,
                cap_h,
                fill,
                orbit,
                knob_pitch,
                knob_yaw,
                light_bg && !gaming_mode,
                gaming_mode,
                knob_scratch,
            );
        }

        let label = if app.muted {
            "Mute".to_string()
        } else {
            format!("{}", (app.volume.clamp(0.0, 1.0) * 100.0).round() as i32)
        };
        if !skip_text {
            draw_vector_text_right(
                pill,
                pw,
                ph,
                &label,
                (PILL_W - 18) as f32,
                row_cy,
                fg_color,
            );
        }
    }

    // 4. Right-edge draggable scrollbar with smooth hover expansion (centered on track axis)
    if apps.len() > MAX_VISIBLE_APPS && pill_h > MIXER_APPS_TOP + 54 {
        let h_t = scrollbar_hover.clamp(0.0, 1.0);
        let track_top = MIXER_SB_TOP - 2.0 * h_t;
        let track_bottom = MIXER_SB_BOTTOM + 2.0 * h_t;
        let track_h = (track_bottom - track_top).max(40.0);
        let sb_w = 2.5 + 3.0 * h_t;
        let sb_r = sb_w * 0.5;
        let track_x = MIXER_SB_CENTER_X - sb_r;

        let sb_track_col: u32 = if light_bg && !gaming_mode {
            let a = (0x1A as f32 + (0x2E - 0x1A) as f32 * h_t).round() as u32;
            (a << 24) | 0x000000
        } else {
            let a = (0x1E as f32 + (0x34 - 0x1E) as f32 * h_t).round() as u32;
            (a << 24) | 0xFFFFFF
        };
        let sb_thumb_col: u32 = if light_bg && !gaming_mode {
            let a = (0x6A as f32 + (0xB0 - 0x6A) as f32 * h_t).round() as u32;
            (a << 24) | 0x202430
        } else {
            let a = (0x8C as f32 + (0xD8 - 0x8C) as f32 * h_t).round() as u32;
            (a << 24) | 0xE6ECF8
        };
        draw_rounded_rect_solid(pill, pw, ph, track_x, track_top, sb_w, track_h, sb_r, sb_track_col);

        let ratio = (MAX_VISIBLE_APPS as f32 / apps.len() as f32).clamp(0.20, 1.0);
        let thumb_h = (track_h * ratio).max(20.0);
        let travel = (track_h - thumb_h).max(0.0);
        let pos_frac = if max_scroll > 0 { scroll as f32 / max_scroll as f32 } else { 0.0 };
        let thumb_y = track_top + travel * pos_frac;
        draw_rounded_rect_solid(pill, pw, ph, track_x, thumb_y, sb_w, thumb_h, sb_r, sb_thumb_col);
    }

    // 5. Downsample 2x SS pill into out_pixels at (MIXER_OX, MIXER_OY) unless caller reads 2x directly.
    if !skip_text {
        for y in 0..pill_h {
            let sy = (y * SS) as usize;
            let dy = MIXER_OY + y;
            if dy < 0 || dy >= MIXER_MAX_CANVAS_H {
                continue;
            }
            let dst_row = (dy * MIXER_W) as usize;
            for x in 0..PILL_W {
                let sx = (x * SS) as usize;
                let c00 = pill[sy * pw as usize + sx];
                let c10 = pill[sy * pw as usize + sx + 1];
                let c01 = pill[(sy + 1) * pw as usize + sx];
                let c11 = pill[(sy + 1) * pw as usize + sx + 1];
                let a = (((c00 >> 24) & 0xFF) + ((c10 >> 24) & 0xFF) + ((c01 >> 24) & 0xFF) + ((c11 >> 24) & 0xFF) + 2) >> 2;
                let r = (((c00 >> 16) & 0xFF) + ((c10 >> 16) & 0xFF) + ((c01 >> 16) & 0xFF) + ((c11 >> 16) & 0xFF) + 2) >> 2;
                let g = (((c00 >> 8) & 0xFF) + ((c10 >> 8) & 0xFF) + ((c01 >> 8) & 0xFF) + ((c11 >> 8) & 0xFF) + 2) >> 2;
                let b = ((c00 & 0xFF) + (c10 & 0xFF) + (c01 & 0xFF) + (c11 & 0xFF) + 2) >> 2;
                out_pixels[dst_row + (MIXER_OX + x) as usize] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }

    pill_h
}

#[allow(clippy::too_many_arguments)]
fn draw_app_icon(
    buf: &mut [u32],
    w: i32,
    h: i32,
    dst_x: f32,
    dst_y: f32,
    dst_sz: f32,
    icon_argb: &[u32],
    icon_sz: u32,
    opacity: f32,
) {
    if icon_sz == 0 || icon_argb.len() < (icon_sz * icon_sz) as usize {
        return;
    }
    let min_x = ((dst_x * SS as f32).floor() as i32).max(0);
    let max_x = (((dst_x + dst_sz) * SS as f32).ceil() as i32).min(w - 1);
    let min_y = ((dst_y * SS as f32).floor() as i32).max(0);
    let max_y = (((dst_y + dst_sz) * SS as f32).ceil() as i32).min(h - 1);
    let inv_ss = 1.0 / SS as f32;
    let isz = icon_sz as i32;

    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let v = ((py - dst_y) / dst_sz).clamp(0.0, 0.999) * (icon_sz - 1) as f32;
        let y0 = (v.floor() as i32).clamp(0, isz - 1);
        let y1 = (y0 + 1).min(isz - 1);
        let fy = v - y0 as f32;
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let u = ((px - dst_x) / dst_sz).clamp(0.0, 0.999) * (icon_sz - 1) as f32;
            let x0 = (u.floor() as i32).clamp(0, isz - 1);
            let x1 = (x0 + 1).min(isz - 1);
            let fx = u - x0 as f32;

            let c00 = icon_argb[(y0 * isz + x0) as usize];
            let c10 = icon_argb[(y0 * isz + x1) as usize];
            let c01 = icon_argb[(y1 * isz + x0) as usize];
            let c11 = icon_argb[(y1 * isz + x1) as usize];

            let lerp_ch = |shift: u32| -> f32 {
                let v00 = ((c00 >> shift) & 0xFF) as f32;
                let v10 = ((c10 >> shift) & 0xFF) as f32;
                let v01 = ((c01 >> shift) & 0xFF) as f32;
                let v11 = ((c11 >> shift) & 0xFF) as f32;
                let top = v00 + (v10 - v00) * fx;
                let bot = v01 + (v11 - v01) * fx;
                top + (bot - top) * fy
            };
            let a = (lerp_ch(24) / 255.0) * opacity;
            if a > 0.01 {
                blend_pixel_over(&mut buf[row + x as usize], lerp_ch(16), lerp_ch(8), lerp_ch(0), a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_master_and_apps() {
        let h = MIXER_PILL_H_EXPANDED;
        assert_eq!(hit_test_mixer(0, 0, h, 4), MixerHit::Outside);
        assert_eq!(hit_test_mixer(MIXER_OX + 20, MIXER_OY + 20, h, 4), MixerHit::RowIcon(0));
        assert_eq!(hit_test_mixer(MIXER_OX + 100, MIXER_OY + 20, h, 4), MixerHit::RowBar(0));
        let row1_y = MIXER_OY + MIXER_APPS_TOP + 10;
        let row4_y = MIXER_OY + MIXER_APPS_TOP + MIXER_ROW_H * 3 + 10;
        assert_eq!(hit_test_mixer(MIXER_OX + 20, row1_y, h, 4), MixerHit::RowIcon(1));
        assert_eq!(hit_test_mixer(MIXER_OX + 100, row4_y, h, 4), MixerHit::RowBar(4));
        assert_eq!(hit_test_mixer(MIXER_OX + PILL_W - 10, row1_y, h, 4), MixerHit::Body);
    }

    #[test]
    fn volume_mapping_clamps_cleanly() {
        assert!((volume_for_mixer_x(MIXER_OX, false) - 0.0).abs() < 1e-4);
        assert!((volume_for_mixer_x(MIXER_OX + PILL_W, false) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn expanded_height_shrinks_for_fewer_than_four_apps() {
        assert_eq!(mixer_expanded_height_for_apps(0), PILL_H);
        assert_eq!(mixer_expanded_height_for_apps(1), MIXER_APPS_TOP + MIXER_ROW_H + 10);
        assert_eq!(mixer_expanded_height_for_apps(2), MIXER_APPS_TOP + MIXER_ROW_H * 2 + 10);
        assert_eq!(mixer_expanded_height_for_apps(3), MIXER_APPS_TOP + MIXER_ROW_H * 3 + 10);
        assert_eq!(mixer_expanded_height_for_apps(4), MIXER_PILL_H_EXPANDED);
        assert_eq!(mixer_expanded_height_for_apps(7), MIXER_PILL_H_EXPANDED);
    }
}
