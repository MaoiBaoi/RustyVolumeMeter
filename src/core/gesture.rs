use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug)]
struct Sample {
    x: f32,
    y: f32,
    t_ms: u64,
}

/// Lightweight, human-friendly 2-circle mouse gesture recognizer (CW or CCW).
/// Uses cumulative turning angle over a sliding time window with shape/direction
/// sanity checks so wobbly hand-drawn circles and ovals trigger reliably while
/// normal mouse usage, zigzags, and micro-jitters do not.
pub struct CircleGestureDetector {
    samples: Vec<Sample>,
    last_trigger_ms: u64,
    has_triggered: bool,
}

impl Default for CircleGestureDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl CircleGestureDetector {
    /// Maximum age of points kept in the rolling gesture buffer.
    const WINDOW_MS: u64 = 1650;
    /// Pause longer than this ends the current continuous motion.
    const MAX_GAP_MS: u64 = 240;
    /// Minimum cursor travel between consecutive recorded samples (filters jitter).
    const MIN_STEP_PX: f32 = 7.0;
    /// Cooldown after a successful trigger to prevent double-firing.
    const COOLDOWN_MS: u64 = 1200;
    /// Trigger threshold: ~1.85 full turns (forgiving for human-drawn 2 circles).
    const REQUIRED_ANGLE_RAD: f32 = TAU * 1.85;
    /// Minimum fraction of turning energy in the dominant direction (rejects figure-8/zigzags).
    const MIN_DIR_CONSISTENCY: f32 = 0.78;
    /// Minimum/maximum bounding box dimensions (px) to accept as a deliberate gesture.
    const MIN_EXTENT_PX: f32 = 42.0;
    const MAX_EXTENT_PX: f32 = 520.0;
    /// Max aspect ratio so slightly oval human circles pass while flat lines fail.
    const MAX_ASPECT_RATIO: f32 = 2.75;
    /// Minimum total path length (px).
    const MIN_PATH_PX: f32 = 250.0;

    pub fn new() -> Self {
        Self {
            samples: Vec::with_capacity(96),
            last_trigger_ms: 0,
            has_triggered: false,
        }
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Feeds a cursor position sample `(x, y)` at monotonic time `t_ms`.
    /// Returns `true` when two continuous circles (clockwise or counter-clockwise)
    /// are detected.
    pub fn push(&mut self, x: f32, y: f32, t_ms: u64) -> bool {
        if self.has_triggered && t_ms.saturating_sub(self.last_trigger_ms) < Self::COOLDOWN_MS {
            return false;
        }

        if let Some(prev) = self.samples.last() {
            if t_ms.saturating_sub(prev.t_ms) > Self::MAX_GAP_MS {
                self.samples.clear();
            } else {
                let d = (x - prev.x).hypot(y - prev.y);
                if d < Self::MIN_STEP_PX {
                    return false;
                }
            }
        }

        self.samples.push(Sample { x, y, t_ms });

        // Drop points older than WINDOW_MS
        let cutoff = t_ms.saturating_sub(Self::WINDOW_MS);
        if let Some(first_keep) = self.samples.iter().position(|s| s.t_ms >= cutoff) {
            if first_keep > 0 {
                self.samples.drain(0..first_keep);
            }
        }

        if self.samples.len() < 12 {
            return false;
        }

        // Walk backward from newest sample to evaluate continuous rolling windows
        // (allows a user who moved straight into circling to trigger immediately
        // without waiting for the earlier straight lead-in to expire).
        let mut net_angle = 0.0f32;
        let mut abs_angle = 0.0f32;
        let mut path_len = 0.0f32;
        let last = self.samples[self.samples.len() - 1];
        let mut min_x = last.x;
        let mut max_x = last.x;
        let mut min_y = last.y;
        let mut max_y = last.y;

        let mut i = self.samples.len() - 1;
        while i >= 2 {
            let p0 = self.samples[i - 2];
            let p1 = self.samples[i - 1];
            let p2 = self.samples[i];

            let v1x = p1.x - p0.x;
            let v1y = p1.y - p0.y;
            let v2x = p2.x - p1.x;
            let v2y = p2.y - p1.y;

            let seg_len = v2x.hypot(v2y);
            path_len += seg_len;
            min_x = min_x.min(p1.x).min(p0.x);
            max_x = max_x.max(p1.x).max(p0.x);
            min_y = min_y.min(p1.y).min(p0.y);
            max_y = max_y.max(p1.y).max(p0.y);

            let cross = v1x * v2y - v1y * v2x;
            let dot = v1x * v2x + v1y * v2y;
            let dtheta = cross.atan2(dot);

            // Ignore abrupt 180-degree spike noise if tiny
            if dtheta.abs() < 2.8 {
                net_angle += dtheta;
                abs_angle += dtheta.abs();
            }

            if net_angle.abs() >= Self::REQUIRED_ANGLE_RAD && abs_angle > 0.0 {
                let consistency = net_angle.abs() / abs_angle;
                let w = max_x - min_x;
                let h = max_y - min_y;
                let min_dim = w.min(h);
                let max_dim = w.max(h);
                let aspect = if min_dim > 1.0 { max_dim / min_dim } else { 999.0 };

                if consistency >= Self::MIN_DIR_CONSISTENCY
                    && min_dim >= Self::MIN_EXTENT_PX
                    && max_dim <= Self::MAX_EXTENT_PX
                    && aspect <= Self::MAX_ASPECT_RATIO
                    && path_len >= Self::MIN_PATH_PX
                {
                    self.samples.clear();
                    self.last_trigger_ms = t_ms;
                    self.has_triggered = true;
                    return true;
                }
            }

            i -= 1;
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_circle(det: &mut CircleGestureDetector, turns: f32, dir: f32, rx: f32, ry: f32, start_ms: u64) -> bool {
        let steps = (turns * 24.0) as usize;
        let mut triggered = false;
        for i in 0..=steps {
            let a = dir * (i as f32 / 24.0) * TAU;
            // Add slight human wobble + drift
            let wobble = (i as f32 * 0.7).sin() * 4.5;
            let drift_x = i as f32 * 0.35;
            let x = 500.0 + (rx + wobble) * a.cos() + drift_x;
            let y = 400.0 + (ry - wobble * 0.6) * a.sin();
            if det.push(x, y, start_ms + (i as u64) * 20) {
                triggered = true;
            }
        }
        triggered
    }

    #[test]
    fn triggers_on_two_clockwise_wobbly_circles() {
        let mut det = CircleGestureDetector::new();
        assert!(feed_circle(&mut det, 2.0, 1.0, 62.0, 52.0, 0));
    }

    #[test]
    fn triggers_on_two_ccw_oval_circles() {
        let mut det = CircleGestureDetector::new();
        assert!(feed_circle(&mut det, 2.05, -1.0, 85.0, 44.0, 0));
    }

    #[test]
    fn rejects_single_circle() {
        let mut det = CircleGestureDetector::new();
        assert!(!feed_circle(&mut det, 1.0, 1.0, 60.0, 60.0, 0));
    }

    #[test]
    fn rejects_straight_back_and_forth() {
        let mut det = CircleGestureDetector::new();
        for i in 0..60 {
            let phase = (i % 10) as f32;
            let x = 300.0 + if (i / 10) % 2 == 0 { phase * 18.0 } else { (10.0 - phase) * 18.0 };
            assert!(!det.push(x, 400.0, i as u64 * 20));
        }
    }

    #[test]
    fn respects_cooldown_after_trigger() {
        let mut det = CircleGestureDetector::new();
        assert!(feed_circle(&mut det, 2.0, 1.0, 60.0, 60.0, 0));
        // Immediately spinning again inside 1200ms cooldown should not re-trigger
        assert!(!feed_circle(&mut det, 2.0, 1.0, 60.0, 60.0, 1050));
    }
}
