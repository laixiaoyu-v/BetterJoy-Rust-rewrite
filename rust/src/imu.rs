//! Madgwick IMU filter (accelerometer + gyroscope), ported from the algorithm
//! used by the original BetterJoy project.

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

    /// Update with angular velocity in rad/s and acceleration in any calibrated units.
    pub fn update(&mut self, gyro: [f32; 3], accel: [f32; 3]) {
        let (gx, gy, gz) = (gyro[0], gyro[1], gyro[2]);
        let (mut ax, mut ay, mut az) = (accel[0], accel[1], accel[2]);
        let accel_norm = (ax * ax + ay * ay + az * az).sqrt();
        if !accel_norm.is_finite() || accel_norm <= f32::EPSILON {
            self.integrate_gyro(gx, gy, gz);
            return;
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
            return;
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
}
