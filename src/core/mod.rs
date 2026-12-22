pub mod gesture;
pub mod ico;
pub mod mixer_ui;
pub mod overlay_ui;
pub mod png;

use std::time::Instant;

use crate::config::AppSettings;
use crate::gpu::{create_gpu_backend, GpuGlassBackend};

pub const SS: i32 = 2;
pub const CANVAS_W: i32 = 296;
pub const CANVAS_H: i32 = 84;
pub const PILL_W: i32 = 248;
pub const PILL_H: i32 = 44;
pub const BG_PAD: i32 = 16;
pub const BG_W: i32 = CANVAS_W + BG_PAD * 2;
pub const BG_H: i32 = CANVAS_H + BG_PAD * 2;

pub const BAR_X: i32 = 42;
pub const BAR_Y: i32 = 19;
pub const BAR_W: i32 = 148;
pub const BAR_H: i32 = 5;

static BAYER_4X4: [f32; 16] = [
    0.0 / 16.0 - 0.5,
    8.0 / 16.0 - 0.5,
    2.0 / 16.0 - 0.5,
    10.0 / 16.0 - 0.5,
    12.0 / 16.0 - 0.5,
    4.0 / 16.0 - 0.5,
    14.0 / 16.0 - 0.5,
    6.0 / 16.0 - 0.5,
    3.0 / 16.0 - 0.5,
    11.0 / 16.0 - 0.5,
    1.0 / 16.0 - 0.5,
    9.0 / 16.0 - 0.5,
    15.0 / 16.0 - 0.5,
    7.0 / 16.0 - 0.5,
    13.0 / 16.0 - 0.5,
    5.0 / 16.0 - 0.5,
];

pub struct PillGeom {
    pub idx: usize,
    pub sx: f32,
    pub sy: f32,
    pub dx_disp: f32,
    pub dy_disp: f32,
    pub clarity: f32,
    pub lens_curve: f32,
    pub edge_alpha: f32,
    pub cos_t: f32,
    pub sin_t: f32,
    pub cos_2t: f32,
    pub sin_2t: f32,
    pub cos_w1: f32,
    pub sin_w1: f32,
    pub cos_w2: f32,
    pub sin_w2: f32,
    pub two_theta_plus_lx: f32,
    pub rim_base: f32,
    pub base_diag: f32,
    pub dither: f32,
}

pub struct StepResult {
    pub hide_window: bool,
    pub need_render: bool,
    pub need_bg_capture: bool,
}

/// Platform-independent LiquidGlass rendering engine, physics & state machine.
pub struct OsdEngine {
    pub visible: bool,
    pub timer_running: bool,
    pub initialized: bool,
    pub last_vol: f32,
    pub last_muted: bool,

    pub clock: Instant,
    pub last_step_ms: u64,
    pub target_vol: f32,
    pub display_vol: f32,
    pub muted: bool,
    pub is_dragging: bool,

    pub pitch_deg: f32,
    pub target_pitch_deg: f32,
    pub yaw_deg: f32,
    pub target_yaw_deg: f32,
    pub orbit_angle: f32,
    pub orbit_velocity: f32,
    pub pulse: f32,
    /// When true (circle-gesture spawn hop), tilt/orbit/pulse animate at 50% speed.
    pub gesture_hop_active: bool,
    pub fade_linear: f32,
    pub hold_remaining_ms: f32,
    pub fading_out: bool,

    pub refract_bg: Vec<u32>,
    pub blurred_bg: Vec<u32>,
    pub blur_tmp: Vec<u32>,
    pub prev_bg_src: Vec<u32>,
    pub last_bg_capture_ms: u64,
    pub bg_luma: f32,
    pub settings: AppSettings,
    /// User's saved manual gaming mode choice (never overwritten by auto-detection).
    pub manual_gaming_mode: bool,
    /// Whether an active fullscreen game is currently triggering automatic Gaming Mode.
    pub auto_gaming_active: bool,
    pub gpu_renderer: Option<Box<dyn GpuGlassBackend>>,
    pub gaming_base_pill: Vec<u32>,

    pub lut_r: Vec<f32>,
    pub lut_g: Vec<f32>,
    pub lut_b: Vec<f32>,
    pub lut_alpha: Vec<u8>,
    pub lut_valid: bool,
    pub active_geom: Vec<PillGeom>,
    pub geom_valid: bool,
    pub frame_dirty: bool,
    pub last_opacity: i16,

    pub pill_pixels: Vec<u32>,
    pub knob_src: Vec<u32>,
    pub hi_pixels: Vec<u32>,
    /// True when the last `project_pill_3d` took the flat path (`pill_pixels` is authoritative).
    pub last_frame_flat: bool,
    /// When true, omits the built-in vector percentage label on flat frames so the platform
    /// host can render crisp native hinted typography directly at destination resolution.
    pub skip_flat_text: bool,
    /// Final 296x84 ARGB8888 output frame (`0xAARRGGBB`, straight alpha).
    pub out_pixels: Vec<u32>,
}

impl OsdEngine {
    pub fn new(settings: AppSettings) -> Self {
        let pill_count = (PILL_W * SS * PILL_H * SS) as usize;
        let hi_count = (CANVAS_W * SS * CANVAS_H * SS) as usize;
        let out_count = (CANVAS_W * CANVAS_H) as usize;
        let bg_count = (BG_W * BG_H) as usize;
        Self {
            visible: false,
            timer_running: false,
            initialized: false,
            last_vol: -1.0,
            last_muted: false,
            clock: Instant::now(),
            last_step_ms: 0,
            target_vol: 0.5,
            display_vol: 0.5,
            muted: false,
            is_dragging: false,
            pitch_deg: 0.0,
            target_pitch_deg: 0.0,
            yaw_deg: 0.0,
            target_yaw_deg: 0.0,
            orbit_angle: 0.0,
            orbit_velocity: 0.0,
            pulse: 0.0,
            gesture_hop_active: false,
            fade_linear: 0.0,
            hold_remaining_ms: 0.0,
            fading_out: false,
            refract_bg: vec![0xFF181C24; bg_count],
            blurred_bg: vec![0xFF181C24; bg_count],
            blur_tmp: vec![0; bg_count],
            prev_bg_src: vec![0; bg_count],
            last_bg_capture_ms: 0,
            bg_luma: 0.25,
            settings,
            manual_gaming_mode: settings.gaming_mode,
            auto_gaming_active: false,
            gpu_renderer: None,
            gaming_base_pill: vec![0; pill_count],
            lut_r: vec![0.0; pill_count],
            lut_g: vec![0.0; pill_count],
            lut_b: vec![0.0; pill_count],
            lut_alpha: vec![0; pill_count],
            lut_valid: false,
            active_geom: Vec::with_capacity(pill_count),
            geom_valid: false,
            frame_dirty: true,
            last_opacity: -1,
            pill_pixels: vec![0; pill_count],
            knob_src: vec![0; pill_count],
            hi_pixels: vec![0; hi_count],
            last_frame_flat: true,
            skip_flat_text: false,
            out_pixels: vec![0; out_count],
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    pub fn current_opacity(&self) -> u8 {
        let eased_alpha = 1.0 - (1.0 - self.fade_linear.clamp(0.0, 1.0)).powf(2.2);
        (eased_alpha * 255.0).round().clamp(0.0, 255.0) as u8
    }

    pub fn ensure_gpu_state(&mut self) {
        if self.settings.use_gpu && !self.settings.gaming_mode {
            if self.gpu_renderer.is_none() {
                self.gpu_renderer = create_gpu_backend(
                    PILL_W, PILL_H, SS, BG_W, BG_H, BG_PAD, CANVAS_W, CANVAS_H,
                );
            }
        } else {
            self.gpu_renderer = None;
        }
    }

    pub fn apply_settings(&mut self, new_settings: AppSettings) {
        self.manual_gaming_mode = new_settings.gaming_mode;
        self.settings = new_settings;
        if !self.settings.auto_gaming_mode {
            self.auto_gaming_active = false;
        }
        self.settings.gaming_mode =
            self.manual_gaming_mode || (self.settings.auto_gaming_mode && self.auto_gaming_active);
        self.ensure_gpu_state();
        self.geom_valid = false;
        self.lut_valid = false;
        self.frame_dirty = true;
        self.prev_bg_src.fill(0);
        if self.settings.gaming_mode {
            self.bg_luma = 0.20;
            self.pitch_deg = 0.0;
            self.yaw_deg = 0.0;
            self.target_pitch_deg = 0.0;
            self.target_yaw_deg = 0.0;
            self.orbit_velocity = 0.0;
            self.pulse = 0.0;
            self.init_pill_geometry();
            self.lut_valid = true;
        }
    }

    /// Updates the runtime-only auto gaming state without modifying the user's saved config.
    /// Returns `true` if the effective rendering mode switched between LiquidGlass and Gaming Mode.
    pub fn set_auto_gaming_active(&mut self, active: bool) -> bool {
        self.auto_gaming_active = active;
        let effective =
            self.manual_gaming_mode || (self.settings.auto_gaming_mode && self.auto_gaming_active);
        if effective == self.settings.gaming_mode {
            return false;
        }
        self.settings.gaming_mode = effective;
        self.ensure_gpu_state();
        self.geom_valid = false;
        self.lut_valid = false;
        self.frame_dirty = true;
        self.prev_bg_src.fill(0);
        if effective {
            self.bg_luma = 0.20;
            self.pitch_deg = 0.0;
            self.yaw_deg = 0.0;
            self.target_pitch_deg = 0.0;
            self.target_yaw_deg = 0.0;
            self.orbit_velocity = 0.0;
            self.pulse = 0.0;
            self.init_pill_geometry();
            self.lut_valid = true;
        }
        true
    }

    pub fn update_background_if_changed(&mut self, src: &[u32], force_rebuild: bool) {
        let count = (BG_W * BG_H) as usize;
        if src.len() < count || self.settings.gaming_mode {
            return;
        }
        let slice = &src[..count];
        if force_rebuild || self.prev_bg_src.len() != count || self.prev_bg_src.as_slice() != slice {
            if self.prev_bg_src.len() != count {
                self.prev_bg_src.resize(count, 0);
            }
            self.prev_bg_src.copy_from_slice(slice);
            let smooth_luma = !force_rebuild && self.lut_valid;
            self.set_background_from_pixels_inner(slice, smooth_luma);
            self.frame_dirty = true;
        }
        self.last_bg_capture_ms = self.elapsed_ms();
    }

    pub fn set_background_from_pixels(&mut self, src: &[u32]) {
        self.set_background_from_pixels_inner(src, false);
    }

    fn set_background_from_pixels_inner(&mut self, src: &[u32], smooth_luma: bool) {
        let count = (BG_W * BG_H) as usize;
        if self.blur_tmp.len() != count {
            self.blur_tmp.resize(count, 0);
        }
        if self.refract_bg.len() != count {
            self.refract_bg.resize(count, 0);
        }
        if self.blurred_bg.len() != count {
            self.blurred_bg.resize(count, 0);
        }

        self.refract_bg.copy_from_slice(&src[..count]);

        let start_x = BG_PAD + (CANVAS_W - PILL_W) / 2;
        let start_y = BG_PAD + (CANVAS_H - PILL_H) / 2;
        let mut luma_sum = 0.0f64;
        let mut samples = 0usize;
        for y in (start_y + 5..start_y + PILL_H - 5).step_by(4) {
            for x in (start_x + 12..start_x + PILL_W - 12).step_by(4) {
                let c = self.refract_bg[(y * BG_W + x) as usize];
                let r = ((c >> 16) & 0xFF) as f64;
                let g = ((c >> 8) & 0xFF) as f64;
                let b = (c & 0xFF) as f64;
                luma_sum += (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
                samples += 1;
            }
        }
        let new_luma = if samples > 0 {
            (luma_sum / samples as f64) as f32
        } else {
            0.25
        };
        self.bg_luma = if smooth_luma {
            self.bg_luma * 0.65 + new_luma * 0.35
        } else {
            new_luma
        };

        if self.settings.use_gpu && !self.settings.gaming_mode {
            self.ensure_gpu_state();
            if let Some(ref gpu) = self.gpu_renderer {
                gpu.upload_bg(&src[..count]);
                self.lut_valid = true;
                return;
            }
        }

        if self.settings.live_blur_mode {
            box_blur_h(&src[..count], &mut self.blur_tmp, BG_W, BG_H, 3);
            box_blur_v(&self.blur_tmp, &mut self.blurred_bg, BG_W, BG_H, 3);
            box_blur_h(&self.blurred_bg, &mut self.blur_tmp, BG_W, BG_H, 2);
            box_blur_v(&self.blur_tmp, &mut self.blurred_bg, BG_W, BG_H, 2);
        } else {
            box_blur_h(&src[..count], &mut self.blur_tmp, BG_W, BG_H, 6);
            box_blur_v(&self.blur_tmp, &mut self.blurred_bg, BG_W, BG_H, 6);
            box_blur_h(&self.blurred_bg, &mut self.blur_tmp, BG_W, BG_H, 4);
            box_blur_v(&self.blur_tmp, &mut self.blurred_bg, BG_W, BG_H, 4);
        }

        self.build_pill_base_cache();
    }

    pub fn init_pill_geometry(&mut self) {
        let w = PILL_W * SS;
        let h = PILL_H * SS;
        let half_w = PILL_W as f32 * 0.5;
        let half_h = PILL_H as f32 * 0.5;
        let radius = half_h;
        let inv_ss = 1.0 / SS as f32;
        let bg_origin_x = BG_PAD as f32 + (CANVAS_W - PILL_W) as f32 * 0.5;
        let bg_origin_y = BG_PAD as f32 + (CANVAS_H - PILL_H) as f32 * 0.5;
        const BEZEL_WIDTH: f32 = 10.5;

        self.pill_pixels.fill(0);
        self.gaming_base_pill.fill(0);
        self.active_geom.clear();
        let no_refract = self.settings.disable_refraction;
        for y in 0..h {
            let py = y as f32 * inv_ss;
            let ly = py - half_h;
            let row = (y * w) as usize;
            let bayer_row = ((y & 3) << 2) as usize;
            for x in 0..w {
                let idx = row + x as usize;
                let px = x as f32 * inv_ss;
                let lx = px - half_w;

                let sd = sd_rounded_box(lx, ly, half_w - 1.5, half_h - 1.5, radius - 1.5);
                if sd > 0.8 {
                    self.lut_alpha[idx] = 0;
                    continue;
                }

                let edge_alpha = (0.8 - sd).clamp(0.0, 1.0);
                let depth = (-sd).max(0.0);
                let (nx, ny) = rounded_box_gradient(lx, ly, half_w - 1.5, half_h - 1.5, radius - 1.5);

                let t = (1.0 - depth / BEZEL_WIDTH).max(0.0);
                let lens_curve = t * t * (3.0 - 2.0 * t);

                let bend = if no_refract { 0.0 } else { lens_curve * 10.2 };
                let disp = if no_refract { 0.0 } else { lens_curve * 1.65 };
                let clarity = if no_refract { 0.14 } else { 0.22 + lens_curve * 0.74 };
                let theta = ly.atan2(lx * 0.20);
                let (sin_t, cos_t) = theta.sin_cos();
                let (sin_2t, cos_2t) = (2.0 * theta).sin_cos();
                let (sin_w1, cos_w1) = (2.0 * theta + depth * 0.24).sin_cos();
                let (sin_w2, cos_w2) = (3.0 * theta - ly * 0.12).sin_cos();
                let rim_base = if depth < 3.2 {
                    let d_rim = (depth - 0.55) / 0.65;
                    (-(d_rim * d_rim)).exp()
                } else {
                    0.0
                };
                let base_diag = (0.5 + 0.5 * (2.0 * (theta - 0.65)).cos()).powf(2.2);

                self.lut_alpha[idx] = (edge_alpha * 183.0).round().clamp(1.0, 255.0) as u8;

                let rim_line = if depth < 1.35 {
                    (-((depth - 0.45) / 0.45).powi(2)).exp() * 46.0
                } else {
                    0.0
                };
                let gr = (16.0 + rim_line) as u32;
                let gg = (19.0 + rim_line) as u32;
                let gb = (27.0 + rim_line * 1.05) as u32;
                let ga = (edge_alpha * (168.0 + rim_line * 0.8)).round().clamp(1.0, 255.0) as u32;
                self.gaming_base_pill[idx] = (ga << 24) | (gr << 16) | (gg << 8) | gb;

                self.active_geom.push(PillGeom {
                    idx,
                    sx: bg_origin_x + px - nx * bend,
                    sy: bg_origin_y + py - ny * bend,
                    dx_disp: nx * disp,
                    dy_disp: ny * disp,
                    clarity,
                    lens_curve,
                    edge_alpha,
                    cos_t,
                    sin_t,
                    cos_2t,
                    sin_2t,
                    cos_w1,
                    sin_w1,
                    cos_w2,
                    sin_w2,
                    two_theta_plus_lx: 2.0 * theta + lx * 0.014,
                    rim_base,
                    base_diag,
                    dither: BAYER_4X4[bayer_row + (x as usize & 3)],
                });
            }
        }
        self.geom_valid = true;
    }

    pub fn build_pill_base_cache(&mut self) {
        if !self.geom_valid {
            self.init_pill_geometry();
        }
        let light_bg = self.bg_luma > 0.52;

        for g in &self.active_geom {
            let eff_clarity = if self.settings.live_blur_mode {
                g.clarity
            } else {
                0.06 + g.lens_curve * 0.56
            };
            let (br, bg, bb) = sample_buffer(&self.blurred_bg, g.sx, g.sy);
            let (mut r, mut gr, mut b) = if g.lens_curve <= 0.001 {
                let (sr, sg, sb) = sample_buffer(&self.refract_bg, g.sx, g.sy);
                (
                    br + (sr - br) * eff_clarity,
                    bg + (sg - bg) * eff_clarity,
                    bb + (sb - bb) * eff_clarity,
                )
            } else {
                let (sr_r, _, _) =
                    sample_buffer(&self.refract_bg, g.sx + g.dx_disp, g.sy + g.dy_disp);
                let (_, sr_g, _) = sample_buffer(&self.refract_bg, g.sx, g.sy);
                let (_, _, sr_b) =
                    sample_buffer(&self.refract_bg, g.sx - g.dx_disp, g.sy - g.dy_disp);
                (
                    br + (sr_r - br) * eff_clarity,
                    bg + (sr_g - bg) * eff_clarity,
                    bb + (sr_b - bb) * eff_clarity,
                )
            };

            let lum = 0.299 * r + 0.587 * gr + 0.114 * b;
            r = lum + (r - lum) * 1.15;
            gr = lum + (gr - lum) * 1.15;
            b = lum + (b - lum) * 1.15;

            if light_bg {
                let frost = 0.060 * (1.0 - g.lens_curve * 0.55);
                r = r * (1.0 - frost) + 255.0 * frost;
                gr = gr * (1.0 - frost) + 255.0 * frost;
                b = b * (1.0 - frost) + 255.0 * frost;
            } else {
                let frost = 0.115 - g.lens_curve * 0.068;
                r = r * (1.0 - frost) + 14.0 * frost;
                gr = gr * (1.0 - frost) + 16.0 * frost;
                b = b * (1.0 - frost) + 24.0 * frost;
            }

            let idx = g.idx;
            self.lut_r[idx] = r;
            self.lut_g[idx] = gr;
            self.lut_b[idx] = b;
            self.lut_alpha[idx] = (g.edge_alpha * 183.0).round().clamp(1.0, 255.0) as u8;
        }
        self.lut_valid = true;
    }

    pub fn on_external_volume(&mut self, vol: f32, muted: bool) -> (bool, bool) {
        if !self.initialized {
            self.last_vol = vol;
            self.last_muted = muted;
            self.display_vol = vol;
            self.target_vol = vol;
            self.muted = muted;
            self.initialized = true;
            return (false, false);
        }

        let dir = if vol > self.last_vol + 0.002 {
            1
        } else if vol < self.last_vol - 0.002 {
            -1
        } else {
            0
        };

        self.last_vol = vol;
        self.last_muted = muted;
        self.show_volume(vol, muted, dir)
    }

    /// Returns `(need_show_window, need_start_timer)`.
    pub fn show_volume(&mut self, volume_scalar: f32, muted: bool, direction: i32) -> (bool, bool) {
        if !self.is_dragging {
            self.target_vol = volume_scalar.clamp(0.0, 1.0);
            if self.fade_linear < 0.05 {
                self.display_vol = self.target_vol;
            }
            self.muted = muted;
        }

        self.gesture_hop_active = false;
        if self.settings.gaming_mode {
            self.bg_luma = 0.20;
            self.target_pitch_deg = 0.0;
            self.target_yaw_deg = 0.0;
            self.pitch_deg = 0.0;
            self.yaw_deg = 0.0;
            self.orbit_velocity = 0.0;
            self.pulse = 0.0;
        } else {
            if direction > 0 {
                self.target_pitch_deg = 11.5;
                self.target_yaw_deg = 5.5;
                self.orbit_velocity = (self.orbit_velocity + 1.05).clamp(-2.75, 2.75);
            } else if direction < 0 {
                self.target_pitch_deg = -11.5;
                self.target_yaw_deg = -5.5;
                self.orbit_velocity = (self.orbit_velocity - 1.05).clamp(-2.75, 2.75);
            }
            self.pulse = 1.0;
        }

        self.fading_out = false;
        self.hold_remaining_ms = 1250.0;
        self.frame_dirty = true;

        let mut need_show = false;
        if !self.visible {
            self.fade_linear = 0.0;
            self.last_opacity = -1;
            if self.settings.gaming_mode {
                if !self.geom_valid {
                    self.init_pill_geometry();
                }
                self.lut_valid = true;
            }
            self.last_step_ms = self.elapsed_ms();
            self.visible = true;
            need_show = true;
        }

        let mut need_timer = false;
        if !self.timer_running {
            self.last_step_ms = self.elapsed_ms();
            self.timer_running = true;
            need_timer = true;
        }
        (need_show, need_timer)
    }

    pub fn step_animation(&mut self, from_mouse_event: bool) -> StepResult {
        let now_ms = self.elapsed_ms();
        let elapsed = now_ms.saturating_sub(self.last_step_ms);
        if from_mouse_event && elapsed < 15 {
            return StepResult {
                hide_window: false,
                need_render: false,
                need_bg_capture: false,
            };
        }
        let dt = (elapsed as f32 / 1000.0).clamp(0.004, 0.050);
        self.last_step_ms = now_ms;

        let need_bg_capture = !self.settings.gaming_mode
            && self.settings.live_blur_mode
            && !from_mouse_event
            && self.visible
            && now_ms.saturating_sub(self.last_bg_capture_ms) >= 16;

        let prev_vol = self.display_vol;
        let prev_pitch = self.pitch_deg;
        let prev_yaw = self.yaw_deg;
        let prev_orbit = self.orbit_angle;
        let prev_pulse = self.pulse;

        if !self.is_dragging {
            let vol_lerp = 1.0 - (-22.0 * dt).exp();
            self.display_vol += (self.target_vol - self.display_vol) * vol_lerp;
            if (self.target_vol - self.display_vol).abs() < 0.001 {
                self.display_vol = self.target_vol;
            }
        }

        let hop_dt = if self.gesture_hop_active { dt * 0.5 } else { dt };

        let target_decay = (-7.0 * hop_dt).exp();
        self.target_pitch_deg *= target_decay;
        self.target_yaw_deg *= target_decay;
        if self.target_pitch_deg.abs() < 0.02 {
            self.target_pitch_deg = 0.0;
        }
        if self.target_yaw_deg.abs() < 0.02 {
            self.target_yaw_deg = 0.0;
        }

        let tilt_lerp = 1.0 - (-16.0 * hop_dt).exp();
        self.pitch_deg += (self.target_pitch_deg - self.pitch_deg) * tilt_lerp;
        self.yaw_deg += (self.target_yaw_deg - self.yaw_deg) * tilt_lerp;
        if self.pitch_deg.abs() < 0.02 && self.target_pitch_deg == 0.0 {
            self.pitch_deg = 0.0;
        }
        if self.yaw_deg.abs() < 0.02 && self.target_yaw_deg == 0.0 {
            self.yaw_deg = 0.0;
        }

        self.orbit_angle += self.orbit_velocity * hop_dt;
        self.orbit_velocity *= (-1.9 * hop_dt).exp();
        if self.orbit_velocity.abs() < 0.008 {
            self.orbit_velocity = 0.0;
        }

        if self.pulse > 0.0 {
            self.pulse = (self.pulse - hop_dt * 3.8).max(0.0);
        }

        if self.gesture_hop_active
            && self.target_pitch_deg == 0.0
            && self.pitch_deg == 0.0
            && self.yaw_deg == 0.0
            && self.pulse == 0.0
        {
            self.gesture_hop_active = false;
        }

        if (self.display_vol - prev_vol).abs() > 0.0002
            || (self.pitch_deg - prev_pitch).abs() > 0.005
            || (self.yaw_deg - prev_yaw).abs() > 0.005
            || (self.orbit_angle - prev_orbit).abs() > 0.0005
            || (self.pulse - prev_pulse).abs() > 0.002
        {
            self.frame_dirty = true;
        }

        if !self.fading_out {
            self.fade_linear = (self.fade_linear + dt * 4.5).min(1.0);
            if self.is_dragging {
                self.hold_remaining_ms = 1250.0;
            } else if self.hold_remaining_ms > 0.0 {
                self.hold_remaining_ms -= dt * 1000.0;
            } else {
                self.fading_out = true;
            }
        } else {
            self.fade_linear = (self.fade_linear - dt * 3.5).max(0.0);
            if self.fade_linear <= 0.001 {
                self.timer_running = false;
                self.visible = false;
                return StepResult {
                    hide_window: true,
                    need_render: false,
                    need_bg_capture: false,
                };
            }
        }

        let next_opacity = self.current_opacity() as i16;
        let need_render = self.frame_dirty || need_bg_capture || next_opacity != self.last_opacity;
        StepResult {
            hide_window: false,
            need_render,
            need_bg_capture,
        }
    }

    pub fn apply_drag_at_client_x(&mut self, client_x: i32) -> f32 {
        let px = client_x as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
        const HALF_CAP: f32 = 12.5;
        let vol = ((px - (BAR_X as f32 + HALF_CAP)) / (BAR_W as f32 - HALF_CAP * 2.0)).clamp(0.0, 1.0);
        let prev = self.target_vol;

        self.target_vol = vol;
        self.display_vol = vol;
        self.muted = false;
        self.last_vol = vol;
        self.last_muted = false;
        self.fading_out = false;
        self.hold_remaining_ms = 1250.0;
        self.pulse = 0.65;
        self.frame_dirty = true;

        if vol > prev + 0.004 {
            self.orbit_velocity = (self.orbit_velocity + 0.70).clamp(-2.75, 2.75);
            self.target_pitch_deg = 8.5;
            self.target_yaw_deg = 4.0;
        } else if vol < prev - 0.004 {
            self.orbit_velocity = (self.orbit_velocity - 0.70).clamp(-2.75, 2.75);
            self.target_pitch_deg = -8.5;
            self.target_yaw_deg = -4.0;
        }

        vol
    }

    pub fn apply_wheel_delta(&mut self, positive: bool) -> f32 {
        let delta = if positive { 0.02f32 } else { -0.02f32 };
        let vol = (self.target_vol + delta).clamp(0.0, 1.0);
        self.target_vol = vol;
        self.muted = false;
        self.last_vol = vol;
        self.last_muted = false;
        self.fading_out = false;
        self.hold_remaining_ms = 1250.0;
        self.pulse = 0.8;
        self.orbit_velocity = (self.orbit_velocity + if delta > 0.0 { 0.90 } else { -0.90 }).clamp(-2.75, 2.75);
        self.frame_dirty = true;
        vol
    }

    pub fn compose_frame_pixels(&mut self) {
        if !self.lut_valid {
            self.build_pill_base_cache();
        }

        let pitch_norm = (self.pitch_deg / 12.5).clamp(-1.0, 1.0);
        let yaw_norm = (self.yaw_deg / 6.5).clamp(-1.0, 1.0);
        let light_bg = self.bg_luma > 0.52;

        // 1. Dynamic LiquidGlass pill surface from CPU LUT or GPU Compute Shader
        self.build_liquid_glass_pill(pitch_norm, yaw_norm);

        // 2. Pure-Rust 2x supersampled vector overlay UI (speaker icon, track groove, spectrum bar, numerals)
        let fill_ratio = if self.muted { 0.0 } else { self.display_vol };
        let cap_w = 25.0 + self.pulse * 1.0;
        let cap_h = 15.0 + self.pulse * 0.5;
        let half_cap = cap_w * 0.5;
        let cap_cx = BAR_X as f32 + half_cap + (BAR_W as f32 - cap_w) * fill_ratio;
        let cap_cy = BAR_Y as f32 + BAR_H as f32 * 0.5;
        let fill_w = if fill_ratio <= 0.004 {
            0
        } else {
            ((cap_cx + half_cap - 1.5) - BAR_X as f32).round().min(BAR_W as f32) as i32
        };

        let is_flat = (self.pitch_deg * 0.20).abs() < 0.08 && (self.yaw_deg * 0.20).abs() < 0.08;
        overlay_ui::draw_osd_foreground_opt(
            &mut self.pill_pixels,
            self.muted,
            self.display_vol,
            self.pulse,
            light_bg,
            fill_w,
            !(is_flat && self.skip_flat_text),
        );

        // 3. Refracting LiquidGlass capsule knob OVER the spectrum bar
        if !self.muted {
            self.apply_liquid_glass_capsule_knob(
                cap_cx,
                cap_cy,
                cap_w,
                cap_h,
                pitch_norm,
                yaw_norm,
                light_bg,
            );
        }

        // 4. Homeopathic 3D perspective micro-tilt (~2.3 deg pitch, ~1.1 deg yaw)
        self.project_pill_3d(
            self.pitch_deg * 0.20,
            self.yaw_deg * 0.20,
            pitch_norm,
            yaw_norm,
            light_bg,
        );

        self.frame_dirty = false;
    }

    fn build_liquid_glass_pill(&mut self, pitch_norm: f32, yaw_norm: f32) {
        if self.settings.gaming_mode {
            if !self.geom_valid {
                self.init_pill_geometry();
            }
            self.pill_pixels.copy_from_slice(&self.gaming_base_pill);
            return;
        }
        if self.settings.use_gpu {
            self.ensure_gpu_state();
            if let Some(ref gpu) = self.gpu_renderer {
                gpu.render_pill(
                    pitch_norm,
                    yaw_norm,
                    self.orbit_angle,
                    self.bg_luma,
                    self.settings.disable_refraction,
                    &mut self.pill_pixels,
                );
                return;
            }
        }

        let light_bg = self.bg_luma > 0.52;
        let tilt_mag = pitch_norm.abs().max(yaw_norm.abs());
        let orbit = self.orbit_angle;
        let no_refract = self.settings.disable_refraction;

        let caustic_scale = if no_refract {
            0.0
        } else {
            (if light_bg { 34.0 } else { 56.0 }) * (0.78 + tilt_mag * 0.45)
        };
        let hot_scale = if no_refract {
            0.0
        } else if light_bg {
            52.0
        } else {
            86.0
        };
        let rim_scale = if light_bg { 125.0 } else { 148.0 };

        let (sin_o, cos_o) = orbit.sin_cos();
        let (sin_2o, cos_2o) = (2.0 * orbit).sin_cos();
        let (sin_3o, cos_3o) = (3.0 * orbit).sin_cos();
        let two_orbit = 2.0 * orbit;

        for g in &self.active_geom {
            let idx = g.idx;
            let ia = self.lut_alpha[idx];
            let mut r = self.lut_r[idx];
            let mut gr = self.lut_g[idx];
            let mut b = self.lut_b[idx];

            let cos1 = g.cos_t * cos_o + g.sin_t * sin_o;
            let cos2 = g.cos_2t * cos_2o + g.sin_2t * sin_2o;
            let u2 = 0.5 + 0.5 * cos2;
            let u1 = 0.5 + 0.5 * cos1;
            let dual_lobe = u2 * (0.62 + 0.38 * u2);
            let primary_lobe = u1 * (0.62 + 0.38 * u1);

            let wave1 = g.sin_w1 * cos_2o - g.cos_w1 * sin_2o;
            let wave2 = g.cos_w2 * cos_3o + g.sin_w2 * sin_3o;
            let caustic_field = (wave1 + wave2) * 0.5;
            let caustic_ridge = if caustic_field > 0.0 {
                caustic_field * (0.62 + 0.38 * caustic_field)
            } else {
                0.0
            };

            let (cr, cg, cb) = if no_refract {
                (1.0, 1.0, 1.0)
            } else {
                let spec_t = (g.two_theta_plus_lx - two_orbit) + caustic_field * 1.35;
                liquid_caustic_spectrum(spec_t)
            };

            if caustic_scale > 0.0 {
                let caustic_zone = (0.36 + 0.64 * g.lens_curve) * (0.44 + 0.56 * dual_lobe);
                let caustic_gain = caustic_ridge * caustic_zone * caustic_scale;
                r += cr * caustic_gain;
                gr += cg * caustic_gain;
                b += cb * caustic_gain;

                if caustic_field > 0.05 && g.lens_curve > 0.02 {
                    let c2 = caustic_field * caustic_field;
                    let hot_ridge = (c2 * c2) * g.lens_curve * (0.55 + 0.45 * dual_lobe);
                    let hot_white = hot_ridge * hot_scale;
                    r += hot_white;
                    gr += hot_white;
                    b += hot_white;
                }
            }

            if g.rim_base > 0.0 {
                let corner_energy = dual_lobe * 0.72 + primary_lobe * 0.22 + g.base_diag * 0.24;
                let rim_boost = g.rim_base * (0.18 + corner_energy) * rim_scale;

                if no_refract {
                    r += rim_boost * 0.95;
                    gr += rim_boost * 0.97;
                    b += rim_boost * 1.00;
                } else {
                    r += rim_boost * (0.86 + 0.24 * cr);
                    gr += rim_boost * (0.88 + 0.20 * cg);
                    b += rim_boost * (0.90 + 0.24 * cb);
                }
            }

            let dither = g.dither;
            let ir = (r + dither + 0.5).floor().clamp(0.0, 255.0) as u32;
            let ig = (gr + dither + 0.5).floor().clamp(0.0, 255.0) as u32;
            let ib = (b + dither + 0.5).floor().clamp(0.0, 255.0) as u32;

            self.pill_pixels[idx] = ((ia as u32) << 24) | (ir << 16) | (ig << 8) | ib;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_liquid_glass_capsule_knob(
        &mut self,
        cap_cx: f32,
        cap_cy: f32,
        cap_w: f32,
        cap_h: f32,
        pitch_norm: f32,
        yaw_norm: f32,
        light_bg: bool,
    ) {
        let vol = if self.muted { 0.0 } else { self.display_vol.clamp(0.0, 1.0) };
        render_liquid_glass_capsule_knob(
            &mut self.pill_pixels,
            PILL_W * SS,
            PILL_H * SS,
            cap_cx,
            cap_cy,
            cap_w,
            cap_h,
            vol,
            self.orbit_angle,
            pitch_norm,
            yaw_norm,
            light_bg,
            self.settings.gaming_mode,
            &mut self.knob_src,
        );
    }

    fn project_pill_3d(
        &mut self,
        pitch_deg: f32,
        yaw_deg: f32,
        pitch_norm: f32,
        _yaw_norm: f32,
        light_bg: bool,
    ) {
        let pw = PILL_W * SS;
        let ph = PILL_H * SS;
        let off_x = (CANVAS_W - PILL_W) / 2;
        let off_y = (CANVAS_H - PILL_H) / 2;

        if pitch_deg.abs() < 0.08 && yaw_deg.abs() < 0.08 {
            self.last_frame_flat = true;
            self.out_pixels.fill(0);
            for y in 0..PILL_H {
                let sy = (y * SS) as usize;
                let dst_row = ((y + off_y) * CANVAS_W + off_x) as usize;
                for x in 0..PILL_W {
                    let sx = (x * SS) as usize;
                    let c00 = self.pill_pixels[sy * pw as usize + sx];
                    let c10 = self.pill_pixels[sy * pw as usize + sx + 1];
                    let c01 = self.pill_pixels[(sy + 1) * pw as usize + sx];
                    let c11 = self.pill_pixels[(sy + 1) * pw as usize + sx + 1];
                    let a = (((c00 >> 24) & 0xFF) + ((c10 >> 24) & 0xFF) + ((c01 >> 24) & 0xFF) + ((c11 >> 24) & 0xFF) + 2) >> 2;
                    let r = (((c00 >> 16) & 0xFF) + ((c10 >> 16) & 0xFF) + ((c01 >> 16) & 0xFF) + ((c11 >> 16) & 0xFF) + 2) >> 2;
                    let g = (((c00 >> 8) & 0xFF) + ((c10 >> 8) & 0xFF) + ((c01 >> 8) & 0xFF) + ((c11 >> 8) & 0xFF) + 2) >> 2;
                    let b = ((c00 & 0xFF) + (c10 & 0xFF) + (c01 & 0xFF) + (c11 & 0xFF) + 2) >> 2;
                    self.out_pixels[dst_row + x as usize] = (a << 24) | (r << 16) | (g << 8) | b;
                }
            }
            return;
        }

        self.last_frame_flat = false;
        let hi_w = CANVAS_W * SS;
        let hi_h = CANVAS_H * SS;
        self.hi_pixels.fill(0);

        let pr = (pitch_deg as f64) * std::f64::consts::PI / 180.0;
        let yr = (yaw_deg as f64) * std::f64::consts::PI / 180.0;
        let cos_p = pr.cos() as f32;
        let sin_p = pr.sin() as f32;
        let cos_y = yr.cos() as f32;
        let sin_y = yr.sin() as f32;

        let c0x = cos_y;
        let c0y = sin_p * sin_y;
        let c0z = -cos_p * sin_y;
        let c1x = 0.0f32;
        let c1y = cos_p;
        let c1z = sin_p;
        let c2x = sin_y;
        let c2y = -sin_p * cos_y;
        let c2z = cos_p * cos_y;

        const FOCAL: f32 = 340.0;
        let half_w = PILL_W as f32 * 0.5;
        let half_h = PILL_H as f32 * 0.5;
        let inv_ss = 1.0 / SS as f32;
        let center_x = CANVAS_W as f32 * 0.5;
        let center_y = CANVAS_H as f32 * 0.5;
        const SLAB_HALF_THICK: f32 = 2.6;

        let min_y = (((center_y - half_h - 4.5) * SS as f32).floor() as i32).max(0);
        let max_y = (((center_y + half_h + 4.5) * SS as f32).ceil() as i32).min(hi_h - 1);
        let min_x = (((center_x - half_w - 4.5) * SS as f32).floor() as i32).max(0);
        let max_x = (((center_x + half_w + 4.5) * SS as f32).ceil() as i32).min(hi_w - 1);

        for y in min_y..=max_y {
            let sy = y as f32 * inv_ss;
            let dy = sy - center_y;
            let row = (y * hi_w) as usize;

            for x in min_x..=max_x {
                let sx = x as f32 * inv_ss;
                let dx = sx - center_x;

                let denom = dx * c2x + dy * c2y + FOCAL * c2z;
                if denom.abs() < 0.001 {
                    continue;
                }

                let t_front = (-SLAB_HALF_THICK + FOCAL * c2z) / denom;
                let fx_w = t_front * dx - (-SLAB_HALF_THICK * c2x);
                let fy_w = t_front * dy - (-SLAB_HALF_THICK * c2y);
                let fz_w = (-FOCAL + t_front * FOCAL) - (-SLAB_HALF_THICK * c2z);
                let u_front = fx_w * c0x + fy_w * c0y + fz_w * c0z + half_w;
                let v_front = fx_w * c1x + fy_w * c1y + fz_w * c1z + half_h;

                let (fr, fg, fb, fa) =
                    sample_int_grid_rgba(&self.pill_pixels, pw, ph, u_front * SS as f32, v_front * SS as f32);

                let mut out_r = fr;
                let mut out_g = fg;
                let mut out_b = fb;
                let mut out_a = fa;

                if fa < 178.0 {
                    let t_back = (SLAB_HALF_THICK + FOCAL * c2z) / denom;
                    let bx_w = t_back * dx - (SLAB_HALF_THICK * c2x);
                    let by_w = t_back * dy - (SLAB_HALF_THICK * c2y);
                    let bz_w = (-FOCAL + t_back * FOCAL) - (SLAB_HALF_THICK * c2z);
                    let u_back = bx_w * c0x + by_w * c0y + bz_w * c0z + half_w;
                    let v_back = bx_w * c1x + by_w * c1y + bz_w * c1z + half_h;

                    let (br, bg, bb, ba) =
                        sample_int_grid_rgba(&self.pill_pixels, pw, ph, u_back * SS as f32, v_back * SS as f32);

                    if ba > 2.0 {
                        let u_mid = (u_front + u_back) * 0.5;
                        let v_mid = (v_front + v_back) * 0.5;
                        let (mr, mg, mb, ma) = sample_int_grid_rgba(
                            &self.pill_pixels,
                            pw,
                            ph,
                            u_mid * SS as f32,
                            v_mid * SS as f32,
                        );
                        let wall_a = ba.max(ma) * 0.88;
                        if wall_a > out_a {
                            let spec_phase =
                                (u_back - half_w) * 0.045 + (v_back - half_h) * 0.12 + pitch_norm * 2.0;
                            let (sr, sg, sb) = liquid_caustic_spectrum(spec_phase);

                            let wall_r = (br + mr) * 0.5 * 0.80 + sr * 48.0 + if light_bg { 45.0 } else { 32.0 };
                            let wall_g = (bg + mg) * 0.5 * 0.80 + sg * 48.0 + if light_bg { 45.0 } else { 32.0 };
                            let wall_b = (bb + mb) * 0.5 * 0.80 + sb * 54.0 + if light_bg { 50.0 } else { 40.0 };

                            let front_mix = fa / 255.0;
                            out_r = wall_r * (1.0 - front_mix) + fr * front_mix;
                            out_g = wall_g * (1.0 - front_mix) + fg * front_mix;
                            out_b = wall_b * (1.0 - front_mix) + fb * front_mix;
                            out_a = out_a.max(wall_a);
                        }
                    }
                }

                if out_a <= 0.5 {
                    continue;
                }
                let ia = (out_a.round().clamp(0.0, 255.0)) as u32;
                let ir = (out_r.round().clamp(0.0, 255.0)) as u32;
                let ig = (out_g.round().clamp(0.0, 255.0)) as u32;
                let ib = (out_b.round().clamp(0.0, 255.0)) as u32;
                self.hi_pixels[row + x as usize] = (ia << 24) | (ir << 16) | (ig << 8) | ib;
            }
        }

        for y in 0..CANVAS_H {
            let sy = (y * SS) as usize;
            let dst_row = (y * CANVAS_W) as usize;
            for x in 0..CANVAS_W {
                let sx = (x * SS) as usize;
                let c00 = self.hi_pixels[sy * hi_w as usize + sx];
                let c10 = self.hi_pixels[sy * hi_w as usize + sx + 1];
                let c01 = self.hi_pixels[(sy + 1) * hi_w as usize + sx];
                let c11 = self.hi_pixels[(sy + 1) * hi_w as usize + sx + 1];
                let a = (((c00 >> 24) & 0xFF) + ((c10 >> 24) & 0xFF) + ((c01 >> 24) & 0xFF) + ((c11 >> 24) & 0xFF) + 2) >> 2;
                let r = (((c00 >> 16) & 0xFF) + ((c10 >> 16) & 0xFF) + ((c01 >> 16) & 0xFF) + ((c11 >> 16) & 0xFF) + 2) >> 2;
                let g = (((c00 >> 8) & 0xFF) + ((c10 >> 8) & 0xFF) + ((c01 >> 8) & 0xFF) + ((c11 >> 8) & 0xFF) + 2) >> 2;
                let b = ((c00 & 0xFF) + (c10 & 0xFF) + (c01 & 0xFF) + (c11 & 0xFF) + 2) >> 2;
                self.out_pixels[dst_row + x as usize] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
}

/// Renders a clean, studio-neutral preview PNG showing only the finished
/// LiquidGlass Volume OSD over smooth dark (64%) and light (100%) surfaces.
pub fn render_preview_to_file(out_path: &str, settings: AppSettings) -> std::io::Result<()> {
    let w = 480i32;
    let h = 240i32;
    let mut scene = vec![0xFF00_0000u32; (w * h) as usize];

    for y in 0..h {
        let fx_center = |x: i32| -> f32 {
            let dx = (x as f32 / w as f32 - 0.5) * 2.0;
            (1.0 - dx * dx * 0.35).clamp(0.65, 1.0)
        };
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let vig = fx_center(x);
            if y < h / 2 {
                // Clean dark studio slate gradient (no grid or distracting blobs)
                let fy = y as f32 / (h / 2) as f32;
                let r = (20.0 + 7.0 * fy) * vig;
                let g = (23.0 + 8.0 * fy) * vig;
                let b = (31.0 + 10.0 * fy) * vig;
                scene[idx] = 0xFF00_0000
                    | ((r.round().clamp(0.0, 255.0) as u32) << 16)
                    | ((g.round().clamp(0.0, 255.0) as u32) << 8)
                    | (b.round().clamp(0.0, 255.0) as u32);
            } else {
                // Clean soft light surface gradient (no grid or stripe)
                let fy = (y - h / 2) as f32 / (h / 2) as f32;
                let r = 232.0 + 11.0 * fy * vig;
                let g = 236.0 + 10.0 * fy * vig;
                let b = 244.0 + 8.0 * fy * vig;
                scene[idx] = 0xFF00_0000
                    | ((r.round().clamp(0.0, 255.0) as u32) << 16)
                    | ((g.round().clamp(0.0, 255.0) as u32) << 8)
                    | (b.round().clamp(0.0, 255.0) as u32);
            }
        }
    }

    let mut engine = OsdEngine::new(settings);
    let cap_x = (w - BG_W) / 2;
    let mut src = vec![0u32; (BG_W * BG_H) as usize];

    // Top panel: Dark mode 64%
    let cap_y1 = (h / 4) - BG_H / 2;
    for yy in 0..BG_H {
        let srow = ((cap_y1 + yy) * w + cap_x) as usize;
        let drow = (yy * BG_W) as usize;
        src[drow..drow + BG_W as usize].copy_from_slice(&scene[srow..srow + BG_W as usize]);
    }
    engine.set_background_from_pixels(&src);
    engine.display_vol = 0.64;
    engine.target_vol = 0.64;
    engine.pitch_deg = 0.0;
    engine.yaw_deg = 0.0;
    engine.pulse = 0.0;
    engine.compose_frame_pixels();
    blend_osd_over_scene(&mut scene, w, (w - CANVAS_W) / 2, (h / 4) - CANVAS_H / 2, &engine.out_pixels);

    // Bottom panel: Light mode 100%
    let cap_y2 = (h * 3 / 4) - BG_H / 2;
    for yy in 0..BG_H {
        let srow = ((cap_y2 + yy) * w + cap_x) as usize;
        let drow = (yy * BG_W) as usize;
        src[drow..drow + BG_W as usize].copy_from_slice(&scene[srow..srow + BG_W as usize]);
    }
    engine.set_background_from_pixels(&src);
    engine.display_vol = 1.00;
    engine.target_vol = 1.00;
    engine.pitch_deg = 0.0;
    engine.yaw_deg = 0.0;
    engine.pulse = 0.0;
    engine.compose_frame_pixels();
    blend_osd_over_scene(&mut scene, w, (w - CANVAS_W) / 2, (h * 3 / 4) - CANVAS_H / 2, &engine.out_pixels);

    png::write_argb_png(out_path, w as u32, h as u32, &scene)
}

fn blend_osd_over_scene(scene: &mut [u32], scene_w: i32, dst_x: i32, dst_y: i32, osd: &[u32]) {
    for y in 0..CANVAS_H {
        for x in 0..CANVAS_W {
            let fg = osd[(y * CANVAS_W + x) as usize];
            let fa = ((fg >> 24) & 0xFF) as f32 / 255.0;
            if fa <= 0.001 {
                continue;
            }
            let bg = scene[((dst_y + y) * scene_w + (dst_x + x)) as usize];
            let br = ((bg >> 16) & 0xFF) as f32;
            let bg_c = ((bg >> 8) & 0xFF) as f32;
            let bb = (bg & 0xFF) as f32;
            let fr = ((fg >> 16) & 0xFF) as f32;
            let fg_c = ((fg >> 8) & 0xFF) as f32;
            let fb = (fg & 0xFF) as f32;
            let nr = (br * (1.0 - fa) + fr * fa).round().clamp(0.0, 255.0) as u32;
            let ng = (bg_c * (1.0 - fa) + fg_c * fa).round().clamp(0.0, 255.0) as u32;
            let nb = (bb * (1.0 - fa) + fb * fa).round().clamp(0.0, 255.0) as u32;
            scene[((dst_y + y) * scene_w + (dst_x + x)) as usize] = 0xFF00_0000 | (nr << 16) | (ng << 8) | nb;
        }
    }
}

pub fn box_blur_h(src: &[u32], dst: &mut [u32], w: i32, h: i32, r: i32) {
    let denom = (r * 2 + 1) as u32;
    let mul = (65536u32 / denom) + 1;
    for y in 0..h {
        let row = (y * w) as usize;
        let mut sum_r = 0i32;
        let mut sum_g = 0i32;
        let mut sum_b = 0i32;
        for i in -r..=r {
            let c = src[row + i.clamp(0, w - 1) as usize];
            sum_r += ((c >> 16) & 0xFF) as i32;
            sum_g += ((c >> 8) & 0xFF) as i32;
            sum_b += (c & 0xFF) as i32;
        }
        for x in 0..w {
            let r_out = ((sum_r as u32 * mul) >> 16).min(255);
            let g_out = ((sum_g as u32 * mul) >> 16).min(255);
            let b_out = ((sum_b as u32 * mul) >> 16).min(255);
            dst[row + x as usize] = 0xFF00_0000 | (r_out << 16) | (g_out << 8) | b_out;
            let add_x = (x + r + 1).min(w - 1) as usize;
            let rem_x = (x - r).max(0) as usize;
            let c_add = src[row + add_x];
            let c_rem = src[row + rem_x];
            sum_r += ((c_add >> 16) & 0xFF) as i32 - ((c_rem >> 16) & 0xFF) as i32;
            sum_g += ((c_add >> 8) & 0xFF) as i32 - ((c_rem >> 8) & 0xFF) as i32;
            sum_b += (c_add & 0xFF) as i32 - (c_rem & 0xFF) as i32;
        }
    }
}

pub fn box_blur_v(src: &[u32], dst: &mut [u32], w: i32, h: i32, r: i32) {
    let denom = (r * 2 + 1) as u32;
    let mul = (65536u32 / denom) + 1;
    let wu = w as usize;
    for x in 0..w {
        let xu = x as usize;
        let mut sum_r = 0i32;
        let mut sum_g = 0i32;
        let mut sum_b = 0i32;
        for i in -r..=r {
            let c = src[i.clamp(0, h - 1) as usize * wu + xu];
            sum_r += ((c >> 16) & 0xFF) as i32;
            sum_g += ((c >> 8) & 0xFF) as i32;
            sum_b += (c & 0xFF) as i32;
        }
        for y in 0..h {
            let r_out = ((sum_r as u32 * mul) >> 16).min(255);
            let g_out = ((sum_g as u32 * mul) >> 16).min(255);
            let b_out = ((sum_b as u32 * mul) >> 16).min(255);
            dst[y as usize * wu + xu] = 0xFF00_0000 | (r_out << 16) | (g_out << 8) | b_out;
            let add_y = (y + r + 1).min(h - 1) as usize;
            let rem_y = (y - r).max(0) as usize;
            let c_add = src[add_y * wu + xu];
            let c_rem = src[rem_y * wu + xu];
            sum_r += ((c_add >> 16) & 0xFF) as i32 - ((c_rem >> 16) & 0xFF) as i32;
            sum_g += ((c_add >> 8) & 0xFF) as i32 - ((c_rem >> 8) & 0xFF) as i32;
            sum_b += (c_add & 0xFF) as i32 - (c_rem & 0xFF) as i32;
        }
    }
}

#[inline]
pub fn sd_rounded_box(px: f32, py: f32, half_w: f32, half_h: f32, r: f32) -> f32 {
    let qx = px.abs() - (half_w - r);
    let qy = py.abs() - (half_h - r);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
pub fn rounded_box_gradient(px: f32, py: f32, half_w: f32, half_h: f32, r: f32) -> (f32, f32) {
    let dx = px.abs() - (half_w - r);
    let dy = py.abs() - (half_h - r);
    if dx > 0.0 || dy > 0.0 {
        let cx = dx.max(0.0);
        let cy = dy.max(0.0);
        let len = (cx * cx + cy * cy).sqrt() + 0.0001;
        let sx = if px >= 0.0 { 1.0 } else { -1.0 };
        let sy = if py >= 0.0 { 1.0 } else { -1.0 };
        (sx * (cx / len), sy * (cy / len))
    } else if dx > dy {
        (if px >= 0.0 { 1.0 } else { -1.0 }, 0.0)
    } else {
        (0.0, if py >= 0.0 { 1.0 } else { -1.0 })
    }
}

#[inline]
pub fn liquid_caustic_spectrum(t: f32) -> (f32, f32, f32) {
    let mut r = 0.50 + 0.50 * (t + 0.35).cos();
    let mut g = 0.48 + 0.48 * (t + 2.25).cos();
    let mut b = 0.54 + 0.46 * (t + 4.10).cos();
    let mx = r.max(g.max(b));
    let mn = r.min(g.min(b));
    let mid = (mx + mn) * 0.5;
    r = (mid + (r - mid) * 1.25).clamp(0.0, 1.0);
    g = (mid + (g - mid) * 1.25).clamp(0.0, 1.0);
    b = (mid + (b - mid) * 1.25).clamp(0.0, 1.0);
    (r, g, b)
}

#[inline]
fn sample_buffer(buf: &[u32], bg_x: f32, bg_y: f32) -> (f32, f32, f32) {
    if buf.is_empty() {
        return (24.0, 28.0, 38.0);
    }
    let x0 = (bg_x.floor() as i32).clamp(0, BG_W - 1);
    let y0 = (bg_y.floor() as i32).clamp(0, BG_H - 1);
    let x1 = (x0 + 1).min(BG_W - 1);
    let y1 = (y0 + 1).min(BG_H - 1);
    let fx = (bg_x - x0 as f32).clamp(0.0, 1.0);
    let fy = (bg_y - y0 as f32).clamp(0.0, 1.0);

    let c00 = buf[(y0 * BG_W + x0) as usize];
    let c10 = buf[(y0 * BG_W + x1) as usize];
    let c01 = buf[(y1 * BG_W + x0) as usize];
    let c11 = buf[(y1 * BG_W + x1) as usize];

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    let r = ((c00 >> 16) & 0xFF) as f32 * w00
        + ((c10 >> 16) & 0xFF) as f32 * w10
        + ((c01 >> 16) & 0xFF) as f32 * w01
        + ((c11 >> 16) & 0xFF) as f32 * w11;
    let g = ((c00 >> 8) & 0xFF) as f32 * w00
        + ((c10 >> 8) & 0xFF) as f32 * w10
        + ((c01 >> 8) & 0xFF) as f32 * w01
        + ((c11 >> 8) & 0xFF) as f32 * w11;
    let b = (c00 & 0xFF) as f32 * w00
        + (c10 & 0xFF) as f32 * w10
        + (c01 & 0xFF) as f32 * w01
        + (c11 & 0xFF) as f32 * w11;
    (r, g, b)
}

#[inline]
fn sample_int_grid(buf: &[u32], w: i32, h: i32, fx_pos: f32, fy_pos: f32) -> (f32, f32, f32) {
    let x0 = (fx_pos.floor() as i32).clamp(0, w - 1);
    let y0 = (fy_pos.floor() as i32).clamp(0, h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = (fx_pos - x0 as f32).clamp(0.0, 1.0);
    let fy = (fy_pos - y0 as f32).clamp(0.0, 1.0);

    let c00 = buf[(y0 * w + x0) as usize];
    let c10 = buf[(y0 * w + x1) as usize];
    let c01 = buf[(y1 * w + x0) as usize];
    let c11 = buf[(y1 * w + x1) as usize];

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    let r = ((c00 >> 16) & 0xFF) as f32 * w00
        + ((c10 >> 16) & 0xFF) as f32 * w10
        + ((c01 >> 16) & 0xFF) as f32 * w01
        + ((c11 >> 16) & 0xFF) as f32 * w11;
    let g = ((c00 >> 8) & 0xFF) as f32 * w00
        + ((c10 >> 8) & 0xFF) as f32 * w10
        + ((c01 >> 8) & 0xFF) as f32 * w01
        + ((c11 >> 8) & 0xFF) as f32 * w11;
    let b = (c00 & 0xFF) as f32 * w00
        + (c10 & 0xFF) as f32 * w10
        + (c01 & 0xFF) as f32 * w01
        + (c11 & 0xFF) as f32 * w11;
    (r, g, b)
}

#[inline]
fn sample_int_grid_rgba(buf: &[u32], w: i32, h: i32, fx_pos: f32, fy_pos: f32) -> (f32, f32, f32, f32) {
    if fx_pos < -0.5 || fx_pos > w as f32 - 0.5 || fy_pos < -0.5 || fy_pos > h as f32 - 0.5 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let x0 = (fx_pos.floor() as i32).clamp(0, w - 1);
    let y0 = (fy_pos.floor() as i32).clamp(0, h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = (fx_pos - x0 as f32).clamp(0.0, 1.0);
    let fy = (fy_pos - y0 as f32).clamp(0.0, 1.0);

    let c00 = buf[(y0 * w + x0) as usize];
    let c10 = buf[(y0 * w + x1) as usize];
    let c01 = buf[(y1 * w + x0) as usize];
    let c11 = buf[(y1 * w + x1) as usize];

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    let a = ((c00 >> 24) & 0xFF) as f32 * w00
        + ((c10 >> 24) & 0xFF) as f32 * w10
        + ((c01 >> 24) & 0xFF) as f32 * w01
        + ((c11 >> 24) & 0xFF) as f32 * w11;
    let r = ((c00 >> 16) & 0xFF) as f32 * w00
        + ((c10 >> 16) & 0xFF) as f32 * w10
        + ((c01 >> 16) & 0xFF) as f32 * w01
        + ((c11 >> 16) & 0xFF) as f32 * w11;
    let g = ((c00 >> 8) & 0xFF) as f32 * w00
        + ((c10 >> 8) & 0xFF) as f32 * w10
        + ((c01 >> 8) & 0xFF) as f32 * w01
        + ((c11 >> 8) & 0xFF) as f32 * w11;
    let b = (c00 & 0xFF) as f32 * w00
        + (c10 & 0xFF) as f32 * w10
        + (c01 & 0xFF) as f32 * w01
        + (c11 & 0xFF) as f32 * w11;
    (r, g, b, a)
}

/// Renders the exact LiquidGlass refracting capsule knob (contact shadow, chromatic
/// edge refraction, prismatic caustic ring, inner depth cushion, dual specular rim,
/// sliding top glint, and right-tip / bottom-edge micro-glints) onto any 2x SS straight
/// ARGB8888 buffer. Used 1:1 by both the collapsed pill and the expanded mixer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_liquid_glass_capsule_knob(
    buf: &mut [u32],
    w: i32,
    h: i32,
    cap_cx: f32,
    cap_cy: f32,
    cap_w: f32,
    cap_h: f32,
    vol: f32,
    orbit: f32,
    pitch_norm: f32,
    yaw_norm: f32,
    light_bg: bool,
    gaming_mode: bool,
    scratch: &mut Vec<u32>,
) {
    let inv_ss = 1.0 / SS as f32;
    let half_w = cap_w * 0.5;
    let half_h = cap_h * 0.5;
    let radius = half_h;

    let min_x = (((cap_cx - half_w - 6.0) * SS as f32).floor() as i32).max(0);
    let max_x = (((cap_cx + half_w + 6.0) * SS as f32).ceil() as i32).min(w - 1);
    let min_y = (((cap_cy - half_h - 5.0) * SS as f32).floor() as i32).max(0);
    let max_y = (((cap_cy + half_h + 7.0) * SS as f32).ceil() as i32).min(h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    if gaming_mode {
        let (fill_r, fill_g, fill_b) = sample_int_grid(
            buf,
            w,
            h,
            (cap_cx - 2.0) * SS as f32,
            cap_cy * SS as f32,
        );
        for y in min_y..=max_y {
            let py = y as f32 * inv_ss;
            let ly = py - cap_cy;
            let row = (y * w) as usize;
            for x in min_x..=max_x {
                let px = x as f32 * inv_ss;
                let lx = px - cap_cx;
                let sd = sd_rounded_box(lx, ly, half_w, half_h, radius);
                if sd > 0.65 {
                    continue;
                }
                let orig = buf[row + x as usize];
                let orig_a = (orig >> 24) & 0xFF;
                if orig_a == 0 {
                    continue;
                }
                let alpha = (0.65 - sd).clamp(0.0, 1.0);
                let (kr, kg, kb) = if (-sd) < 1.25 {
                    (236.0, 242.0, 250.0)
                } else {
                    (
                        (fill_r * 1.08 + 14.0).min(255.0),
                        (fill_g * 1.08 + 14.0).min(255.0),
                        (fill_b * 1.08 + 14.0).min(255.0),
                    )
                };
                let orig_r = ((orig >> 16) & 0xFF) as f32;
                let orig_g = ((orig >> 8) & 0xFF) as f32;
                let orig_b = (orig & 0xFF) as f32;
                let ir = (orig_r + (kr - orig_r) * alpha).round().clamp(0.0, 255.0) as u32;
                let ig = (orig_g + (kg - orig_g) * alpha).round().clamp(0.0, 255.0) as u32;
                let ib = (orig_b + (kb - orig_b) * alpha).round().clamp(0.0, 255.0) as u32;
                let knob_a = (orig_a as f32 + (244.0 - orig_a as f32).max(0.0) * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u32;
                buf[row + x as usize] = (knob_a << 24) | (ir << 16) | (ig << 8) | ib;
            }
        }
        return;
    }

    // Copy only the knob bounding box into scratch (fast for multi-knob mixer).
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    let needed = (bw * bh) as usize;
    if scratch.len() < needed {
        scratch.resize(needed, 0);
    }
    for dy in 0..bh {
        let src_start = ((min_y + dy) * w + min_x) as usize;
        let dst_start = (dy * bw) as usize;
        scratch[dst_start..dst_start + bw as usize]
            .copy_from_slice(&buf[src_start..src_start + bw as usize]);
    }
    let tilt_mag = pitch_norm.abs().max(yaw_norm.abs());

    // Contact shadow beneath the knob
    let sh_off_x = -yaw_norm * 1.4;
    let sh_off_y = 1.6 + pitch_norm * 0.8;
    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let ly = py - (cap_cy + sh_off_y);
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let lx = px - (cap_cx + sh_off_x);
            let sd_shadow = sd_rounded_box(lx, ly, half_w, half_h, radius);
            if sd_shadow < 4.0 && sd_shadow > -1.0 {
                let argb = buf[row + x as usize];
                let a = (argb >> 24) & 0xFF;
                if a == 0 {
                    continue;
                }
                let s = (1.0 - sd_shadow.max(0.0) / 4.0).max(0.0);
                let dark = 1.0 - s * s * if light_bg { 0.14 } else { 0.22 };
                let r = (((argb >> 16) & 0xFF) as f32 * dark) as u32;
                let g = (((argb >> 8) & 0xFF) as f32 * dark) as u32;
                let b = ((argb & 0xFF) as f32 * dark) as u32;
                buf[row + x as usize] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }

    // Refracted glass body, prismatic rim band, inner depth cushion, dual specular rim
    let min_xf = min_x as f32;
    let min_yf = min_y as f32;
    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let ly = py - cap_cy;
        let row = (y * w) as usize;
        let bayer_row = ((y & 3) << 2) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let lx = px - cap_cx;
            let sd = sd_rounded_box(lx, ly, half_w, half_h, radius);
            if sd > 0.35 {
                continue;
            }

            let orig = buf[row + x as usize];
            let orig_a = (orig >> 24) & 0xFF;
            if orig_a == 0 {
                continue;
            }

            let alpha = ((0.28 - sd) / 0.56).clamp(0.0, 1.0);
            let depth = (-sd).max(0.0);
            let (nx, ny) = rounded_box_gradient(lx, ly, half_w, half_h, radius);

            let edge_t = (1.0 - depth / 4.5).max(0.0);
            let edge_curve = edge_t * edge_t;
            let sx = (cap_cx + lx * 0.70 - nx * edge_curve * 3.8) * SS as f32 - min_xf;
            let sy = (cap_cy + ly * 0.48 - ny * edge_curve * 3.8) * SS as f32 - min_yf;
            let disp = edge_curve * 1.25 * SS as f32;

            let (r_r, _, _) = sample_int_grid(scratch, bw, bh, sx + nx * disp, sy + ny * disp);
            let (_, g_g, _) = sample_int_grid(scratch, bw, bh, sx, sy);
            let (_, _, b_b) = sample_int_grid(scratch, bw, bh, sx - nx * disp, sy - ny * disp);

            let mut r = r_r * 1.05;
            let mut g = g_g * 1.05;
            let mut b = b_b * 1.05;

            let theta_k = ly.atan2(lx * 0.55);
            let orb_k = theta_k - orbit;
            let k_wave = (orb_k * 2.0 + depth * 0.45).sin();
            let k_phase = orb_k * 1.6 + k_wave * 0.8 + cap_cx * 0.03;
            let (pr, pg, pb) = liquid_caustic_spectrum(k_phase);

            let prism_mask = (-((depth - 1.2) / 1.1).powi(2)).exp();
            let prism_amp = prism_mask * ((if light_bg { 54.0 } else { 66.0 }) + tilt_mag * 28.0);
            r += pr * prism_amp;
            g += pg * prism_amp;
            b += pb * prism_amp;

            let inner_depth = (-((depth - 2.3) / 0.85).powi(2)).exp();
            let inner_dark = 1.0 - inner_depth * if light_bg { 0.10 } else { 0.16 };
            r *= inner_dark;
            g *= inner_dark;
            b *= inner_dark;

            let dual_arc_k = (0.5 + 0.5 * (2.0 * orb_k).cos()).powi(2);
            let base_arc_k = (0.5 + 0.5 * (2.0 * (theta_k - 0.7)).cos()).powf(2.2);
            let spec_arc = dual_arc_k * 0.72 + base_arc_k * 0.38;
            let rim = (-((depth - 0.36) / 0.40).powi(2)).exp()
                * (0.28 + spec_arc)
                * if light_bg { 164.0 } else { 196.0 };

            r += rim * (0.85 + 0.25 * pr);
            g += rim * (0.88 + 0.20 * pg);
            b += rim * (0.88 + 0.25 * pb);

            let dither = BAYER_4X4[bayer_row + (x as usize & 3)];
            let orig_r = ((orig >> 16) & 0xFF) as f32;
            let orig_g = ((orig >> 8) & 0xFF) as f32;
            let orig_b = (orig & 0xFF) as f32;

            let ir = (orig_r + (r - orig_r) * alpha + dither + 0.5).floor().clamp(0.0, 255.0) as u32;
            let ig = (orig_g + (g - orig_g) * alpha + dither + 0.5).floor().clamp(0.0, 255.0) as u32;
            let ib = (orig_b + (b - orig_b) * alpha + dither + 0.5).floor().clamp(0.0, 255.0) as u32;

            let knob_a = (orig_a as f32 + (244.0 - orig_a as f32).max(0.0) * alpha)
                .round()
                .clamp(0.0, 255.0) as u32;
            buf[row + x as usize] = (knob_a << 24) | (ir << 16) | (ig << 8) | ib;
        }
    }

    // Sliding top specular glint + right-tip & bottom-edge micro-glints
    let vol = vol.clamp(0.0, 1.0);
    let start_lx = half_w * 0.68;
    let end_lx = -half_w * 0.78;
    let k_glint_lx = start_lx + (end_lx - start_lx) * vol;
    let straight_half = (half_w - radius).max(0.0);
    let dx_arc = (k_glint_lx.abs() - straight_half).max(0.0);
    let rim_y = -(radius * radius - dx_arc * dx_arc).max(0.0).sqrt();
    let k_glint_ly = rim_y + 0.15;

    let g_halo_amp = if light_bg { 36.0 } else { 58.0 };
    let g_streak_amp = if light_bg { 86.0 } else { 138.0 };
    let g_core_amp = if light_bg { 145.0 } else { 195.0 };

    for y in min_y..=max_y {
        let py = y as f32 * inv_ss;
        let ly = py - cap_cy;
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 * inv_ss;
            let lx = px - cap_cx;
            let sd = sd_rounded_box(lx, ly, half_w, half_h, radius);
            if sd > 3.2 {
                continue;
            }

            let idx = row + x as usize;
            let px_val = buf[idx];
            let pa = (px_val >> 24) & 0xFF;
            if pa == 0 {
                continue;
            }

            let mut add = 0.0f32;
            let dx_g = lx - k_glint_lx;
            let dy_g = ly - k_glint_ly;
            let dist2 = dx_g * dx_g + dy_g * dy_g;
            if dist2 < 95.0 {
                let (nx, ny) = rounded_box_gradient(lx, ly, half_w, half_h, radius);
                let d_tang = dx_g * (-ny) + dy_g * nx;
                let d_perp = dx_g * nx + dy_g * ny;
                let perp = sd + 0.14;
                if d_perp.abs() < 3.6 {
                    let flat_halo = (-(d_tang * d_tang / 28.0 + perp * perp / 1.55)).exp()
                        * g_halo_amp;
                    let flat_streak = (-(d_tang * d_tang / 24.0 + perp * perp / 0.42)).exp()
                        * g_streak_amp;
                    let flat_core = (-(d_tang * d_tang / 6.5 + perp * perp / 0.14)).exp()
                        * g_core_amp;
                    add += flat_halo + flat_streak + flat_core;
                }
            }

            if sd.abs() < 1.2 {
                let edge_mask = (-((sd + 0.30) / 0.42).powi(2)).exp();
                if lx > half_w - half_h * 0.95 {
                    let theta_r = ly.atan2((lx - (half_w - half_h)).max(0.01));
                    let r_tip = (theta_r - (orbit * 0.25).sin() * 0.15).cos().max(0.0).powf(12.0);
                    add += r_tip * edge_mask * if light_bg { 56.0 } else { 92.0 };
                }
                if ly > half_h - 1.6 {
                    let b_dx = lx - (half_w * 0.12 + (orbit * 0.5).cos() * 2.0);
                    add += (-(b_dx * b_dx) / 16.0).exp()
                        * edge_mask
                        * if light_bg { 44.0 } else { 76.0 };
                }
            }

            if add > 0.5 {
                let a_scale = pa as f32 / 255.0;
                let a_scaled = add * a_scale;
                let pr = (((px_val >> 16) & 0xFF) as f32 + a_scaled).round().clamp(0.0, pa as f32) as u32;
                let pg = (((px_val >> 8) & 0xFF) as f32 + a_scaled).round().clamp(0.0, pa as f32) as u32;
                let pb = ((px_val & 0xFF) as f32 + a_scaled).round().clamp(0.0, pa as f32) as u32;
                buf[idx] = (pa << 24) | (pr << 16) | (pg << 8) | pb;
            }
        }
    }
}

/// Blits a 2x-supersampled straight-alpha ARGB region placed at `(off_x2, off_y2)` inside
/// a `(logical_w * SS) x (logical_h * SS)` canvas directly into a premultiplied ARGB buffer
/// of size `dst_w x dst_h`, applying global `opacity` (0..=255). Used by macOS & Linux so
/// scaling from 70% to 200% never upscales past native 2x resolution.
#[allow(clippy::too_many_arguments, dead_code)]
pub fn blit_2x_region_premul_alpha(
    src: &[u32],
    src_w2: i32,
    src_h2: i32,
    off_x2: i32,
    off_y2: i32,
    logical_w: i32,
    logical_h: i32,
    dst: &mut [u32],
    dst_w: i32,
    dst_h: i32,
    opacity: u8,
) {
    dst.fill(0);
    if opacity == 0 || src.is_empty() || src_w2 <= 0 || src_h2 <= 0 || dst_w <= 0 || dst_h <= 0 {
        return;
    }

    let op = opacity as u32;
    let premul = |c: u32| -> u32 {
        let a = (((c >> 24) & 0xFF) * op + 127) / 255;
        if a == 0 {
            0
        } else {
            let r = (((c >> 16) & 0xFF) * a + 127) / 255;
            let g = (((c >> 8) & 0xFF) * a + 127) / 255;
            let b = ((c & 0xFF) * a + 127) / 255;
            (a << 24) | (r << 16) | (g << 8) | b
        }
    };

    let full_w2 = logical_w * SS;
    let full_h2 = logical_h * SS;

    // Exact 200% scale: direct 1:1 native copy from the 2x buffer.
    if dst_w == full_w2 && dst_h == full_h2 {
        let copy_h = src_h2.min(dst_h - off_y2).max(0);
        let copy_w = src_w2.min(dst_w - off_x2).max(0);
        for sy in 0..copy_h {
            let dy = off_y2 + sy;
            if dy < 0 || dy >= dst_h {
                continue;
            }
            let srow = (sy * src_w2) as usize;
            let drow = (dy * dst_w + off_x2) as usize;
            for sx in 0..copy_w {
                let dx = off_x2 + sx;
                if dx < 0 || dx >= dst_w {
                    continue;
                }
                dst[drow + sx as usize] = premul(src[srow + sx as usize]);
            }
        }
        return;
    }

    // Exact 100% scale: fast 2x2 box downsample.
    if dst_w == logical_w && dst_h == logical_h && (off_x2 & 1) == 0 && (off_y2 & 1) == 0 {
        let ox = off_x2 / 2;
        let oy = off_y2 / 2;
        let lh = (src_h2 / 2).min(dst_h - oy).max(0);
        let lw = (src_w2 / 2).min(dst_w - ox).max(0);
        for y in 0..lh {
            let dy = oy + y;
            if dy < 0 || dy >= dst_h {
                continue;
            }
            let sy = (y * 2) as usize;
            let drow = (dy * dst_w + ox) as usize;
            for x in 0..lw {
                let dx = ox + x;
                if dx < 0 || dx >= dst_w {
                    continue;
                }
                let sx = (x * 2) as usize;
                let c00 = src[sy * src_w2 as usize + sx];
                let c10 = src[sy * src_w2 as usize + sx + 1];
                let c01 = src[(sy + 1) * src_w2 as usize + sx];
                let c11 = src[(sy + 1) * src_w2 as usize + sx + 1];
                let a = (((c00 >> 24) & 0xFF) + ((c10 >> 24) & 0xFF) + ((c01 >> 24) & 0xFF) + ((c11 >> 24) & 0xFF) + 2) >> 2;
                let r = (((c00 >> 16) & 0xFF) + ((c10 >> 16) & 0xFF) + ((c01 >> 16) & 0xFF) + ((c11 >> 16) & 0xFF) + 2) >> 2;
                let g = (((c00 >> 8) & 0xFF) + ((c10 >> 8) & 0xFF) + ((c01 >> 8) & 0xFF) + ((c11 >> 8) & 0xFF) + 2) >> 2;
                let b = ((c00 & 0xFF) + (c10 & 0xFF) + (c01 & 0xFF) + (c11 & 0xFF) + 2) >> 2;
                dst[drow + x as usize] = premul((a << 24) | (r << 16) | (g << 8) | b);
            }
        }
        return;
    }

    // General scale (70%-199%): fast premultiplied bilinear resampling from the 2x buffer.
    let inv_sx = full_w2 as f32 / dst_w as f32;
    let inv_sy = full_h2 as f32 / dst_h as f32;
    let max_x = src_w2 - 1;
    let max_y = src_h2 - 1;
    let op_f = op as f32 / 255.0;
    let sample_pm = |ix: i32, iy: i32| -> (f32, f32, f32, f32) {
        if ix < 0 || ix > max_x || iy < 0 || iy > max_y {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let c = src[(iy * src_w2 + ix) as usize];
        let a = ((c >> 24) & 0xFF) as f32 * op_f;
        if a <= 0.0 {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let af = a / 255.0;
        (
            ((c >> 16) & 0xFF) as f32 * af,
            ((c >> 8) & 0xFF) as f32 * af,
            (c & 0xFF) as f32 * af,
            a,
        )
    };

    for dy in 0..dst_h {
        let sy_f = (dy as f32 + 0.5) * inv_sy - 0.5 - off_y2 as f32;
        if sy_f < -1.0 || sy_f > src_h2 as f32 {
            continue;
        }
        let drow = (dy * dst_w) as usize;
        let y0 = sy_f.floor() as i32;
        let y1 = y0 + 1;
        let fy = sy_f - y0 as f32;
        let one_fy = 1.0 - fy;
        for dx in 0..dst_w {
            let sx_f = (dx as f32 + 0.5) * inv_sx - 0.5 - off_x2 as f32;
            if sx_f < -1.0 || sx_f > src_w2 as f32 {
                continue;
            }
            let x0 = sx_f.floor() as i32;
            let x1 = x0 + 1;
            let fx = sx_f - x0 as f32;
            let one_fx = 1.0 - fx;
            let w00 = one_fx * one_fy;
            let w10 = fx * one_fy;
            let w01 = one_fx * fy;
            let w11 = fx * fy;
            let p00 = sample_pm(x0, y0);
            let p10 = sample_pm(x1, y0);
            let p01 = sample_pm(x0, y1);
            let p11 = sample_pm(x1, y1);
            let a = (p00.3 * w00 + p10.3 * w10 + p01.3 * w01 + p11.3 * w11)
                .round()
                .clamp(0.0, 255.0) as u32;
            if a > 0 {
                let r = (p00.0 * w00 + p10.0 * w10 + p01.0 * w01 + p11.0 * w11)
                    .round()
                    .clamp(0.0, a as f32) as u32;
                let g = (p00.1 * w00 + p10.1 * w10 + p01.1 * w01 + p11.1 * w11)
                    .round()
                    .clamp(0.0, a as f32) as u32;
                let b = (p00.2 * w00 + p10.2 * w10 + p01.2 * w01 + p11.2 * w11)
                    .round()
                    .clamp(0.0, a as f32) as u32;
                dst[drow + dx as usize] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_gaming_mode_toggles_and_restores_without_losing_manual_setting() {
        let mut s = AppSettings::default();
        assert!(!s.auto_gaming_mode);
        assert!(!s.gaming_mode);

        let mut engine = OsdEngine::new(s);
        // When auto_gaming_mode is off, fullscreen detection changes nothing.
        assert!(!engine.set_auto_gaming_active(true));
        assert!(!engine.settings.gaming_mode);

        // Turn on auto_gaming_mode while fullscreen is active -> switches on Gaming Mode.
        s.auto_gaming_mode = true;
        engine.apply_settings(s);
        assert!(engine.settings.gaming_mode);
        assert!(!engine.manual_gaming_mode);

        // Game exits -> restores LiquidGlass automatically.
        assert!(engine.set_auto_gaming_active(false));
        assert!(!engine.settings.gaming_mode);
        assert!(!engine.manual_gaming_mode);
    }

    #[test]
    fn blit_2x_region_handles_100_150_200_percent() {
        let src = vec![0x80_FF_00_00u32; (4 * 4) as usize];
        // 100%: 4x4 logical, src 2x2 logical centered at (1, 1) -> (2, 2) in 2x
        let mut d100 = vec![0u32; 4 * 4];
        blit_2x_region_premul_alpha(&src, 4, 4, 2, 2, 4, 4, &mut d100, 4, 4, 255);
        assert_eq!(d100[1 * 4 + 1], 0x80_80_00_00);
        assert_eq!(d100[0], 0);

        // 200%: 8x8 output exact 1:1 copy
        let mut d200 = vec![0u32; 8 * 8];
        blit_2x_region_premul_alpha(&src, 4, 4, 2, 2, 4, 4, &mut d200, 8, 8, 255);
        assert_eq!(d200[2 * 8 + 2], 0x80_80_00_00);
        assert_eq!(d200[0], 0);

        // 150%: 6x6 output with 50% opacity
        let mut d150 = vec![0u32; 6 * 6];
        blit_2x_region_premul_alpha(&src, 4, 4, 2, 2, 4, 4, &mut d150, 6, 6, 128);
        let center = d150[2 * 6 + 2];
        assert!(((center >> 24) & 0xFF) > 50 && ((center >> 24) & 0xFF) < 75);
    }
}
