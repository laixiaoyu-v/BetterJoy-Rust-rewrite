//! Madgwick IMU filter (accelerometer + gyroscope), ported from the algorithm
//! used by the original BetterJoy project.

/// Switch IMU samples are spaced 5 ms apart; the 8-bit report counter wraps
/// after 256 samples (1.28 s).
pub const MOTION_TIMESTAMP_WRAP_US: u64 = 256 * 5_000;
/// Larger gaps are treated as stale/abnormal timing rather than integrated.
pub const MAX_MOTION_DT_US: u64 = 100_000;

#[derive(Debug, Clone)]
pub struct Madgwick {
    pub sample_period: f32,
    pub beta: f32,
    /// Quaternion in w/x/y/z order.
    pub quaternion: [f32; 4],
}

impl Madgwick {
    pub fn new(sample_period: f32, beta: f32) -> Self {
        Self {
            sample_period,
            beta,
            quaternion: [1.0, 0.0, 0.0, 0.0],
        }
    }

    /// Reset the orientation to identity while keeping tuning parameters.
    pub fn reset(&mut self) {
        self.quaternion = [1.0, 0.0, 0.0, 0.0];
    }

    /// Update using the configured `sample_period`.
    pub fn update(&mut self, gyro: [f32; 3], accel: [f32; 3]) {
        let dt = self.sample_period;
        let _ = self.update_with_dt(gyro, accel, dt);
    }

    /// Update with angular velocity in rad/s and acceleration in any calibrated
    /// units, stepping the quaternion by `dt` seconds.
    ///
    /// Rejects non-finite inputs and non-positive or excessively large `dt`
    /// without modifying the orientation; returns whether an update was applied.
    pub fn update_with_dt(&mut self, gyro: [f32; 3], accel: [f32; 3], dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 || dt > MAX_MOTION_DT_US as f32 / 1_000_000.0 {
            return false;
        }
        if !gyro.iter().all(|value| value.is_finite())
            || !accel.iter().all(|value| value.is_finite())
        {
            return false;
        }
        self.sample_period = dt;
        let (gx, gy, gz) = (gyro[0], gyro[1], gyro[2]);
        let (mut ax, mut ay, mut az) = (accel[0], accel[1], accel[2]);
        let accel_norm = (ax * ax + ay * ay + az * az).sqrt();
        if !accel_norm.is_finite() || accel_norm <= f32::EPSILON {
            self.integrate_gyro(gx, gy, gz);
            return true;
        }
        ax /= accel_norm;
        ay /= accel_norm;
        az /= accel_norm;

        let [q1, q2, q3, q4] = self.quaternion;
        let (q1q1, q2q2, q3q3, q4q4) = (q1 * q1, q2 * q2, q3 * q3, q4 * q4);
        let (two_q1, two_q2, two_q3, two_q4) = (2.0 * q1, 2.0 * q2, 2.0 * q3, 2.0 * q4);
        let (four_q1, four_q2, four_q3) = (4.0 * q1, 4.0 * q2, 4.0 * q3);
        let (eight_q2, eight_q3) = (8.0 * q2, 8.0 * q3);

        let s1 = four_q1 * q3q3 + two_q3 * ax + four_q1 * q2q2 - two_q2 * ay;
        let s2 = four_q2 * q4q4 - two_q4 * ax + 4.0 * q1q1 * q2 - two_q1 * ay - four_q2
            + eight_q2 * q2q2
            + eight_q2 * q3q3
            + four_q2 * az;
        let s3 = 4.0 * q1q1 * q3 + two_q1 * ax + four_q3 * q4q4 - two_q4 * ay - four_q3
            + eight_q3 * q2q2
            + eight_q3 * q3q3
            + four_q3 * az;
        let s4 = 4.0 * q2q2 * q4 - two_q2 * ax + 4.0 * q3q3 * q4 - two_q3 * ay;
        let step_norm = (s1 * s1 + s2 * s2 + s3 * s3 + s4 * s4).sqrt();

        if !step_norm.is_finite() || step_norm <= f32::EPSILON {
            self.integrate_gyro(gx, gy, gz);
            return true;
        }
        let (s1, s2, s3, s4) = (
            s1 / step_norm,
            s2 / step_norm,
            s3 / step_norm,
            s4 / step_norm,
        );
        let qdot = [
            0.5 * (-q2 * gx - q3 * gy - q4 * gz) - self.beta * s1,
            0.5 * (q1 * gx + q3 * gz - q4 * gy) - self.beta * s2,
            0.5 * (q1 * gy - q2 * gz + q4 * gx) - self.beta * s3,
            0.5 * (q1 * gz + q2 * gy - q3 * gx) - self.beta * s4,
        ];
        self.normalize([
            q1 + qdot[0] * self.sample_period,
            q2 + qdot[1] * self.sample_period,
            q3 + qdot[2] * self.sample_period,
            q4 + qdot[3] * self.sample_period,
        ]);
        true
    }

    fn integrate_gyro(&mut self, gx: f32, gy: f32, gz: f32) {
        let [w, x, y, z] = self.quaternion;
        let half_dt = 0.5 * self.sample_period;
        self.normalize([
            w + (-x * gx - y * gy - z * gz) * half_dt,
            x + (w * gx + y * gz - z * gy) * half_dt,
            y + (w * gy - x * gz + z * gx) * half_dt,
            z + (w * gz + x * gy - y * gx) * half_dt,
        ]);
    }

    fn normalize(&mut self, q: [f32; 4]) {
        let norm = q.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm.is_finite() && norm > f32::EPSILON {
            self.quaternion = q.map(|v| v / norm);
        }
    }

    /// Return pitch, yaw and roll in radians.
    pub fn euler_angles(&self) -> [f32; 3] {
        let [w, x, y, z] = self.quaternion;
        let pitch = (2.0 * (w * y - z * x)).clamp(-1.0, 1.0).asin();
        let yaw = (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z));
        let roll = (2.0 * (w * x + y * z)).atan2(1.0 - 2.0 * (x * x + y * y));
        [pitch, yaw, roll]
    }
}

impl Default for Madgwick {
    fn default() -> Self {
        Self::new(1.0 / 60.0, 0.05)
    }
}

/// Per-device orientation tracker driven by the Switch report timestamp.
///
/// Timestamps are the 8-bit report counter in microseconds and wrap every
/// 1.28 s. Duplicate timestamps and gaps larger than [`MAX_MOTION_DT_US`] are
/// ignored (the timestamp baseline is still updated so the next regular sample
/// can be integrated). [`Self::reset`] returns to the identity orientation and
/// clears timing, which is used when a controller disconnects/reconnects.
#[derive(Debug, Clone)]
pub struct MotionFusion {
    filter: Madgwick,
    last_timestamp_us: Option<u64>,
}

impl MotionFusion {
    pub fn new() -> Self {
        Self::with_beta(0.05)
    }

    /// Create a fusion filter with a custom Madgwick `beta` (original `AHRS_beta`).
    pub fn with_beta(beta: f32) -> Self {
        Self {
            filter: Madgwick::new(1.0 / 60.0, beta),
            last_timestamp_us: None,
        }
    }

    pub fn set_beta(&mut self, beta: f32) {
        self.filter.beta = beta;
    }

    pub fn reset(&mut self) {
        self.filter.reset();
        self.last_timestamp_us = None;
    }

    pub fn quaternion(&self) -> [f32; 4] {
        self.filter.quaternion
    }

    /// Feed one IMU sample stamped with `timestamp_us`. Returns the current
    /// orientation after the call; the first sample only establishes timing.
    pub fn update(&mut self, timestamp_us: u64, gyro: [f32; 3], accel: [f32; 3]) -> [f32; 4] {
        let now = timestamp_us % MOTION_TIMESTAMP_WRAP_US;
        let Some(previous) = self.last_timestamp_us else {
            self.last_timestamp_us = Some(now);
            return self.filter.quaternion;
        };
        self.last_timestamp_us = Some(now);
        let dt_us = (now + MOTION_TIMESTAMP_WRAP_US - previous) % MOTION_TIMESTAMP_WRAP_US;
        if dt_us == 0 || dt_us > MAX_MOTION_DT_US {
            return self.filter.quaternion;
        }
        self.filter
            .update_with_dt(gyro, accel, dt_us as f32 / 1_000_000.0);
        self.filter.quaternion
    }
}

impl Default for MotionFusion {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_remains_a_unit_quaternion() {
        let mut filter = Madgwick::default();
        for _ in 0..120 {
            filter.update([0.0, 0.0, 0.2], [0.0, 0.0, 1.0]);
        }
        let norm = filter.quaternion.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }

    #[test]
    fn invalid_acceleration_does_not_poison_orientation() {
        let mut filter = Madgwick::default();
        filter.update([0.0; 3], [0.0; 3]);
        assert!(filter.quaternion.iter().all(|v| v.is_finite()));
    }

    fn quaternion_norm(q: [f32; 4]) -> f32 {
        q.iter().map(|v| v * v).sum::<f32>().sqrt()
    }

    #[test]
    fn motion_fusion_static_samples_stay_at_identity() {
        let mut fusion = MotionFusion::new();
        for index in 0..10u64 {
            let orientation = fusion.update(index * 5_000, [0.0; 3], [0.0, 0.0, 9.80665]);
            assert_eq!(orientation, [1.0, 0.0, 0.0, 0.0]);
        }
        assert_eq!(fusion.quaternion(), [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn motion_fusion_continuous_samples_update_orientation_and_normalize() {
        let mut fusion = MotionFusion::new();
        let initial = fusion.update(0, [0.0, 0.0, 1.0], [0.0, 0.0, 9.80665]);
        assert_eq!(initial, [1.0, 0.0, 0.0, 0.0]);
        let mut previous = initial;
        for step in 1..=10u64 {
            let orientation = fusion.update(step * 5_000, [0.0, 0.0, 1.0], [0.0, 0.0, 9.80665]);
            assert!((quaternion_norm(orientation) - 1.0).abs() < 1e-4);
            assert_ne!(
                orientation, previous,
                "each valid timestamp step must rotate the quaternion"
            );
            previous = orientation;
        }
        assert!(fusion.quaternion()[3] > 0.01, "gyro z must rotate w/x/y/z");
    }

    #[test]
    fn motion_fusion_ignores_duplicate_and_abnormal_dt_and_handles_wrap() {
        let mut fusion = MotionFusion::new();
        fusion.update(1_270_000, [0.0, 0.0, 1.0], [0.0; 3]);
        // Wrap around 1.28 s: delta is 10 ms and must be integrated.
        let after_wrap = fusion.update(0, [0.0, 0.0, 1.0], [0.0; 3]);
        assert_ne!(after_wrap, [1.0, 0.0, 0.0, 0.0]);

        // Duplicate timestamp applies nothing.
        assert_eq!(fusion.update(0, [0.0, 0.0, 5.0], [0.0; 3]), after_wrap);
        // Abnormal gap (> 100 ms) is rejected.
        assert_eq!(
            fusion.update(500_000, [0.0, 0.0, 5.0], [0.0; 3]),
            after_wrap
        );
        // The baseline advanced to 500_000, so the next 5 ms sample integrates.
        let after_gap = fusion.update(505_000, [0.0, 0.0, 1.0], [0.0; 3]);
        assert_ne!(after_gap, after_wrap);
        assert!((quaternion_norm(after_gap) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn motion_fusion_reset_clears_orientation_and_timing() {
        let mut fusion = MotionFusion::new();
        fusion.update(0, [0.0, 0.0, 1.0], [0.0; 3]);
        assert_ne!(
            fusion.update(5_000, [0.0, 0.0, 1.0], [0.0; 3]),
            [1.0, 0.0, 0.0, 0.0]
        );
        fusion.reset();
        assert_eq!(fusion.quaternion(), [1.0, 0.0, 0.0, 0.0]);
        // First sample after reset only re-seeds the timestamp baseline.
        assert_eq!(
            fusion.update(10_000, [0.0, 0.0, 1.0], [0.0; 3]),
            [1.0, 0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn update_with_dt_rejects_invalid_timesteps_and_inputs() {
        let mut filter = Madgwick::default();
        assert!(!filter.update_with_dt([0.0; 3], [0.0; 3], 0.0));
        assert!(!filter.update_with_dt([0.0; 3], [0.0; 3], -0.01));
        assert!(!filter.update_with_dt([0.0; 3], [0.0; 3], f32::NAN));
        assert!(!filter.update_with_dt([0.0; 3], [0.0; 3], 0.5));
        assert!(!filter.update_with_dt([f32::NAN, 0.0, 0.0], [0.0; 3], 0.005));
        assert!(!filter.update_with_dt([0.0; 3], [f32::INFINITY, 0.0, 0.0], 0.005));
        assert_eq!(filter.quaternion, [1.0, 0.0, 0.0, 0.0]);
    }
}
