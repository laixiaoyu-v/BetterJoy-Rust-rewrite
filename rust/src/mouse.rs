//! IMU-fused orientation to relative Windows mouse movement.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::controller::ControllerInfo;
use crate::imu::{MAX_MOTION_DT_US, MOTION_TIMESTAMP_WRAP_US};

const PIXELS_PER_RADIAN: f32 = 500.0;
/// Per-frame dead zone expressed as angular velocity (rad/s) so it stays
/// consistent across different report intervals (0.04 rad/s ≈ 2.3°/s).
const DEAD_ZONE_RAD_PER_SEC: f32 = 0.04;
/// Irori-style angular speed that produces full virtual-stick deflection.
const STICK_MAX_RATE_DPS: f32 = 180.0;
/// Convert the prior fused 5 ms sensitivity scale to irori-style gain.
/// A legacy value of about 63.66 corresponds to irori sensitivity 1.0.
const STICK_SENSITIVITY_REFERENCE: f32 = 63.661_98;
/// At 5 ms, retain 80% of the previous rate and take 20% of the new sample.
const STICK_FILTER_PREVIOUS: f32 = 0.8;
const STICK_FILTER_REFERENCE_INTERVAL_SECONDS: f32 = 0.005;
/// Stop holding an old angular-rate sample after a missing-report gap.
const STICK_RATE_STALE_AFTER: Duration = Duration::from_millis(30);
const MAX_PIXELS_PER_FRAME: f32 = 200.0;

/// Runtime tuning for the Pro Controller's gyro-to-mouse mapping.
/// Which virtual stick receives gyro motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickTarget {
    Left,
    Right,
}

impl StickTarget {
    fn stick_index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

/// Runtime tuning for the Pro Controller's gyro-to-joystick mapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GyroStickOptions {
    /// 原有摇杆灵敏度值映射为相对增益（约 63.66 = irori 1x；负值反转）。
    pub sensitivity_x: f32,
    /// 原有摇杆灵敏度值映射为相对增益（默认 10.0；负值反转方向）。
    pub sensitivity_y: f32,
    /// 原版 `GyroStickReduction`（默认 1.5，物理摇杆幅度除以该系数）。
    pub reduction: f32,
}

impl Default for GyroStickOptions {
    fn default() -> Self {
        Self {
            sensitivity_x: 40.0,
            sensitivity_y: 10.0,
            reduction: 1.5,
        }
    }
}

struct StickRateRuntime {
    motion_timestamp_us: Option<u64>,
    rate_dps: [f32; 2],
    last_sample_at: Instant,
}

impl StickRateRuntime {
    fn new(now: Instant) -> Self {
        Self {
            motion_timestamp_us: None,
            rate_dps: [0.0; 2],
            last_sample_at: now,
        }
    }

    fn observe_report(&mut self, timestamp_us: u64, sample: Option<([f32; 2], f32)>, now: Instant) {
        if self.motion_timestamp_us == Some(timestamp_us) {
            return;
        }
        self.motion_timestamp_us = Some(timestamp_us);
        self.last_sample_at = now;
        if let Some((rate_dps, dt_seconds)) = sample {
            let alpha = rate_filter_alpha(dt_seconds);
            for (filtered, rate) in self.rate_dps.iter_mut().zip(rate_dps) {
                *filtered += (rate - *filtered) * alpha;
            }
        }
    }

    fn tick(&mut self, now: Instant) -> [f32; 2] {
        if now.duration_since(self.last_sample_at) >= STICK_RATE_STALE_AFTER {
            self.rate_dps = [0.0; 2];
        }
        self.rate_dps
    }
}

fn rate_filter_alpha(dt_seconds: f32) -> f32 {
    if !dt_seconds.is_finite() || dt_seconds <= 0.0 {
        return 0.0;
    }
    1.0 - STICK_FILTER_PREVIOUS.powf(dt_seconds / STICK_FILTER_REFERENCE_INTERVAL_SECONDS)
}

fn rate_to_stick_offset(rate_dps: f32, sensitivity: f32) -> f32 {
    rate_dps / STICK_MAX_RATE_DPS * (sensitivity / STICK_SENSITIVITY_REFERENCE)
}

#[derive(Default)]
pub struct GyroStick {
    tracker: PoseTracker,
    raw_timestamps: std::collections::HashMap<u8, u64>,
    /// Per-slot angular-rate filter and stale-report handling.
    rate: HashMap<u8, StickRateRuntime>,
    slot_macs: HashMap<u8, [u8; 6]>,
}

impl GyroStick {
    /// Forget all motion baselines while gyro-to-stick is disabled or its
    /// mode/configuration changes.
    pub fn reset(&mut self) {
        self.tracker.previous_poses.clear();
        self.raw_timestamps.clear();
        self.rate.clear();
        self.slot_macs.clear();
    }

    /// Add each controller's yaw/pitch rate to its chosen stick using a
    /// normalized rate-to-stick response.
    ///
    /// The physical stick range is divided by `GyroStickReduction` and the
    /// gyro rate is converted to a stick offset, then combined with the
    /// physical stick and clamped to the full axis range.
    pub fn apply(
        &mut self,
        controllers: &mut [ControllerInfo],
        target: StickTarget,
        use_filtered_imu: bool,
        options: GyroStickOptions,
    ) {
        self.apply_at(
            controllers,
            target,
            use_filtered_imu,
            options,
            Instant::now(),
        );
    }

    fn apply_at(
        &mut self,
        controllers: &mut [ControllerInfo],
        target: StickTarget,
        use_filtered_imu: bool,
        options: GyroStickOptions,
        now: Instant,
    ) {
        let stick_index = target.stick_index();
        let reduction = if options.reduction.is_finite() && options.reduction > 0.0 {
            options.reduction
        } else {
            GyroStickOptions::default().reduction
        };
        let mut active = HashSet::new();
        for controller in controllers.iter_mut() {
            if !controller.state.connected {
                continue;
            }
            let slot = controller.slot;
            active.insert(slot);
            if self
                .slot_macs
                .insert(slot, controller.mac)
                .is_some_and(|previous| previous != controller.mac)
            {
                self.tracker.previous_poses.remove(&slot);
                self.raw_timestamps.remove(&slot);
                self.rate.remove(&slot);
            }
            let timestamp_us = controller.state.motion_timestamp_us;
            let physical = controller.state.sticks[stick_index];
            let needs_sample = self
                .rate
                .get(&slot)
                .is_none_or(|state| state.motion_timestamp_us != Some(timestamp_us));
            let target_rate_dps = if needs_sample {
                let sample_dt_seconds = self
                    .rate
                    .get(&slot)
                    .and_then(|state| state.motion_timestamp_us)
                    .map(|previous| {
                        let previous = previous % MOTION_TIMESTAMP_WRAP_US;
                        let current = timestamp_us % MOTION_TIMESTAMP_WRAP_US;
                        (current + MOTION_TIMESTAMP_WRAP_US - previous) % MOTION_TIMESTAMP_WRAP_US
                    })
                    .filter(|dt_us| *dt_us > 0 && *dt_us <= MAX_MOTION_DT_US)
                    .map(|dt_us| dt_us as f32 / 1_000_000.0)
                    .unwrap_or(STICK_FILTER_REFERENCE_INTERVAL_SECONDS);
                let rate = if use_filtered_imu {
                    self.tracker
                        .sample_rate(slot, controller.state.orientation, timestamp_us)
                        .map(|[yaw, pitch]| [-yaw, -pitch])
                } else {
                    self.raw_sample(controller)
                };
                Some((
                    rate.unwrap_or([0.0; 2]).map(f32::to_degrees),
                    sample_dt_seconds,
                ))
            } else {
                None
            };
            let state = self
                .rate
                .entry(slot)
                .or_insert_with(|| StickRateRuntime::new(now));
            state.observe_report(timestamp_us, target_rate_dps, now);
            let rate_dps = state.tick(now);
            let offset = [
                rate_to_stick_offset(rate_dps[0], options.sensitivity_x),
                rate_to_stick_offset(rate_dps[1], options.sensitivity_y),
            ];
            let mut output = [0.0_f32; 2];
            for axis in 0..2 {
                let signed = physical[axis] * 2.0 - 1.0;
                let modified = (signed / reduction + offset[axis]).clamp(-1.0, 1.0);
                output[axis] = (modified + 1.0) / 2.0;
            }
            controller.state.sticks[stick_index] = output;
        }
        self.tracker.retain_slots(&active);
        self.raw_timestamps.retain(|slot, _| active.contains(slot));
        self.rate.retain(|slot, _| active.contains(slot));
        self.slot_macs.retain(|slot, _| active.contains(slot));
    }

    fn raw_sample(&mut self, controller: &ControllerInfo) -> Option<[f32; 2]> {
        if controller.state.motion_timestamp_us == 0 {
            self.raw_timestamps.remove(&controller.slot);
            return None;
        }
        let now = controller.state.motion_timestamp_us % MOTION_TIMESTAMP_WRAP_US;
        let previous = self.raw_timestamps.insert(controller.slot, now)?;
        let dt_us = (now + MOTION_TIMESTAMP_WRAP_US - previous) % MOTION_TIMESTAMP_WRAP_US;
        if dt_us == 0 || dt_us > MAX_MOTION_DT_US {
            return None;
        }
        Some([
            // Match the original raw stick axes: horizontal gyro is
            // inverted for the Pro Controller sensor orientation, vertical
            // is not.
            -controller.state.gyro[2],
            -controller.state.gyro[1],
        ])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GyroMouseOptions {
    /// Horizontal sensitivity in pixels/radian (original `GyroMouseSensitivityX`).
    pub sensitivity_x: u16,
    /// Vertical sensitivity in pixels/radian (original `GyroMouseSensitivityY`).
    pub sensitivity_y: u16,
    /// Whether to use the fused AHRS pose (`UseFilteredIMU`); when false, raw
    /// angular velocity is integrated directly for lower latency.
    pub use_filtered_imu: bool,
}

impl Default for GyroMouseOptions {
    fn default() -> Self {
        Self {
            sensitivity_x: 1200,
            sensitivity_y: 800,
            use_filtered_imu: true,
        }
    }
}

#[derive(Default)]
pub struct GyroMouse {
    tracker: PoseTracker,
    raw_timestamps: std::collections::HashMap<u8, u64>,
    fractional_pixels: [f32; 2],
}

impl GyroMouse {
    /// Forget all pose baselines, for example while the feature is disabled or
    /// when switching between filtered and raw IMU sources.
    pub fn reset(&mut self) {
        self.tracker.previous_poses.clear();
        self.raw_timestamps.clear();
        self.fractional_pixels = [0.0; 2];
    }

    /// Apply incremental yaw/pitch changes from each controller's IMU.
    /// The initial sample only establishes a baseline to avoid cursor jumps.
    pub fn update(&mut self, controllers: &[ControllerInfo], options: GyroMouseOptions) {
        let motion = if options.use_filtered_imu {
            accumulate_mouse_motion(&mut self.tracker, controllers)
        } else {
            accumulate_raw_motion(&mut self.raw_timestamps, controllers)
        };
        let pixels = gyro_mouse_pixels(motion, options);
        let [dx, dy] = quantize_with_remainder(pixels, &mut self.fractional_pixels);
        if dx != 0 || dy != 0 {
            send_mouse_motion(dx, dy);
        }
    }
}

/// Sum this frame's raw angular-velocity yaw/pitch motion as pixel steps
/// (same units as [`accumulate_mouse_motion`] before sensitivity scaling).
fn accumulate_raw_motion(
    timestamps: &mut std::collections::HashMap<u8, u64>,
    controllers: &[ControllerInfo],
) -> [f32; 2] {
    let mut pixels = [0.0; 2];
    let mut active = HashSet::new();
    for controller in controllers {
        if !controller.state.connected || controller.state.motion_timestamp_us == 0 {
            continue;
        }
        active.insert(controller.slot);
        let now = controller.state.motion_timestamp_us % MOTION_TIMESTAMP_WRAP_US;
        let Some(previous) = timestamps.insert(controller.slot, now) else {
            continue;
        };
        let dt_us = (now + MOTION_TIMESTAMP_WRAP_US - previous) % MOTION_TIMESTAMP_WRAP_US;
        if dt_us == 0 || dt_us > MAX_MOTION_DT_US {
            continue;
        }
        let dt = dt_us as f32 / 1_000_000.0;
        let [yaw, pitch] = apply_dead_zone(
            [
                controller.state.gyro[2] * dt,
                -controller.state.gyro[1] * dt,
            ],
            dt,
        );
        pixels[0] += yaw * PIXELS_PER_RADIAN;
        pixels[1] += pitch * PIXELS_PER_RADIAN;
    }
    timestamps.retain(|slot, _| active.contains(slot));
    pixels
}

/// Per-slot fused-pose baselines used to derive frame-to-frame rotation vectors.
#[derive(Default)]
struct PoseTracker {
    previous_poses: HashMap<u8, ([f32; 4], u64)>,
}

impl PoseTracker {
    /// Track one valid fused-pose sample for `slot`. The first sample only
    /// establishes a baseline and returns `None`; later samples return
    /// dead-zoned yaw/pitch rotation-vector components in radians.
    fn sample(&mut self, slot: u8, orientation: [f32; 4], timestamp_us: u64) -> Option<[f32; 2]> {
        self.sample_with_interval(slot, orientation, timestamp_us)
            .map(|(delta, dt)| apply_dead_zone(delta, dt))
    }

    /// Derive local yaw/pitch angular velocity from adjacent fused poses.
    fn sample_rate(
        &mut self,
        slot: u8,
        orientation: [f32; 4],
        timestamp_us: u64,
    ) -> Option<[f32; 2]> {
        let (delta, dt_seconds) = self.sample_with_interval(slot, orientation, timestamp_us)?;
        if dt_seconds <= 0.0 {
            return Some([0.0; 2]);
        }
        Some(delta.map(|value| value / dt_seconds))
    }

    fn sample_with_interval(
        &mut self,
        slot: u8,
        orientation: [f32; 4],
        timestamp_us: u64,
    ) -> Option<([f32; 2], f32)> {
        let current = normalized_orientation(orientation)?;
        let now = timestamp_us % MOTION_TIMESTAMP_WRAP_US;
        let (previous_orientation, previous_timestamp) =
            self.previous_poses.insert(slot, (current, now))?;
        let dt_us =
            (now + MOTION_TIMESTAMP_WRAP_US - previous_timestamp) % MOTION_TIMESTAMP_WRAP_US;
        if dt_us == 0 || dt_us > MAX_MOTION_DT_US {
            return Some(([0.0; 2], 0.0));
        }
        let dt_seconds = dt_us as f32 / 1_000_000.0;
        let delta = quaternion_delta_yaw_pitch(previous_orientation, current);
        Some((delta, dt_seconds))
    }

    /// Drop baselines for slots that are no longer reporting active motion.
    fn retain_slots(&mut self, active: &HashSet<u8>) {
        self.previous_poses.retain(|slot, _| active.contains(slot));
    }
}

/// Sum this frame's relative mouse movement in pixel units across active
/// controllers using quaternion rotation-vector deltas.
fn accumulate_mouse_motion(tracker: &mut PoseTracker, controllers: &[ControllerInfo]) -> [f32; 2] {
    let mut pixels = [0.0; 2];
    let mut active = HashSet::new();
    for controller in controllers {
        if !controller.state.connected || controller.state.motion_timestamp_us == 0 {
            continue;
        }
        active.insert(controller.slot);
        if let Some([yaw, pitch]) = tracker.sample(
            controller.slot,
            controller.state.orientation,
            controller.state.motion_timestamp_us,
        ) {
            pixels[0] += yaw * PIXELS_PER_RADIAN;
            pixels[1] -= pitch * PIXELS_PER_RADIAN;
        }
    }
    tracker.retain_slots(&active);
    pixels
}

fn normalized_orientation(mut q: [f32; 4]) -> Option<[f32; 4]> {
    if !q.iter().all(|value| value.is_finite()) {
        return None;
    }
    let norm = q.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return None;
    }
    for value in &mut q {
        *value /= norm;
    }
    Some(q)
}

fn quaternion_multiply(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [aw, ax, ay, az] = a;
    let [bw, bx, by, bz] = b;
    [
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
    ]
}

/// Incremental rotation vector (yaw around Z, pitch around Y) from `previous`
/// to `current` expressed in the controller's local frame. This replaces
/// global Euler differences so large tilts/rolls do not couple the axes.
fn quaternion_delta_yaw_pitch(previous: [f32; 4], current: [f32; 4]) -> [f32; 2] {
    let conjugate = [previous[0], -previous[1], -previous[2], -previous[3]];
    let [mut w, mut x, mut y, mut z] = quaternion_multiply(conjugate, current);
    if w < 0.0 {
        w = -w;
        x = -x;
        y = -y;
        z = -z;
    }
    let vector_length = (x * x + y * y + z * z).sqrt();
    if vector_length <= 1e-8 {
        return [0.0, 0.0];
    }
    let angle = 2.0 * vector_length.atan2(w);
    let scale = angle / vector_length;
    [z * scale, y * scale]
}

/// Suppress per-frame jitter below the equivalent angular-velocity threshold.
fn apply_dead_zone(delta: [f32; 2], dt_seconds: f32) -> [f32; 2] {
    let threshold = DEAD_ZONE_RAD_PER_SEC * dt_seconds.max(0.0);
    [
        if delta[0].abs() >= threshold {
            delta[0]
        } else {
            0.0
        },
        if delta[1].abs() >= threshold {
            delta[1]
        } else {
            0.0
        },
    ]
}

/// Round pixel movement to integer mouse steps and cap one frame's jump.
#[cfg(test)]
fn quantize_and_clamp(pixels: [f32; 2]) -> [i32; 2] {
    [
        pixels[0]
            .round()
            .clamp(-MAX_PIXELS_PER_FRAME, MAX_PIXELS_PER_FRAME) as i32,
        pixels[1]
            .round()
            .clamp(-MAX_PIXELS_PER_FRAME, MAX_PIXELS_PER_FRAME) as i32,
    ]
}

#[cfg(test)]
fn apply_sensitivity(pixels: [f32; 2], sensitivity: u16) -> [f32; 2] {
    apply_sensitivity_xy(pixels, sensitivity, sensitivity)
}

/// Convert raw/filtered motion into signed mouse pixels. Pro Controller sensor
/// axes are opposite to Windows cursor conventions on both horizontal and
/// vertical axes (original BetterJoy negates gyro Y/Z when feeding its AHRS),
/// so both axes are flipped to keep physical rotation direction consistent.
fn gyro_mouse_pixels(motion: [f32; 2], options: GyroMouseOptions) -> [f32; 2] {
    apply_sensitivity_xy(
        [-motion[0], -motion[1]],
        options.sensitivity_x,
        options.sensitivity_y,
    )
}

fn apply_sensitivity_xy(pixels: [f32; 2], sensitivity_x: u16, sensitivity_y: u16) -> [f32; 2] {
    [
        pixels[0] * (f32::from(sensitivity_x) / PIXELS_PER_RADIAN),
        pixels[1] * (f32::from(sensitivity_y) / PIXELS_PER_RADIAN),
    ]
}

fn quantize_with_remainder(pixels: [f32; 2], remainder: &mut [f32; 2]) -> [i32; 2] {
    let mut result = [0; 2];
    for axis in 0..2 {
        let total = pixels[axis] + remainder[axis];
        let integral = total.trunc();
        let clamped = integral.clamp(-MAX_PIXELS_PER_FRAME, MAX_PIXELS_PER_FRAME);
        result[axis] = clamped as i32;
        remainder[axis] = if clamped == integral {
            total - integral
        } else {
            0.0
        };
    }
    result
}

fn send_mouse_motion(dx: i32, dy: i32) {
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT,
        };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::ControllerState;

    fn controller(slot: u8, connected: bool, timestamp_us: u64, yaw: f32) -> ControllerInfo {
        let half_yaw = yaw * 0.5;
        ControllerInfo {
            slot,
            mac: [0; 6],
            state: ControllerState {
                connected,
                motion_timestamp_us: timestamp_us,
                orientation: [half_yaw.cos(), 0.0, 0.0, half_yaw.sin()],
                ..ControllerState::default()
            },
        }
    }

    fn yaw_orientation(yaw: f32) -> [f32; 4] {
        let half = yaw * 0.5;
        [half.cos(), 0.0, 0.0, half.sin()]
    }

    fn orientation(yaw: f32, pitch: f32) -> [f32; 4] {
        let hy = pitch * 0.5;
        let hp = yaw * 0.5;
        quaternion_multiply(
            [hy.cos(), 0.0, hy.sin(), 0.0],
            [hp.cos(), 0.0, 0.0, hp.sin()],
        )
    }

    #[test]
    fn first_sample_only_establishes_baseline() {
        let mut tracker = PoseTracker::default();
        assert_eq!(tracker.sample(0, orientation(1.2, -0.4), 5_000), None);
        assert_eq!(
            tracker.sample(0, orientation(1.2, -0.4), 10_000),
            Some([0.0, 0.0])
        );

        let mut tracker = PoseTracker::default();
        let first = [controller(0, true, 5_000, 1.0)];
        assert_eq!(accumulate_mouse_motion(&mut tracker, &first), [0.0, 0.0]);

        let same_pose = [controller(0, true, 10_000, 1.0)];
        assert_eq!(
            accumulate_mouse_motion(&mut tracker, &same_pose),
            [0.0, 0.0]
        );

        let moved = [controller(0, true, 15_000, 1.1)];
        assert!(accumulate_mouse_motion(&mut tracker, &moved)[0] > 0.0);
    }

    #[test]
    fn yaw_delta_wraps_across_pi_boundary() {
        let mut tracker = PoseTracker::default();
        assert_eq!(tracker.sample(0, yaw_orientation(3.13), 5_000), None);
        let delta = tracker
            .sample(0, yaw_orientation(-3.13), 10_000)
            .expect("second sample has a delta");
        let expected = std::f32::consts::TAU - 6.26;
        assert!(
            (delta[0] - expected).abs() < 1e-3,
            "wrapped delta was {}",
            delta[0]
        );
        assert_eq!(delta[1], 0.0);
    }

    #[test]
    fn dead_zone_suppresses_jitter_without_accumulating() {
        let mut tracker = PoseTracker::default();
        assert_eq!(tracker.sample(0, orientation(0.0, 0.0), 5_000), None);
        assert_eq!(
            tracker.sample(0, orientation(0.00005, -0.0001), 10_000),
            Some([0.0, 0.0])
        );
        // Still below the angular-velocity threshold even though the total
        // shift from the original baseline now exceeds it.
        assert_eq!(
            tracker.sample(0, orientation(0.00008, -0.00012), 15_000),
            Some([0.0, 0.0])
        );

        let delta = tracker
            .sample(0, orientation(0.01, -0.02), 20_000)
            .expect("deliberate motion is kept");
        assert!(delta[0] > 0.0 && delta[1] < 0.0);

        let threshold = DEAD_ZONE_RAD_PER_SEC * 0.005;
        assert_eq!(
            apply_dead_zone([threshold, -threshold], 0.005),
            [threshold, -threshold]
        );
        assert_eq!(
            apply_dead_zone([threshold * 0.9, -threshold * 0.9], 0.005),
            [0.0, 0.0]
        );
    }

    #[test]
    fn irori_style_mapping_uses_180_dps_as_full_stick_reference() {
        assert!((rate_to_stick_offset(180.0, STICK_SENSITIVITY_REFERENCE) - 1.0).abs() < 1e-6);
        assert!((rate_to_stick_offset(-180.0, STICK_SENSITIVITY_REFERENCE) + 1.0).abs() < 1e-6);
        assert!((rate_to_stick_offset(180.0, 40.0) - 0.628_32).abs() < 1e-4);
    }

    #[test]
    fn raw_stick_filter_uses_actual_report_interval() {
        let mut fast = motion_controller(0, 5_000, [0.0, 0.0, 1.0]);
        let mut slow = motion_controller(1, 5_000, [0.0, 0.0, 1.0]);
        fast.state.sticks = [[0.5, 0.5]; 2];
        slow.state.sticks = [[0.5, 0.5]; 2];
        let options = GyroStickOptions::default();
        let mut stick = GyroStick::default();
        stick.apply(
            &mut [fast.clone(), slow.clone()],
            StickTarget::Right,
            false,
            options,
        );
        fast.state.motion_timestamp_us = 20_000;
        slow.state.motion_timestamp_us = 35_000;
        let mut controllers = [fast, slow];
        stick.apply(&mut controllers, StickTarget::Right, false, options);
        let rate = 1.0_f32.to_degrees();
        let base =
            rate / STICK_MAX_RATE_DPS * (options.sensitivity_x / STICK_SENSITIVITY_REFERENCE) / 2.0;
        let fast_x = 0.5 - base * rate_filter_alpha(0.015);
        let slow_x = 0.5 - base * rate_filter_alpha(0.030);
        assert!((controllers[0].state.sticks[1][0] - fast_x).abs() < 1e-6);
        assert!((controllers[1].state.sticks[1][0] - slow_x).abs() < 1e-6);
        assert!(controllers[1].state.sticks[1][0] < controllers[0].state.sticks[1][0]);
    }

    #[test]
    fn angular_rate_sample_is_held_between_reports_and_cleared_when_stale() {
        let start = Instant::now();
        let mut runtime = StickRateRuntime::new(start);
        runtime.observe_report(5_000, Some(([90.0, -45.0], 0.005)), start);
        let first = runtime.tick(start + Duration::from_millis(1));
        assert!((first[0] - 18.0).abs() < 1e-5 && (first[1] + 9.0).abs() < 1e-5);
        assert_eq!(runtime.tick(start + Duration::from_millis(2)), first);

        runtime.observe_report(
            15_000,
            Some(([90.0, -45.0], 0.010)),
            start + Duration::from_millis(10),
        );
        let second = runtime.tick(start + Duration::from_millis(11));
        assert!((second[0] - 43.92).abs() < 1e-5);
        assert!((second[1] + 21.96).abs() < 1e-5);

        let stale = runtime.tick(start + Duration::from_millis(50));
        assert_eq!(stale, [0.0, 0.0]);
    }

    #[test]
    fn single_frame_movement_is_clamped() {
        assert_eq!(quantize_and_clamp([1000.0, -1000.0]), [200, -200]);
        assert_eq!(quantize_and_clamp([-250.0, 250.0]), [-200, 200]);
        assert_eq!(quantize_and_clamp([12.6, -12.4]), [13, -12]);

        let mut tracker = PoseTracker::default();
        let baseline = [
            controller(0, true, 5_000, 0.0),
            controller(1, true, 5_000, 0.0),
        ];
        assert_eq!(accumulate_mouse_motion(&mut tracker, &baseline), [0.0, 0.0]);
        let moved = [
            controller(0, true, 10_000, 0.5),
            controller(1, true, 10_000, 0.5),
        ];
        let pixels = accumulate_mouse_motion(&mut tracker, &moved);
        assert!(pixels[0] > MAX_PIXELS_PER_FRAME);
        assert_eq!(quantize_and_clamp(pixels), [200, 0]);
    }

    #[test]
    fn configured_sensitivity_scales_motion_from_default() {
        assert_eq!(apply_sensitivity([100.0, -50.0], 500), [100.0, -50.0]);
        assert_eq!(apply_sensitivity([100.0, -50.0], 1_000), [200.0, -100.0]);
        assert_eq!(apply_sensitivity([100.0, -50.0], 250), [50.0, -25.0]);
    }

    #[test]
    fn subpixel_motion_accumulates_instead_of_being_lost() {
        let mut remainder = [0.0; 2];
        assert_eq!(
            quantize_with_remainder([0.25, -0.25], &mut remainder),
            [0, 0]
        );
        assert_eq!(
            quantize_with_remainder([0.25, -0.25], &mut remainder),
            [0, 0]
        );
        assert_eq!(remainder, [0.5, -0.5]);
        assert_eq!(
            quantize_with_remainder([0.25, -0.25], &mut remainder),
            [0, 0]
        );
        assert_eq!(
            quantize_with_remainder([0.25, -0.25], &mut remainder),
            [1, -1]
        );
        assert_eq!(remainder, [0.0, 0.0]);
        assert_eq!(quantize_with_remainder([1.25, 0.0], &mut remainder), [1, 0]);
        assert_eq!(remainder, [0.25, 0.0]);
    }

    #[test]
    fn controller_slots_keep_independent_baselines() {
        let mut tracker = PoseTracker::default();
        assert_eq!(tracker.sample(0, orientation(0.0, 0.0), 5_000), None);
        assert_eq!(tracker.sample(1, orientation(1.0, -0.5), 5_000), None);
        let delta = tracker
            .sample(0, orientation(0.25, 0.0), 10_000)
            .expect("slot 0 movement");
        assert!((delta[0] - 0.25).abs() < 1e-3);
        assert_eq!(
            tracker.sample(1, orientation(1.0, -0.5), 10_000),
            Some([0.0, 0.0])
        );

        let mut tracker = PoseTracker::default();
        let baseline = [
            controller(0, true, 5_000, 0.0),
            controller(1, true, 5_000, 0.0),
        ];
        assert_eq!(accumulate_mouse_motion(&mut tracker, &baseline), [0.0, 0.0]);
        let moved = [
            controller(0, true, 10_000, 0.0),
            controller(1, true, 10_000, 0.1),
        ];
        let pixels = accumulate_mouse_motion(&mut tracker, &moved);
        assert!(pixels[0] > 40.0 && pixels[0] < 60.0);
    }

    #[test]
    fn disconnect_clears_slot_baseline_without_cursor_jump() {
        let mut tracker = PoseTracker::default();
        let establish = [controller(0, true, 5_000, 0.0)];
        assert_eq!(
            accumulate_mouse_motion(&mut tracker, &establish),
            [0.0, 0.0]
        );

        let moving = [controller(0, true, 10_000, 0.1)];
        assert_ne!(accumulate_mouse_motion(&mut tracker, &moving)[0], 0.0);

        let disconnected = [controller(0, false, 15_000, 0.1)];
        assert_eq!(
            accumulate_mouse_motion(&mut tracker, &disconnected),
            [0.0, 0.0]
        );
        assert!(!tracker.previous_poses.contains_key(&0));

        // Reconnecting at a very different orientation only rebuilds the
        // baseline instead of applying a jump against the stale pose.
        let reconnect = [controller(0, true, 20_000, 1.0)];
        assert_eq!(
            accumulate_mouse_motion(&mut tracker, &reconnect),
            [0.0, 0.0]
        );
        let after_reconnect = [controller(0, true, 25_000, 1.1)];
        assert!(accumulate_mouse_motion(&mut tracker, &after_reconnect)[0] > 0.0);
    }

    #[test]
    fn disconnect_cleanup_keeps_other_active_slots() {
        let mut tracker = PoseTracker::default();
        let baseline = [
            controller(0, true, 5_000, 0.0),
            controller(1, true, 5_000, 0.0),
        ];
        assert_eq!(accumulate_mouse_motion(&mut tracker, &baseline), [0.0, 0.0]);

        let partial = [
            controller(0, false, 10_000, 0.0),
            controller(1, true, 10_000, 0.1),
        ];
        let pixels = accumulate_mouse_motion(&mut tracker, &partial);
        assert!(pixels[0] > 40.0 && pixels[0] < 60.0);
        assert!(!tracker.previous_poses.contains_key(&0));
        assert!(tracker.previous_poses.contains_key(&1));
    }

    #[test]
    fn zero_motion_timestamp_clears_slot_baseline() {
        let mut tracker = PoseTracker::default();
        assert_eq!(
            accumulate_mouse_motion(&mut tracker, &[controller(0, true, 5_000, 0.0)]),
            [0.0, 0.0]
        );
        assert_eq!(
            accumulate_mouse_motion(&mut tracker, &[controller(0, true, 0, 0.5)]),
            [0.0, 0.0]
        );
        assert!(!tracker.previous_poses.contains_key(&0));
    }

    #[test]
    fn reset_forgets_baselines_while_feature_is_disabled() {
        let mut mouse = GyroMouse::default();
        assert_eq!(
            accumulate_mouse_motion(&mut mouse.tracker, &[controller(0, true, 5_000, 0.0)]),
            [0.0, 0.0]
        );
        mouse.reset();
        assert!(mouse.tracker.previous_poses.is_empty());
    }

    #[test]
    fn identity_orientation_has_no_mouse_angles() {
        assert_eq!(
            quaternion_delta_yaw_pitch([1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]),
            [0.0, 0.0]
        );
    }

    fn motion_controller(slot: u8, timestamp_us: u64, gyro: [f32; 3]) -> ControllerInfo {
        ControllerInfo {
            slot,
            mac: [0; 6],
            state: ControllerState {
                connected: true,
                motion_timestamp_us: timestamp_us,
                gyro,
                ..ControllerState::default()
            },
        }
    }

    #[test]
    fn raw_gyro_integrates_yaw_and_pitch_only_on_new_samples() {
        let mut timestamps = std::collections::HashMap::new();
        let first = [motion_controller(0, 15_000, [0.0, 0.0, 2.0])];
        assert_eq!(accumulate_raw_motion(&mut timestamps, &first), [0.0, 0.0]);
        // Repeated polling without a new HID report must not accumulate motion.
        assert_eq!(accumulate_raw_motion(&mut timestamps, &first), [0.0, 0.0]);
        let second = [motion_controller(0, 30_000, [0.0, -1.0, 2.0])];
        let delta = accumulate_raw_motion(&mut timestamps, &second);
        assert!((delta[0] - 15.0).abs() < 1e-3, "yaw {delta:?}");
        assert!((delta[1] - 7.5).abs() < 1e-3, "pitch {delta:?}");
        // Abnormal gaps are ignored.
        assert_eq!(
            accumulate_raw_motion(&mut timestamps, &[motion_controller(0, 500_000, [0.0; 3])]),
            [0.0, 0.0]
        );
    }

    #[test]
    fn gyro_stick_adds_yaw_and_pitch_to_selected_stick_with_reduction() {
        let mut controller = motion_controller(0, 15_000, [0.0, -2.0, 4.0]);
        controller.state.sticks = [[0.5, 0.5], [0.5, 0.5]];
        let mut stick = GyroStick::default();
        // First sample establishes the raw timestamp baseline.
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            GyroStickOptions::default(),
        );
        assert_eq!(controller.state.sticks[1], [0.5, 0.5]);

        controller.state.motion_timestamp_us = 30_000;
        controller.state.gyro = [0.0, -2.0, 4.0];
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            GyroStickOptions::default(),
        );
        // Raw angular velocity drives the selected stick's two axes.
        assert!((controller.state.sticks[0][0] - 0.5).abs() < 1e-6);
        assert!((controller.state.sticks[0][1] - 0.5).abs() < 1e-6);
        let alpha = rate_filter_alpha(0.015);
        let rate_x = -4.0_f32.to_degrees() * alpha;
        let rate_y = 2.0_f32.to_degrees() * alpha;
        let expected_x = (0.5
            + (rate_x / STICK_MAX_RATE_DPS
                * (GyroStickOptions::default().sensitivity_x / STICK_SENSITIVITY_REFERENCE))
                / 2.0)
            .clamp(0.0, 1.0);
        let expected_y = 0.5
            + (rate_y / STICK_MAX_RATE_DPS
                * (GyroStickOptions::default().sensitivity_y / STICK_SENSITIVITY_REFERENCE))
                / 2.0;
        assert!((controller.state.sticks[1][0] - expected_x).abs() < 1e-6);
        assert!((controller.state.sticks[1][1] - expected_y).abs() < 1e-6);

        // Repeated main-loop iterations hold the latest report's angular rate.
        controller.state.sticks[1] = [0.5, 0.5];
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            GyroStickOptions::default(),
        );
        assert!((controller.state.sticks[1][0] - expected_x).abs() < 1e-6);
        assert!((controller.state.sticks[1][1] - expected_y).abs() < 1e-6);

        // Physical input is still combined with the report-sampled gyro contribution.
        controller.state.sticks[1] = [0.75, 0.75];
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            GyroStickOptions::default(),
        );
        let expected_x = (((0.5 / 1.5)
            - 4.0_f32.to_degrees() * rate_filter_alpha(0.015) / STICK_MAX_RATE_DPS
                * (GyroStickOptions::default().sensitivity_x / STICK_SENSITIVITY_REFERENCE))
            .clamp(-1.0, 1.0)
            + 1.0)
            / 2.0;
        assert!((controller.state.sticks[1][0] - expected_x).abs() < 1e-4);
        assert!(controller.state.sticks[1][1] > 0.5);
    }

    #[test]
    fn gyro_stick_uses_configured_sensitivity_and_reduction() {
        let mut controller = motion_controller(0, 15_000, [0.0, 0.0, 0.0]);
        controller.state.sticks = [[0.5, 0.5], [0.5, 0.5]];
        let mut stick = GyroStick::default();
        let options = GyroStickOptions {
            sensitivity_x: 3.3,
            sensitivity_y: -3.3,
            reduction: 1.5,
        };
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            options,
        );
        controller.state.motion_timestamp_us = 30_000;
        controller.state.gyro = [0.0, 0.5, 0.5];
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            options,
        );
        let filtered_rate = 0.5_f32.to_degrees() * rate_filter_alpha(0.015);
        let offset = filtered_rate / STICK_MAX_RATE_DPS * (3.3 / STICK_SENSITIVITY_REFERENCE);
        let expected_x = 0.5 - offset / 2.0;
        let expected_y = 0.5 + offset / 2.0;
        assert!((controller.state.sticks[1][0] - expected_x).abs() < 1e-6);
        assert!((controller.state.sticks[1][1] - expected_y).abs() < 1e-6);
    }

    #[test]
    fn raw_and_filtered_gyro_stick_share_radian_scale() {
        let options = GyroStickOptions {
            sensitivity_x: 40.0,
            sensitivity_y: 10.0,
            reduction: 1.5,
        };
        let mut raw_controller = motion_controller(0, 30_000, [0.0, 0.0, 0.0]);
        raw_controller.state.sticks = [[0.5, 0.5], [0.5, 0.5]];
        let mut filtered_controller = controller(0, true, 5_000, 0.0);
        filtered_controller.state.sticks = [[0.5, 0.5], [0.5, 0.5]];
        let mut raw_stick = GyroStick::default();
        let mut filtered_stick = GyroStick::default();
        let start = Instant::now();
        // Baseline samples.
        raw_controller.state.motion_timestamp_us = 15_000;
        raw_stick.apply(
            std::slice::from_mut(&mut raw_controller),
            StickTarget::Right,
            false,
            options,
        );
        filtered_stick.apply_at(
            std::slice::from_mut(&mut filtered_controller),
            StickTarget::Right,
            true,
            options,
            start,
        );
        // Both paths represent the same angular velocity (0.02 rad / 15 ms).
        raw_controller.state.motion_timestamp_us = 30_000;
        raw_controller.state.gyro = [0.0, 0.0, 0.02 / 0.015];
        raw_stick.apply(
            std::slice::from_mut(&mut raw_controller),
            StickTarget::Right,
            false,
            options,
        );
        filtered_controller.state.motion_timestamp_us = 20_000;
        let half_yaw = 0.02_f32 * 0.5;
        filtered_controller.state.orientation = [half_yaw.cos(), 0.0, 0.0, half_yaw.sin()];
        filtered_stick.apply_at(
            std::slice::from_mut(&mut filtered_controller),
            StickTarget::Right,
            true,
            options,
            start + Duration::from_millis(20),
        );
        let filtered_rate = (0.02_f32 / 0.015).to_degrees() * rate_filter_alpha(0.015);
        let expected = 0.5
            - (filtered_rate / STICK_MAX_RATE_DPS
                * (options.sensitivity_x / STICK_SENSITIVITY_REFERENCE))
                / 2.0;
        assert!((raw_controller.state.sticks[1][0] - expected).abs() < 1e-3);
        assert!((filtered_controller.state.sticks[1][0] - expected).abs() < 1e-3);
        assert_eq!(raw_controller.state.sticks[1][1], 0.5);
        assert_eq!(filtered_controller.state.sticks[1][1], 0.5);
    }

    #[test]
    fn fused_rate_mapping_is_independent_of_report_interval() {
        let options = GyroStickOptions {
            sensitivity_x: 2.0,
            sensitivity_y: 2.0,
            ..GyroStickOptions::default()
        };
        let mut fast = controller(0, true, 5_000, 0.0);
        let mut slow = controller(1, true, 5_000, 0.0);
        fast.state.sticks = [[0.5, 0.5]; 2];
        slow.state.sticks = [[0.5, 0.5]; 2];
        let mut stick = GyroStick::default();
        let start = Instant::now();
        stick.apply_at(
            &mut [fast.clone(), slow.clone()],
            StickTarget::Right,
            true,
            options,
            start,
        );

        // Both represent 1 rad/s yaw across different report intervals.
        fast.state.motion_timestamp_us = 10_000;
        fast.state.orientation = yaw_orientation(0.005);
        slow.state.motion_timestamp_us = 20_000;
        slow.state.orientation = yaw_orientation(0.015);
        let mut controllers = [fast, slow];
        stick.apply_at(
            &mut controllers,
            StickTarget::Right,
            true,
            options,
            start + Duration::from_millis(20),
        );
        let rate = 1.0_f32.to_degrees();
        let expected = 0.5
            - (rate * rate_filter_alpha(0.005) / STICK_MAX_RATE_DPS
                * (options.sensitivity_x / STICK_SENSITIVITY_REFERENCE))
                / 2.0;
        let expected_slow = 0.5
            - (rate * rate_filter_alpha(0.015) / STICK_MAX_RATE_DPS
                * (options.sensitivity_x / STICK_SENSITIVITY_REFERENCE))
                / 2.0;
        assert!(
            (controllers[0].state.sticks[1][0] - expected).abs() < 5e-5,
            "actual={} expected={expected}",
            controllers[0].state.sticks[1][0]
        );
        assert!(
            (controllers[1].state.sticks[1][0] - expected_slow).abs() < 5e-5,
            "actual={} expected={expected_slow}",
            controllers[1].state.sticks[1][0]
        );
    }

    #[test]
    fn filtered_gyro_stick_keeps_pose_deltas_in_radians() {
        let mut controller = controller(0, true, 5_000, 0.0);
        controller.state.sticks = [[0.5, 0.5], [0.5, 0.5]];
        let options = GyroStickOptions {
            sensitivity_x: 3.3,
            sensitivity_y: -3.3,
            reduction: 1.5,
        };
        let mut stick = GyroStick::default();
        let start = Instant::now();
        stick.apply_at(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            true,
            options,
            start,
        );
        controller.state.motion_timestamp_us = 15_000;
        controller.state.orientation = [0.9996875, 0.0, 0.0, 0.0249974];
        stick.apply_at(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            true,
            options,
            start + Duration::from_millis(20),
        );
        let rate = (0.05_f32 / 0.010).to_degrees() * rate_filter_alpha(0.010);
        let expected_x = 0.5
            - (rate / STICK_MAX_RATE_DPS * (options.sensitivity_x / STICK_SENSITIVITY_REFERENCE))
                / 2.0;
        assert!((controller.state.sticks[1][0] - expected_x).abs() < 1e-3);
        assert!((controller.state.sticks[1][1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn gyro_stick_can_target_left_stick_and_uses_filtered_pose() {
        let mut controller = controller(0, true, 5_000, 0.0);
        controller.state.sticks = [[0.5, 0.5], [0.5, 0.5]];
        let mut stick = GyroStick::default();
        let start = Instant::now();
        stick.apply_at(
            std::slice::from_mut(&mut controller),
            StickTarget::Left,
            true,
            GyroStickOptions::default(),
            start,
        );
        controller.state.motion_timestamp_us = 10_000;
        controller.state.orientation = {
            let half_yaw = 0.1_f32 * 0.5;
            [half_yaw.cos(), 0.0, 0.0, half_yaw.sin()]
        };
        stick.apply_at(
            std::slice::from_mut(&mut controller),
            StickTarget::Left,
            true,
            GyroStickOptions::default(),
            start + Duration::from_millis(20),
        );
        assert_eq!(controller.state.sticks[1], [0.5, 0.5]);
        // The 5 ms report applies 20% of the yaw rate; pitch stays central.
        assert!((controller.state.sticks[0][0] - 0.1).abs() < 1e-5);
        assert!((controller.state.sticks[0][1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn quaternion_delta_is_local_and_decoupled_from_base_roll() {
        let half = std::f32::consts::FRAC_PI_4; // 90° roll around X
        let base = [half.cos(), half.sin(), 0.0, 0.0];
        let rotated = quaternion_multiply(base, yaw_orientation(0.08));
        let [yaw, pitch] = quaternion_delta_yaw_pitch(base, rotated);
        assert!((yaw - 0.08).abs() < 1e-4, "yaw {yaw}");
        assert!(pitch.abs() < 1e-4, "pitch {pitch}");
    }

    #[test]
    fn gyro_mouse_flips_both_axes_and_scales_by_sensitivity() {
        let options = GyroMouseOptions {
            sensitivity_x: 1200,
            sensitivity_y: 800,
            use_filtered_imu: false,
        };
        // Positive yaw/pitch motion (already scaled by PIXELS_PER_RADIAN)
        // must produce negative dx/dy (Pro sensor axes are inverted relative
        // to Windows cursor movement) and scale directly by sensitivity.
        assert_eq!(gyro_mouse_pixels([250.0, 250.0], options), [-600.0, -400.0]);
        assert_eq!(gyro_mouse_pixels([-125.0, 375.0], options), [300.0, -600.0]);
    }

    #[test]
    fn xy_sensitivity_scales_axes_independently() {
        assert_eq!(
            apply_sensitivity_xy([100.0, -100.0], 1000, 250),
            [200.0, -50.0]
        );
        let scaled = apply_sensitivity_xy([100.0, -100.0], 1200, 800);
        assert!((scaled[0] - 240.0).abs() < 1e-3 && (scaled[1] + 160.0).abs() < 1e-3);
    }

    #[test]
    fn reset_clears_raw_baselines() {
        let mut mouse = GyroMouse::default();
        let first = [motion_controller(0, 15_000, [0.0, 0.0, 2.0])];
        assert_eq!(
            accumulate_raw_motion(&mut mouse.raw_timestamps, &first),
            [0.0, 0.0]
        );
        assert_eq!(mouse.raw_timestamps.len(), 1);
        mouse.reset();
        assert!(mouse.raw_timestamps.is_empty());
    }
}
