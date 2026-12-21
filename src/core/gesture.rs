use std::f32::consts::TAU;

use crate::config::GestureDirection;

#[derive(Clone, Copy, Debug)]
struct Sample {
    x: f32,
    y: f32,
    t_ms: u64,
}

/// Lightweight, human-friendly circle mouse gesture recognizer (CW or CCW).
/// Supports a configurable turn range (default 2..=3 turns) or strict exact turn count
/// (e.g. strictly 2 turns), size deadzones (min/max diameter), and minimum speed.
pub struct CircleGestureDetector {
    samples: Vec<Sample>,
    last_trigger_ms: u64,
    has_triggered: bool,
    pub min_turns: u32,
    pub max_turns: u32,
    pub strict_turns: bool,
    pub direction_mode: GestureDirection,
    pub min_extent_px: f32,
    pub max_extent_px: f32,
    pub min_speed_px_s: f32,
}

impl Default for CircleGestureDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl CircleGestureDetector {
    /// Pause longer than this ends the current continuous motion.
    const MAX_GAP_MS: u64 = 240;
    /// Minimum cursor travel between consecutive recorded samples (filters jitter).
    const MIN_STEP_PX: f32 = 7.0;
    /// Cooldown after a successful trigger or canceled excess-circle spin.
    const COOLDOWN_MS: u64 = 1200;
    /// Minimum fraction of turning energy in the dominant direction (rejects figure-8/zigzags).
    const MIN_DIR_CONSISTENCY: f32 = 0.82;
    /// Max aspect ratio so natural oval human circles pass while thin bananas fail.
    const MAX_ASPECT_RATIO: f32 = 2.35;
    /// Maximum relative radius standard deviation (std_dev / avg_radius) for human circles.
    const MAX_RADIAL_CV: f32 = 0.48;
    /// Maximum allowed per-step turning angle (allows fast 30ms-polled circles, blocks hairpins).
    const MAX_STEP_TURN_RAD: f32 = 2.25;

    pub fn new() -> Self {
        Self {
            samples: Vec::with_capacity(128),
            last_trigger_ms: 0,
            has_triggered: false,
            min_turns: 2,
            max_turns: 3,
            strict_turns: false,
            direction_mode: GestureDirection::Both,
            min_extent_px: 42.0,
            max_extent_px: 520.0,
            min_speed_px_s: 220.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_config(
        &mut self,
        min_turns: u32,
        max_turns: u32,
        strict_turns: bool,
        direction_mode: GestureDirection,
        min_size_px: u32,
        max_size_px: u32,
        min_speed_px_s: u32,
    ) {
        self.min_turns = min_turns.clamp(1, 10);
        self.max_turns = max_turns.clamp(self.min_turns, 10);
        self.strict_turns = strict_turns;
        self.direction_mode = direction_mode;
        self.min_extent_px = (min_size_px as f32).clamp(20.0, 300.0);
        self.max_extent_px = (max_size_px as f32).max(self.min_extent_px + 20.0).clamp(80.0, 1200.0);
        self.min_speed_px_s = (min_speed_px_s as f32).clamp(50.0, 2000.0);
    }

    fn effective_max_turns(&self) -> u32 {
        if self.strict_turns {
            self.min_turns
        } else {
            self.max_turns.max(self.min_turns)
        }
    }

    fn required_angle_rad(&self) -> f32 {
        (self.min_turns as f32 - 0.15).max(0.80) * TAU
    }

    fn max_angle_rad(&self) -> f32 {
        (self.effective_max_turns() as f32 + 0.55) * TAU
    }

    /// Extra radians tolerated after reaching `min_turns` while waiting for the mouse to settle.
    /// Exceeding this cancels the spawn (e.g. spinning a 3rd circle when strict=2, or a 4th when range=2..=3).
    pub fn max_extra_rad_while_settling(&self) -> f32 {
        let extra_turns = self.effective_max_turns().saturating_sub(self.min_turns) as f32;
        (extra_turns + 0.65) * TAU
    }

    fn window_ms(&self) -> u64 {
        (850 + self.effective_max_turns() as u64 * 560).clamp(1500, 5600)
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Cancels a pending gesture and applies cooldown (used when user exceeds max allowed circles).
    pub fn cancel_with_cooldown(&mut self, t_ms: u64) {
        self.samples.clear();
        self.last_trigger_ms = t_ms;
        self.has_triggered = true;
    }

    /// Feeds a cursor position sample `(x, y)` at monotonic time `t_ms`.
    /// Returns `Some(direction)` (`+1.0` CW / `-1.0` CCW) when the gesture matches.
    pub fn push(&mut self, x: f32, y: f32, t_ms: u64) -> Option<f32> {
        if self.has_triggered && t_ms.saturating_sub(self.last_trigger_ms) < Self::COOLDOWN_MS {
            return None;
        }

        if let Some(prev) = self.samples.last() {
            if t_ms.saturating_sub(prev.t_ms) > Self::MAX_GAP_MS {
                self.samples.clear();
            } else {
                let d = (x - prev.x).hypot(y - prev.y);
                if d < Self::MIN_STEP_PX {
                    return None;
                }
            }
        }

        self.samples.push(Sample { x, y, t_ms });

        let cutoff = t_ms.saturating_sub(self.window_ms());
        if let Some(first_keep) = self.samples.iter().position(|s| s.t_ms >= cutoff) {
            if first_keep > 0 {
                self.samples.drain(0..first_keep);
            }
        }

        let min_samples = (6 * self.min_turns as usize).max(8);
        if self.samples.len() < min_samples {
            return None;
        }

        let req_rad = self.required_angle_rad();
        let max_rad = self.max_angle_rad();
        let min_path_px = 120.0 * self.min_turns as f32;

        let mut net_angle = 0.0f32;
        let mut abs_angle = 0.0f32;
        let mut path_len = 0.0f32;
        let last = self.samples[self.samples.len() - 1];
        let mut min_x = last.x;
        let mut max_x = last.x;
        let mut min_y = last.y;
        let mut max_y = last.y;

        let mut candidate: Option<f32> = None;

        let mut i = self.samples.len() - 1;
        while i >= 2 {
            let p0 = self.samples[i - 2];
            let p1 = self.samples[i - 1];
            let p2 = self.samples[i];

            let v1x = p1.x - p0.x;
            let v1y = p1.y - p0.y;
            let v2x = p2.x - p1.x;
            let v2y = p2.y - p1.y;

            path_len += v2x.hypot(v2y);
            min_x = min_x.min(p1.x).min(p0.x);
            max_x = max_x.max(p1.x).max(p0.x);
            min_y = min_y.min(p1.y).min(p0.y);
            max_y = max_y.max(p1.y).max(p0.y);

            let cross = v1x * v2y - v1y * v2x;
            let dot = v1x * v2x + v1y * v2y;
            let dtheta = cross.atan2(dot);

            if dtheta.abs() < Self::MAX_STEP_TURN_RAD {
                net_angle += dtheta;
                abs_angle += dtheta.abs();
            }

            if net_angle.abs() >= max_rad {
                self.cancel_with_cooldown(t_ms);
                return None;
            }

            if candidate.is_none() && net_angle.abs() >= req_rad && abs_angle > 0.0 {
                let consistency = net_angle.abs() / abs_angle;
                let w = max_x - min_x;
                let h = max_y - min_y;
                let min_dim = w.min(h);
                let max_dim = w.max(h);
                let aspect = if min_dim > 1.0 { max_dim / min_dim } else { 999.0 };
                let dur_s = (last.t_ms.saturating_sub(p0.t_ms) as f32 / 1000.0).max(0.08);
                let speed = path_len / dur_s;

                if consistency >= Self::MIN_DIR_CONSISTENCY
                    && min_dim >= self.min_extent_px
                    && max_dim <= self.max_extent_px
                    && aspect <= Self::MAX_ASPECT_RATIO
                    && path_len >= min_path_px
                    && speed >= self.min_speed_px_s
                    && self.is_circular_slice(i - 2, path_len, net_angle.abs())
                {
                    let dir = if net_angle >= 0.0 { 1.0 } else { -1.0 };
                    let dir_ok = match self.direction_mode {
                        GestureDirection::Both => true,
                        GestureDirection::LeftOnly => dir < 0.0,
                        GestureDirection::RightOnly => dir > 0.0,
                    };
                    if dir_ok {
                        candidate = Some(dir);
                    }
                }
            }

            i -= 1;
        }

        if let Some(dir) = candidate {
            self.samples.clear();
            self.last_trigger_ms = t_ms;
            self.has_triggered = true;
            return Some(dir);
        }

        None
    }

    /// Rejects non-circular screen navigation, drifting swoops, corner detours,
    /// and separate small loops by checking radial consistency, circumference ratio,
    /// closure, and center stability across both halves of the candidate slice.
    fn is_circular_slice(&self, start_idx: usize, path_len: f32, abs_net_angle: f32) -> bool {
        let slice = &self.samples[start_idx..];
        let n = slice.len();
        if n < 6 {
            return false;
        }
        let inv_n = 1.0 / n as f32;
        let cx = slice.iter().map(|s| s.x).sum::<f32>() * inv_n;
        let cy = slice.iter().map(|s| s.y).sum::<f32>() * inv_n;

        let mut r_sum = 0.0f32;
        let mut r_sq_sum = 0.0f32;
        let mut r_min = f32::MAX;
        for s in slice {
            let r = (s.x - cx).hypot(s.y - cy);
            r_sum += r;
            r_sq_sum += r * r;
            r_min = r_min.min(r);
        }
        let r_avg = r_sum * inv_n;
        if r_avg < self.min_extent_px * 0.32 {
            return false;
        }
        // Reject only extreme interior spikes while allowing natural egg-shaped wrist circles.
        if r_min < r_avg * 0.30 {
            return false;
        }
        let var = (r_sq_sum * inv_n - r_avg * r_avg).max(0.0);
        let cv = var.sqrt() / r_avg;
        if cv > Self::MAX_RADIAL_CV {
            return false;
        }

        // Circumference sanity: actual path length must roughly match `abs_net_angle * r_avg`.
        let expected_len = (abs_net_angle * r_avg).max(1.0);
        let len_ratio = path_len / expected_len;
        if !(0.52..=1.80).contains(&len_ratio) {
            return false;
        }

        // Closure: start and end must stay reasonably close (rejects big drifting helices).
        let first = slice[0];
        let last = slice[n - 1];
        if (last.x - first.x).hypot(last.y - first.y) > r_avg * 1.75 {
            return false;
        }

        // Center stability (for 2+ turns only; each half of a single turn is a semicircle).
        if self.min_turns >= 2 {
            let mid = n / 2;
            let c1x = slice[..mid].iter().map(|s| s.x).sum::<f32>() / mid as f32;
            let c1y = slice[..mid].iter().map(|s| s.y).sum::<f32>() / mid as f32;
            let c2n = (n - mid) as f32;
            let c2x = slice[mid..].iter().map(|s| s.x).sum::<f32>() / c2n;
            let c2y = slice[mid..].iter().map(|s| s.y).sum::<f32>() / c2n;
            let center_drift = (c2x - c1x).hypot(c2y - c1y);
            if center_drift > r_avg * 1.05 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_circle_dt(
        det: &mut CircleGestureDetector,
        turns: f32,
        dir: f32,
        rx: f32,
        ry: f32,
        start_ms: u64,
        step_ms: u64,
    ) -> Option<f32> {
        let steps = (turns * 24.0) as usize;
        let mut res = None;
        for i in 0..=steps {
            let a = dir * (i as f32 / 24.0) * TAU;
            let wobble = (i as f32 * 0.7).sin() * 4.5;
            let drift_x = i as f32 * 0.35;
            let x = 500.0 + (rx + wobble) * a.cos() + drift_x;
            let y = 400.0 + (ry - wobble * 0.6) * a.sin();
            if let Some(d) = det.push(x, y, start_ms + (i as u64) * step_ms) {
                res = Some(d);
            }
        }
        res
    }

    #[test]
    fn triggers_on_two_clockwise_wobbly_circles() {
        let mut det = CircleGestureDetector::new();
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 62.0, 52.0, 0, 20), Some(1.0));
    }

    #[test]
    fn triggers_on_two_ccw_oval_circles() {
        let mut det = CircleGestureDetector::new();
        assert_eq!(feed_circle_dt(&mut det, 2.05, -1.0, 85.0, 44.0, 0, 20), Some(-1.0));
    }

    #[test]
    fn rejects_single_circle_by_default() {
        let mut det = CircleGestureDetector::new();
        assert_eq!(feed_circle_dt(&mut det, 1.0, 1.0, 60.0, 60.0, 0, 20), None);
    }

    #[test]
    fn triggers_on_single_circle_when_configured() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(1, 2, false, GestureDirection::Both, 40, 500, 150);
        assert_eq!(feed_circle_dt(&mut det, 1.0, 1.0, 60.0, 60.0, 0, 20), Some(1.0));
    }

    #[test]
    fn range_vs_strict_extra_rad_differs() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(2, 3, false, GestureDirection::Both, 42, 520, 220);
        assert!((det.max_extra_rad_while_settling() - 1.65 * TAU).abs() < 0.01);
        det.apply_config(2, 3, true, GestureDirection::Both, 42, 520, 220);
        assert!((det.max_extra_rad_while_settling() - 0.65 * TAU).abs() < 0.01);
    }

    #[test]
    fn rejects_circle_smaller_than_deadzone() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(2, 3, false, GestureDirection::Both, 90, 400, 150);
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 30.0, 30.0, 0, 20), None);
    }

    #[test]
    fn rejects_circle_larger_than_max_deadzone() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(2, 3, false, GestureDirection::Both, 40, 120, 150);
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 100.0, 100.0, 0, 20), None);
    }

    #[test]
    fn rejects_too_slow_circles() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(2, 3, false, GestureDirection::Both, 40, 500, 700);
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 52.0, 52.0, 0, 80), None);
    }

    #[test]
    fn rejects_straight_back_and_forth() {
        let mut det = CircleGestureDetector::new();
        for i in 0..60 {
            let phase = (i % 10) as f32;
            let x = 300.0 + if (i / 10) % 2 == 0 { phase * 18.0 } else { (10.0 - phase) * 18.0 };
            assert_eq!(det.push(x, 400.0, i as u64 * 20), None);
        }
    }

    #[test]
    fn respects_cooldown_after_trigger() {
        let mut det = CircleGestureDetector::new();
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 60.0, 60.0, 0, 20), Some(1.0));
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 60.0, 60.0, 1050, 20), None);
    }

    #[test]
    fn direction_filter_left_and_right_only() {
        let mut left_only = CircleGestureDetector::new();
        left_only.apply_config(2, 3, false, GestureDirection::LeftOnly, 42, 520, 220);
        assert_eq!(feed_circle_dt(&mut left_only, 2.0, 1.0, 60.0, 60.0, 0, 20), None);
        assert_eq!(feed_circle_dt(&mut left_only, 2.0, -1.0, 60.0, 60.0, 2000, 20), Some(-1.0));

        let mut right_only = CircleGestureDetector::new();
        right_only.apply_config(2, 3, false, GestureDirection::RightOnly, 42, 520, 220);
        assert_eq!(feed_circle_dt(&mut right_only, 2.0, -1.0, 60.0, 60.0, 0, 20), None);
        assert_eq!(feed_circle_dt(&mut right_only, 2.0, 1.0, 60.0, 60.0, 2000, 20), Some(1.0));
    }

    #[test]
    fn rejects_drifting_ui_swoop_and_helix() {
        let mut det = CircleGestureDetector::new();
        let mut res = None;
        for i in 0..=60 {
            let a = (i as f32 / 24.0) * TAU;
            let x = 300.0 + i as f32 * 5.2 + 55.0 * a.cos();
            let y = 400.0 + 55.0 * a.sin();
            if let Some(d) = det.push(x, y, i as u64 * 20) {
                res = Some(d);
            }
        }
        assert_eq!(res, None);
    }

    #[test]
    fn rejects_thin_elongated_banana_swoop() {
        let mut det = CircleGestureDetector::new();
        assert_eq!(feed_circle_dt(&mut det, 2.2, 1.0, 130.0, 50.0, 0, 20), None);
    }

    #[test]
    fn rejects_lopsided_non_circular_detour() {
        let mut det = CircleGestureDetector::new();
        // Big cross-screen detour with wildly drifting center and flat edge.
        let pts = [
            (120.0, 200.0), (260.0, 200.0), (420.0, 200.0), (440.0, 280.0),
            (380.0, 310.0), (220.0, 310.0), (140.0, 290.0), (160.0, 220.0),
            (280.0, 210.0), (480.0, 220.0), (620.0, 280.0), (610.0, 440.0),
            (460.0, 460.0), (310.0, 430.0), (240.0, 330.0), (340.0, 240.0),
            (520.0, 250.0),
        ];
        let mut res = None;
        for (i, &(x, y)) in pts.iter().enumerate() {
            if let Some(d) = det.push(x, y, i as u64 * 45) {
                res = Some(d);
            }
        }
        assert_eq!(res, None);
    }

    #[test]
    fn triggers_on_fast_sloppy_wrist_circle_30ms() {
        let mut det = CircleGestureDetector::new();
        // Fast human circle sampled at 30ms with significant drift & oval wobble
        let mut res = None;
        for i in 0..=26 {
            let a = (i as f32 / 11.0) * TAU;
            let wobble = (i as f32 * 1.1).sin() * 11.0;
            let x = 500.0 + i as f32 * 1.6 + (54.0 + wobble) * a.cos();
            let y = 400.0 + (42.0 - wobble * 0.5) * a.sin();
            if let Some(d) = det.push(x, y, i as u64 * 30) {
                res = Some(d);
            }
        }
        assert_eq!(res, Some(1.0));
    }
}
