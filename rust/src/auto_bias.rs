//! Stationary IMU bias learning and slow drift compensation.
//!
//! The manual "自动校准" button estimates a full per-controller bias and stores
//! it in `imu-calibration.csv`. This module complements it with a conservative
//! runtime estimator:
//!
//! * the first still window after a controller connects (or after a reset)
//!   quickly absorbs the residual startup bias;
//! * later windows require a longer continuously-still interval and apply only
//!   a small low-pass correction, so slow gyro/accel drift is tracked without
//!   reacting to normal gameplay movement;
//! * accelerometer bias is only learned while the controller is flat (gravity
//!   along +Z), because at any other orientation a tilt would otherwise be
//!   mistaken for an accelerometer offset.
//!
//! Inputs are the already bias-corrected controller samples. Therefore every
//! returned delta is a *correction to add* to the applied bias, and the caller
//! remains responsible for persisting it per controller MAC.

use std::time::{Duration, Instant};

use crate::controller::ControllerState;

/// Standard gravity used by the Switch IMU report conversion.
pub const GRAVITY_MPS2: f32 = 9.80665;
/// Continuous still time needed for the fast startup acquisition.
pub const ACQUIRE_STILL_DURATION: Duration = Duration::from_millis(1_200);
/// Continuous still time needed for each slow drift correction afterwards.
pub const TRACK_STILL_DURATION: Duration = Duration::from_secs(3);
/// Minimum accepted samples for a fast startup window.
pub const ACQUIRE_MIN_SAMPLES: usize = 20;
/// Minimum accepted samples for a slow drift window.
pub const TRACK_MIN_SAMPLES: usize = 30;
/// Absolute angular-speed limit during the first still window (rad/s).
/// The fast path absorbs an initially larger residual bias once per connection.
pub const ACQUIRE_GYRO_LIMIT: f32 = 0.10;
/// Absolute angular-speed limit during slow drift tracking (rad/s).
pub const TRACK_GYRO_LIMIT: f32 = 0.06;
/// Maximum per-axis gyro spread inside one still window (rad/s).
pub const STATIONARY_GYRO_RANGE: f32 = 0.05;
/// Maximum per-axis accelerometer spread inside one still window (m/s²).
pub const STATIONARY_ACCEL_RANGE: f32 = 0.35;
/// Allowed difference between measured acceleration magnitude and 1 g.
/// Wide enough to still acquire gyro bias when the accelerometer has a large
/// uncalibrated offset, narrow enough to reject linear hand motion.
pub const STATIONARY_ACCEL_NORM_TOLERANCE: f32 = 2.0;
/// Per-axis X/Y limit used to recognise a flat controller for accel learning.
pub const FLAT_ACCEL_XY_LIMIT: f32 = 0.35;
/// Minimum Z acceleration that may be treated as flat +Z gravity.
pub const FLAT_ACCEL_Z_MIN: f32 = 7.0;
/// Weight applied to each slow drift window (EMA).
pub const SLOW_BIAS_ALPHA: f32 = 0.1;
/// Allowed deviation of either stick axis from its normalized center (0.5).
pub const STICK_CENTER_TOLERANCE: f32 = 0.08;

/// Correction produced by a completed still window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoBiasUpdate {
    /// Amount to add to the current total gyro bias (rad/s).
    pub gyro_delta: [f32; 3],
    /// Amount to add to the current total accelerometer bias (m/s²), only
    /// present when the controller was flat for the whole still window.
    pub accel_delta: Option<[f32; 3]>,
    /// `true` for the one-time fast startup acquisition.
    pub initial: bool,
}

impl AutoBiasUpdate {
    /// Whether this update is large enough to be worth logging.
    pub fn is_significant(&self) -> bool {
        if self.initial {
            return true;
        }
        let gyro = self
            .gyro_delta
            .iter()
            .map(|value| value * value)
            .sum::<f32>()
            .sqrt();
        let accel = self
            .accel_delta
            .map(|delta| delta.iter().map(|value| value * value).sum::<f32>().sqrt())
            .unwrap_or(0.0);
        gyro >= 0.002 || accel >= 0.01
    }
}

#[derive(Debug, Clone)]
struct StillWindow {
    started: Instant,
    samples: Vec<([f32; 3], [f32; 3])>,
    accel_flat: bool,
    gyro_min: [f32; 3],
    gyro_max: [f32; 3],
    accel_min: [f32; 3],
    accel_max: [f32; 3],
}

impl StillWindow {
    fn new(now: Instant, gyro: [f32; 3], accel: [f32; 3]) -> Self {
        Self {
            started: now,
            samples: vec![(gyro, accel)],
            accel_flat: is_flat_accel(accel),
            gyro_min: gyro,
            gyro_max: gyro,
            accel_min: accel,
            accel_max: accel,
        }
    }

    /// Add one sample if it keeps the window within the stability ranges.
    fn push(&mut self, gyro: [f32; 3], accel: [f32; 3]) -> bool {
        for axis in 0..3 {
            let gyro_low = self.gyro_min[axis].min(gyro[axis]);
            let gyro_high = self.gyro_max[axis].max(gyro[axis]);
            if gyro_high - gyro_low > STATIONARY_GYRO_RANGE {
                return false;
            }
            let accel_low = self.accel_min[axis].min(accel[axis]);
            let accel_high = self.accel_max[axis].max(accel[axis]);
            if accel_high - accel_low > STATIONARY_ACCEL_RANGE {
                return false;
            }
        }
        for axis in 0..3 {
            self.gyro_min[axis] = self.gyro_min[axis].min(gyro[axis]);
            self.gyro_max[axis] = self.gyro_max[axis].max(gyro[axis]);
            self.accel_min[axis] = self.accel_min[axis].min(accel[axis]);
            self.accel_max[axis] = self.accel_max[axis].max(accel[axis]);
        }
        self.accel_flat &= is_flat_accel(accel);
        self.samples.push((gyro, accel));
        true
    }
}

/// Per-controller stationary bias tracker.
#[derive(Debug, Clone, Default)]
pub struct AutoBiasTracker {
    startup_done: bool,
    last_timestamp_us: Option<u64>,
    window: Option<StillWindow>,
}

impl AutoBiasTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear the active window and allow a fresh fast startup acquisition.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feed one controller state snapshot. Returns a correction only when a
    /// complete still window has been accumulated.
    ///
    /// Repeated snapshots with the same motion timestamp are ignored because
    /// the main loop polls much faster than the controller report rate.
    pub fn observe(&mut self, state: &ControllerState, now: Instant) -> Option<AutoBiasUpdate> {
        if !state.connected {
            self.window = None;
            return None;
        }
        if self.last_timestamp_us == Some(state.motion_timestamp_us) {
            return None;
        }
        self.last_timestamp_us = Some(state.motion_timestamp_us);
        if !is_stationary_sample(state, self.startup_done) {
            self.window = None;
            return None;
        }
        match &mut self.window {
            Some(window) => {
                if !window.push(state.gyro, state.accel) {
                    self.window = None;
                    return None;
                }
            }
            None => self.window = Some(StillWindow::new(now, state.gyro, state.accel)),
        }
        let initial = !self.startup_done;
        let (duration, min_samples) = if initial {
            (ACQUIRE_STILL_DURATION, ACQUIRE_MIN_SAMPLES)
        } else {
            (TRACK_STILL_DURATION, TRACK_MIN_SAMPLES)
        };
        let ready = self.window.as_ref().is_some_and(|window| {
            window.samples.len() >= min_samples
                && now.saturating_duration_since(window.started) >= duration
        });
        if !ready {
            return None;
        }
        let window = self.window.take()?;
        let scale = if initial { 1.0 } else { SLOW_BIAS_ALPHA };
        let gyro_delta =
            median_components(&window.samples, |sample| sample.0).map(|value| value * scale);
        let accel_delta = window.accel_flat.then(|| {
            let mut accel = median_components(&window.samples, |sample| sample.1);
            accel[2] -= GRAVITY_MPS2;
            accel.map(|value| value * scale)
        });
        if initial {
            self.startup_done = true;
        }
        Some(AutoBiasUpdate {
            gyro_delta,
            accel_delta,
            initial,
        })
    }
}

fn median_components(
    samples: &[([f32; 3], [f32; 3])],
    select: impl Fn(&([f32; 3], [f32; 3])) -> [f32; 3],
) -> [f32; 3] {
    std::array::from_fn(|axis| {
        let mut values: Vec<f32> = samples.iter().map(|sample| select(sample)[axis]).collect();
        values.sort_by(f32::total_cmp);
        let mid = values.len() / 2;
        if values.len().is_multiple_of(2) {
            (values[mid - 1] + values[mid]) * 0.5
        } else {
            values[mid]
        }
    })
}

fn squared_norm(values: [f32; 3]) -> f32 {
    values.iter().map(|value| value * value).sum()
}

fn is_stationary_sample(state: &ControllerState, startup_done: bool) -> bool {
    if state.buttons != 0 {
        return false;
    }
    for stick in state.sticks {
        if !stick.iter().all(|value| value.is_finite())
            || (stick[0] - 0.5).abs() > STICK_CENTER_TOLERANCE
            || (stick[1] - 0.5).abs() > STICK_CENTER_TOLERANCE
        {
            return false;
        }
    }
    if !state.gyro.iter().all(|value| value.is_finite())
        || !state.accel.iter().all(|value| value.is_finite())
    {
        return false;
    }
    let gyro_limit = if startup_done {
        TRACK_GYRO_LIMIT
    } else {
        ACQUIRE_GYRO_LIMIT
    };
    if squared_norm(state.gyro).sqrt() > gyro_limit {
        return false;
    }
    let accel_norm = squared_norm(state.accel).sqrt();
    (accel_norm - GRAVITY_MPS2).abs() <= STATIONARY_ACCEL_NORM_TOLERANCE
}

fn is_flat_accel(accel: [f32; 3]) -> bool {
    accel[0].abs() <= FLAT_ACCEL_XY_LIMIT
        && accel[1].abs() <= FLAT_ACCEL_XY_LIMIT
        && accel[2] >= FLAT_ACCEL_Z_MIN
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(timestamp_us: u64, gyro: [f32; 3], accel: [f32; 3]) -> ControllerState {
        ControllerState {
            connected: true,
            gyro,
            accel,
            motion_timestamp_us: timestamp_us,
            ..ControllerState::default()
        }
    }

    fn flat_accel(x: f32, y: f32, z: f32) -> [f32; 3] {
        [x, y, z]
    }

    /// Feed `count` samples at 15 ms spacing and return any update produced.
    fn feed(
        tracker: &mut AutoBiasTracker,
        start: Instant,
        first_timestamp: u64,
        count: usize,
        gyro: [f32; 3],
        accel: [f32; 3],
    ) -> Option<AutoBiasUpdate> {
        let mut update = None;
        for index in 0..count {
            let now = start + Duration::from_millis(15 * index as u64);
            let state = sample(first_timestamp + index as u64, gyro, accel);
            if let Some(next) = tracker.observe(&state, now) {
                update = Some(next);
            }
        }
        update
    }

    #[test]
    fn fast_acquisition_requires_duration_and_samples() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let gyro = [0.02, -0.01, 0.005];
        let accel = flat_accel(0.0, 0.0, GRAVITY_MPS2);
        // 80 samples cover 1.185 s: still one sample short of 1.2 s.
        assert_eq!(feed(&mut tracker, start, 0, 80, gyro, accel), None);
        let update = feed(
            &mut tracker,
            start + Duration::from_millis(1_200),
            80,
            2,
            gyro,
            accel,
        )
        .expect("acquires at 1.2 s");
        assert!(update.initial);
        assert!((update.gyro_delta[0] - 0.02).abs() < 1e-5);
        assert!((update.gyro_delta[1] + 0.01).abs() < 1e-5);
        assert!((update.gyro_delta[2] - 0.005).abs() < 1e-5);
        assert!(update.accel_delta.unwrap().iter().all(|v| v.abs() < 1e-5));
    }

    #[test]
    fn slow_drift_uses_long_window_and_ema_weight() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let gyro = [0.1, 0.0, 0.0];
        let accel = flat_accel(0.0, 0.0, GRAVITY_MPS2);
        let first = feed(&mut tracker, start, 0, 81, gyro, accel).expect("startup update");
        assert!(first.initial);

        // The first sample after acquisition opens a new slow window at
        // t=1215 ms. 199 more samples at 15 ms reach t=4200 ms (2.985 s).
        let fast_end = start + Duration::from_millis(1_215);
        assert_eq!(
            feed(&mut tracker, fast_end, 81, 1, [0.03, 0.0, 0.0], accel),
            None
        );
        assert_eq!(
            feed(
                &mut tracker,
                fast_end + Duration::from_millis(15),
                82,
                199,
                [0.03, 0.0, 0.0],
                accel
            ),
            None
        );
        // The next sample is exactly 3.0 s after the slow window started.
        let slow = feed(
            &mut tracker,
            fast_end + Duration::from_millis(3_000),
            281,
            1,
            [0.03, 0.0, 0.0],
            accel,
        )
        .expect("slow window completes at 3.0 s");
        assert!(!slow.initial);
        assert!((slow.gyro_delta[0] - 0.003).abs() < 1e-6);
        assert!(slow.gyro_delta[1].abs() < 1e-6);
    }

    #[test]
    fn buttons_or_sticks_break_stationary_accumulation() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let gyro = [0.01, 0.0, 0.0];
        let accel = flat_accel(0.0, 0.0, GRAVITY_MPS2);
        for index in 0..60 {
            let mut state = sample(index, gyro, accel);
            if index == 30 {
                state.buttons = 1;
            }
            assert_eq!(
                tracker.observe(&state, start + Duration::from_millis(15 * index)),
                None
            );
        }
        // After the button press the window restarted. 40 further samples over
        // 0.6 s must not complete; an un-cleared window from t=0 would have.
        assert_eq!(
            feed(
                &mut tracker,
                start + Duration::from_millis(15 * 60),
                100,
                40,
                gyro,
                accel
            ),
            None
        );

        let mut tracker = AutoBiasTracker::new();
        for index in 0..60 {
            let mut state = sample(index, gyro, accel);
            if index == 30 {
                state.sticks[1] = [0.5 + STICK_CENTER_TOLERANCE + 0.01, 0.5];
            }
            assert_eq!(
                tracker.observe(&state, start + Duration::from_millis(15 * index)),
                None
            );
        }
        assert_eq!(
            feed(
                &mut tracker,
                start + Duration::from_millis(15 * 60),
                100,
                40,
                gyro,
                accel
            ),
            None
        );
    }

    #[test]
    fn excessive_motion_resets_window() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let gyro = [0.01, 0.0, 0.0];
        let accel = flat_accel(0.0, 0.0, GRAVITY_MPS2);
        // Build up a partial window, then inject a large rotation sample.
        assert_eq!(feed(&mut tracker, start, 0, 70, gyro, accel), None);
        let mut moving = sample(70, [ACQUIRE_GYRO_LIMIT + 0.01, 0.0, 0.0], accel);
        moving.motion_timestamp_us = 70;
        assert_eq!(
            tracker.observe(&moving, start + Duration::from_millis(15 * 70)),
            None
        );
        // Even after returning to still the previous 1.05 s window is gone;
        // 40 samples (0.6 s) are not enough for a fresh 1.2 s acquisition.
        assert_eq!(
            feed(
                &mut tracker,
                start + Duration::from_millis(15 * 71),
                71,
                40,
                gyro,
                accel
            ),
            None
        );
        let update = feed(
            &mut tracker,
            start + Duration::from_millis(15 * 111),
            111,
            50,
            gyro,
            accel,
        )
        .expect("fresh window completes after 1.2 s");
        assert!(update.initial);
    }

    #[test]
    fn tilted_controller_updates_gyro_but_not_accel_bias() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let gyro = [0.015, 0.0, 0.0];
        // Tilted 30°: magnitude is still 1 g, so this is stationary, but it is
        // not flat and must never be learned as accelerometer bias.
        let tilted = flat_accel(4.9, 0.0, 8.496);
        let update = feed(&mut tracker, start, 0, 82, gyro, tilted).expect("gyro update");
        assert!((update.gyro_delta[0] - 0.015).abs() < 1e-5);
        assert_eq!(update.accel_delta, None);
    }

    #[test]
    fn flat_controller_learns_small_accel_bias() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let gyro = [0.0, 0.0, 0.0];
        // Residual accelerometer bias +0.2 x, -0.15 y, +0.3 z on top of gravity.
        let accel = flat_accel(0.2, -0.15, GRAVITY_MPS2 + 0.3);
        let update = feed(&mut tracker, start, 0, 82, gyro, accel).expect("accel update");
        let delta = update.accel_delta.expect("flat accel delta");
        assert!((delta[0] - 0.2).abs() < 1e-5);
        assert!((delta[1] + 0.15).abs() < 1e-5);
        assert!((delta[2] - 0.3).abs() < 1e-5);
    }

    #[test]
    fn duplicate_timestamps_are_ignored_and_reset_enables_fast_path_again() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let gyro = [0.01, 0.0, 0.0];
        let accel = flat_accel(0.0, 0.0, GRAVITY_MPS2);
        // The same report timestamp repeated over three seconds is one sample.
        let state = sample(7, gyro, accel);
        assert_eq!(tracker.observe(&state, start), None);
        for index in 1..=200 {
            assert_eq!(
                tracker.observe(&state, start + Duration::from_millis(15 * index)),
                None
            );
        }
        let mut update = feed(&mut tracker, start, 100, 82, gyro, accel).expect("acquire");
        assert!(update.initial);
        tracker.reset();
        update = feed(&mut tracker, start, 300, 82, gyro, accel).expect("acquire after reset");
        assert!(update.initial);
    }

    #[test]
    fn non_finite_and_disconnected_samples_are_rejected() {
        let mut tracker = AutoBiasTracker::new();
        let start = Instant::now();
        let mut state = sample(0, [f32::NAN, 0.0, 0.0], flat_accel(0.0, 0.0, 9.8));
        assert_eq!(tracker.observe(&state, start), None);
        state.connected = false;
        state.gyro = [0.0; 3];
        assert_eq!(
            tracker.observe(&state, start + Duration::from_millis(15)),
            None
        );
    }
}
