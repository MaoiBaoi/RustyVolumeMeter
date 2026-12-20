use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug)]
struct Sample {
    x: f32,
    y: f32,
    t_ms: u64,
}

/// Lightweight, human-friendly **exactly-2-circle** mouse gesture recognizer (CW or CCW).
/// Uses cumulative turning angle over a rolling time window with configurable size
/// deadzones (min/max diameter) and minimum speed.
pub struct CircleGestureDetector {
    samples: Vec<Sample>,
    last_trigger_ms: u64,
    has_triggered: bool,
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
    /// Maximum age of points kept in the rolling gesture buffer.
    const WINDOW_MS: u64 = 1900;
    /// Pause longer than this ends the current continuous motion.
    const MAX_GAP_MS: u64 = 240;
    /// Minimum cursor travel between consecutive recorded samples (filters jitter).
    const MIN_STEP_PX: f32 = 7.0;
    /// Cooldown after a successful trigger or canceled 3+ circle spin.
    const COOLDOWN_MS: u64 = 1200;
    /// Trigger threshold: ~1.85 full turns (forgiving for human-drawn 2 circles).
    const REQUIRED_ANGLE_RAD: f32 = TAU * 1.85;
    /// If the user keeps spinning into a 3rd circle (~2.55+ turns), cancel!
    const MAX_ANGLE_RAD: f32 = TAU * 2.55;
    /// Minimum fraction of turning energy in the dominant direction (rejects figure-8/zigzags).
    const MIN_DIR_CONSISTENCY: f32 = 0.78;
    /// Max aspect ratio so slightly oval human circles pass while flat lines fail.
    const MAX_ASPECT_RATIO: f32 = 2.75;
    /// Minimum total path length (px).
    const MIN_PATH_PX: f32 = 240.0;

    pub fn new() -> Self {
        Self {
            samples: Vec::with_capacity(96),
            last_trigger_ms: 0,
            has_triggered: false,
            min_extent_px: 42.0,
            max_extent_px: 520.0,
            min_speed_px_s: 220.0,
        }
    }

    pub fn apply_config(&mut self, min_size_px: u32, max_size_px: u32, min_speed_px_s: u32) {
        self.min_extent_px = (min_size_px as f32).clamp(20.0, 300.0);
        self.max_extent_px = (max_size_px as f32).max(self.min_extent_px + 20.0).clamp(80.0, 1200.0);
        self.min_speed_px_s = (min_speed_px_s as f32).clamp(50.0, 2000.0);
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Cancels a pending gesture and applies cooldown (used when user continues into a 3rd circle).
    pub fn cancel_with_cooldown(&mut self, t_ms: u64) {
        self.samples.clear();
        self.last_trigger_ms = t_ms;
        self.has_triggered = true;
    }

    /// Feeds a cursor position sample `(x, y)` at monotonic time `t_ms`.
    /// Returns `Some(direction)` (`+1.0` CW / `-1.0` CCW) when two continuous circles
    /// are detected within the configured deadzone and speed thresholds.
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

        let cutoff = t_ms.saturating_sub(Self::WINDOW_MS);
        if let Some(first_keep) = self.samples.iter().position(|s| s.t_ms >= cutoff) {
            if first_keep > 0 {
                self.samples.drain(0..first_keep);
            }
        }

        if self.samples.len() < 12 {
            return None;
        }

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

            if dtheta.abs() < 2.8 {
                net_angle += dtheta;
                abs_angle += dtheta.abs();
            }

            // Already 3+ continuous circles inside this stroke -> cancel completely.
            if net_angle.abs() >= Self::MAX_ANGLE_RAD {
                self.cancel_with_cooldown(t_ms);
                return None;
            }

            if candidate.is_none() && net_angle.abs() >= Self::REQUIRED_ANGLE_RAD && abs_angle > 0.0 {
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
                    && path_len >= Self::MIN_PATH_PX
                    && speed >= self.min_speed_px_s
                {
                    candidate = Some(if net_angle >= 0.0 { 1.0 } else { -1.0 });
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
    fn rejects_single_circle() {
        let mut det = CircleGestureDetector::new();
        assert_eq!(feed_circle_dt(&mut det, 1.0, 1.0, 60.0, 60.0, 0, 20), None);
    }

    #[test]
    fn rejects_circle_smaller_than_deadzone() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(90, 400, 150);
        // ~60px diameter (< 90px min deadzone)
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 30.0, 30.0, 0, 20), None);
    }

    #[test]
    fn rejects_circle_larger_than_max_deadzone() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(40, 120, 150);
        // ~200px diameter (> 120px max deadzone)
        assert_eq!(feed_circle_dt(&mut det, 2.0, 1.0, 100.0, 100.0, 0, 20), None);
    }

    #[test]
    fn rejects_too_slow_circles() {
        let mut det = CircleGestureDetector::new();
        det.apply_config(40, 500, 700);
        // ~52px radius at 80ms/step -> slow speed < 700 px/s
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
}
