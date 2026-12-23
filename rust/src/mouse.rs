//! IMU-fused orientation to relative Windows mouse movement.

use std::collections::{HashMap, HashSet};

use crate::controller::ControllerInfo;
use crate::imu::{MAX_MOTION_DT_US, MOTION_TIMESTAMP_WRAP_US};

const PIXELS_PER_RADIAN: f32 = 500.0;
const DEAD_ZONE_RADIANS: f32 = 0.0002;
const MAX_PIXELS_PER_FRAME: f32 = 200.0;
const RAD_TO_DEG: f32 = 180.0 / std::f32::consts::PI;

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
    /// 原版 `GyroStickSensitivityX`（默认 40.0）。
    pub sensitivity_x: f32,
    /// 原版 `GyroStickSensitivityY`（默认 10.0，允许负值反转方向）。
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

#[derive(Debug, Clone, Copy, PartialEq)]
struct StickSlotOutput {
    timestamp_us: u64,
    input: [f32; 2],
    output: [f32; 2],
}

#[derive(Default)]
pub struct GyroStick {
    tracker: PoseTracker,
    raw_timestamps: std::collections::HashMap<u8, u64>,
    outputs: std::collections::HashMap<u8, StickSlotOutput>,
}

impl GyroStick {
    /// Forget all motion baselines while gyro-to-stick is disabled.
    pub fn reset(&mut self) {
        self.tracker.previous_angles.clear();
        self.raw_timestamps.clear();
        self.outputs.clear();
    }

    /// Add each controller's yaw/pitch angular change to its chosen stick,
    /// matching the original BetterJoy `GyroToJoyOrMouse` joystick path.
    ///
    /// The physical stick range is divided by `GyroStickReduction` and the
    /// gyro offset is added before clamping to the full axis range. Results
    /// are cached between HID reports so repeated 1 ms polls keep the same
    /// virtual stick value instead of alternating gyro/non-gyro output.
    pub fn apply(
        &mut self,
        controllers: &mut [ControllerInfo],
        target: StickTarget,
        use_filtered_imu: bool,
        options: GyroStickOptions,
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
            let timestamp_us = controller.state.motion_timestamp_us;
            let physical = controller.state.sticks[stick_index];
            if let Some(cached) = self.outputs.get(&slot) {
                if cached.timestamp_us == timestamp_us && cached.input == physical {
                    controller.state.sticks[stick_index] = cached.output;
                    continue;
                }
            }
            let delta = if use_filtered_imu {
                let angles = euler_yaw_pitch(controller.state.orientation);
                self.tracker
                    .sample(slot, angles)
                    .map(|[yaw, pitch]| [yaw, -pitch])
            } else {
                self.raw_delta(controller)
            };
            // The physical stick range is reduced even when no new IMU sample
            // arrived, matching the original joystick path.
            let [yaw, pitch] = delta.unwrap_or([0.0, 0.0]);
            // Filtered pose deltas are radians just like the original
            // `cur_rotation`; raw angular velocity in the original is
            // degrees/second, while ControllerState stores radians/second.
            let sensitivity_scale = if use_filtered_imu { 1.0 } else { RAD_TO_DEG };
            let offset = [
                options.sensitivity_x * yaw * sensitivity_scale,
                options.sensitivity_y * pitch * sensitivity_scale,
            ];
            let mut output = [0.0_f32; 2];
            for axis in 0..2 {
                let signed = physical[axis] * 2.0 - 1.0;
                let modified = (signed / reduction + offset[axis]).clamp(-1.0, 1.0);
                output[axis] = (modified + 1.0) / 2.0;
            }
            self.outputs.insert(
                slot,
                StickSlotOutput {
                    timestamp_us,
                    input: physical,
                    output,
                },
            );
            controller.state.sticks[stick_index] = output;
        }
        self.tracker.retain_slots(&active);
        self.raw_timestamps.retain(|slot, _| active.contains(slot));
        self.outputs.retain(|slot, _| active.contains(slot));
    }

    fn raw_delta(&mut self, controller: &ControllerInfo) -> Option<[f32; 2]> {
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
        let dt = dt_us as f32 / 1_000_000.0;
        Some(apply_dead_zone([
            controller.state.gyro[2] * dt,
            -controller.state.gyro[1] * dt,
        ]))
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
        self.tracker.previous_angles.clear();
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
        let pixels = apply_sensitivity_xy(motion, options.sensitivity_x, options.sensitivity_y);
        let [dx, dy] = quantize_with_remainder(pixels, &mut self.fractional_pixels);
        if dx != 0 || dy != 0 {
            send_mouse_motion(dx, dy);
        }
    }
}

/// Sum this frame's raw angular-velocity yaw/pitch motion in radians.
fn accumulate_raw_motion(
    timestamps: &mut std::collections::HashMap<u8, u64>,
    controllers: &[ControllerInfo],
) -> [f32; 2] {
    let mut radians = [0.0; 2];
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
        let [yaw, pitch] = apply_dead_zone([
            controller.state.gyro[2] * dt,
            -controller.state.gyro[1] * dt,
        ]);
        radians[0] += yaw;
        radians[1] += pitch;
    }
    timestamps.retain(|slot, _| active.contains(slot));
    radians
}

/// Per-slot fused-pose baselines used to derive frame-to-frame yaw/pitch deltas.
#[derive(Default)]
struct PoseTracker {
    previous_angles: HashMap<u8, [f32; 2]>,
}

impl PoseTracker {
    /// Track one valid sample for `slot`. The first sample only establishes a
    /// baseline and returns `None`; later samples return dead-zoned yaw/pitch
    /// deltas in radians.
    fn sample(&mut self, slot: u8, angles: [f32; 2]) -> Option<[f32; 2]> {
        let previous = self.previous_angles.insert(slot, angles)?;
        Some(apply_dead_zone(pose_angle_delta(previous, angles)))
    }

    /// Drop baselines for slots that are no longer reporting active motion.
    fn retain_slots(&mut self, active: &HashSet<u8>) {
        self.previous_angles.retain(|slot, _| active.contains(slot));
    }
}

/// Sum this frame's relative mouse movement in pixels across active controllers.
fn accumulate_mouse_motion(tracker: &mut PoseTracker, controllers: &[ControllerInfo]) -> [f32; 2] {
    let mut pixels = [0.0; 2];
    let mut active = HashSet::new();
    for controller in controllers {
        if !controller.state.connected || controller.state.motion_timestamp_us == 0 {
            continue;
        }
        active.insert(controller.slot);
        let angles = euler_yaw_pitch(controller.state.orientation);
        if let Some([yaw, pitch]) = tracker.sample(controller.slot, angles) {
            pixels[0] += yaw * PIXELS_PER_RADIAN;
            pixels[1] -= pitch * PIXELS_PER_RADIAN;
        }
    }
    tracker.retain_slots(&active);
    pixels
}

/// Wrapped per-axis angle change between two fused yaw/pitch samples.
fn pose_angle_delta(previous: [f32; 2], current: [f32; 2]) -> [f32; 2] {
    [
        wrap_angle(current[0] - previous[0]),
        wrap_angle(current[1] - previous[1]),
    ]
}

/// Suppress per-frame pose jitter below the dead zone.
fn apply_dead_zone(delta: [f32; 2]) -> [f32; 2] {
    [
        if delta[0].abs() >= DEAD_ZONE_RADIANS {
            delta[0]
        } else {
            0.0
        },
        if delta[1].abs() >= DEAD_ZONE_RADIANS {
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

fn euler_yaw_pitch([w, x, y, z]: [f32; 4]) -> [f32; 2] {
    let pitch = (2.0 * (w * y - z * x)).clamp(-1.0, 1.0).asin();
    let yaw = (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z));
    [yaw, pitch]
}

fn wrap_angle(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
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

    #[test]
    fn first_sample_only_establishes_baseline() {
        let mut tracker = PoseTracker::default();
        assert_eq!(tracker.sample(0, [1.2, -0.4]), None);
        assert_eq!(tracker.sample(0, [1.2, -0.4]), Some([0.0, 0.0]));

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
        assert_eq!(tracker.sample(0, [3.13, 0.0]), None);
        let delta = tracker
            .sample(0, [-3.13, 0.0])
            .expect("second sample has a delta");
        let expected = std::f32::consts::TAU - 6.26;
        assert!(
            (delta[0] - expected).abs() < 1e-4,
            "wrapped delta was {}",
            delta[0]
        );
        assert_eq!(delta[1], 0.0);

        let wrapped = wrap_angle(-3.13 - 3.13);
        assert!(wrapped.abs() < 0.03, "wrapped delta was {wrapped}");
    }

    #[test]
    fn dead_zone_suppresses_jitter_without_accumulating() {
        let mut tracker = PoseTracker::default();
        assert_eq!(tracker.sample(0, [0.0, 0.0]), None);
        assert_eq!(tracker.sample(0, [0.00005, -0.0001]), Some([0.0, 0.0]));
        // Still below the threshold even though the total shift from the
        // original baseline now exceeds it.
        assert_eq!(tracker.sample(0, [0.00008, -0.00012]), Some([0.0, 0.0]));

        let delta = tracker
            .sample(0, [0.01, -0.02])
            .expect("deliberate motion is kept");
        assert!(delta[0] > 0.0 && delta[1] < 0.0);

        assert_eq!(
            apply_dead_zone([DEAD_ZONE_RADIANS, -DEAD_ZONE_RADIANS]),
            [DEAD_ZONE_RADIANS, -DEAD_ZONE_RADIANS]
        );
        assert_eq!(
            apply_dead_zone([DEAD_ZONE_RADIANS * 0.9, -DEAD_ZONE_RADIANS * 0.9]),
            [0.0, 0.0]
        );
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
        assert_eq!(tracker.sample(0, [0.0, 0.0]), None);
        assert_eq!(tracker.sample(1, [1.0, -0.5]), None);
        assert_eq!(tracker.sample(0, [0.25, 0.0]), Some([0.25, 0.0]));
        assert_eq!(tracker.sample(1, [1.0, -0.5]), Some([0.0, 0.0]));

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
        assert!(!tracker.previous_angles.contains_key(&0));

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
        assert!(!tracker.previous_angles.contains_key(&0));
        assert!(tracker.previous_angles.contains_key(&1));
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
        assert!(!tracker.previous_angles.contains_key(&0));
    }

    #[test]
    fn reset_forgets_baselines_while_feature_is_disabled() {
        let mut mouse = GyroMouse::default();
        assert_eq!(
            accumulate_mouse_motion(&mut mouse.tracker, &[controller(0, true, 5_000, 0.0)]),
            [0.0, 0.0]
        );
        mouse.reset();
        assert!(mouse.tracker.previous_angles.is_empty());
    }

    #[test]
    fn identity_orientation_has_no_mouse_angles() {
        assert_eq!(euler_yaw_pitch([1.0, 0.0, 0.0, 0.0]), [0.0, 0.0]);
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
        assert!((delta[0] - 0.03).abs() < 1e-5, "yaw {delta:?}");
        assert!((delta[1] - 0.015).abs() < 1e-5, "pitch {delta:?}");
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
        // Convert the raw gyro delta to degrees before applying the original
        // sensitivity. Both axes saturate with these deliberately large test
        // values.
        assert!((controller.state.sticks[0][0] - 0.5).abs() < 1e-6);
        assert!((controller.state.sticks[0][1] - 0.5).abs() < 1e-6);
        assert_eq!(controller.state.sticks[1][0], 1.0);
        assert_eq!(controller.state.sticks[1][1], 1.0);

        // Repeated polling with the same report timestamp and same physical
        // stick reuses the cached output instead of re-applying/dropping gyro.
        let before = controller.state.sticks;
        controller.state.sticks[1] = [0.5, 0.5];
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            GyroStickOptions::default(),
        );
        assert_eq!(controller.state.sticks, before);

        // A changed physical stick with the same report timestamp recomputes
        // the reduction without adding another gyro delta.
        controller.state.sticks[1] = [0.75, 0.75];
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            false,
            GyroStickOptions::default(),
        );
        let expected = ((0.75_f32 * 2.0 - 1.0) / 1.5) * 0.5 + 0.5;
        assert!((controller.state.sticks[1][0] - expected).abs() < 1e-4);
        assert!((controller.state.sticks[1][1] - expected).abs() < 1e-4);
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
        // Raw gyro is radians/second here but original BetterJoy sensitivity
        // is applied to degrees/second: 0.0075 rad * 180/pi * 3.3.
        assert_eq!(controller.state.sticks[1], [1.0, 1.0]);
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
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            true,
            options,
        );
        controller.state.motion_timestamp_us = 10_000;
        controller.state.orientation = [0.9996875, 0.0, 0.0, 0.0249974];
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Right,
            true,
            options,
        );
        let expected = 0.5 + (0.05_f32 * 3.3) / 2.0;
        assert!((controller.state.sticks[1][0] - expected).abs() < 1e-3);
    }

    #[test]
    fn gyro_stick_can_target_left_stick_and_uses_filtered_pose() {
        let mut controller = controller(0, true, 5_000, 0.0);
        controller.state.sticks = [[0.5, 0.5], [0.5, 0.5]];
        let mut stick = GyroStick::default();
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Left,
            true,
            GyroStickOptions::default(),
        );
        controller.state.motion_timestamp_us = 10_000;
        controller.state.orientation = {
            let half_yaw = 0.1_f32 * 0.5;
            [half_yaw.cos(), 0.0, 0.0, half_yaw.sin()]
        };
        stick.apply(
            std::slice::from_mut(&mut controller),
            StickTarget::Left,
            true,
            GyroStickOptions::default(),
        );
        assert_eq!(controller.state.sticks[1], [0.5, 0.5]);
        // yaw delta 0.1 rad * 40 = +4.0 saturates; pitch stays central.
        assert_eq!(controller.state.sticks[0][0], 1.0);
        assert!((controller.state.sticks[0][1] - 0.5).abs() < 1e-6);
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
