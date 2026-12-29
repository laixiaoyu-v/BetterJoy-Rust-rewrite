//! Xbox 360 virtual controller output through the ViGEmBus driver.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

use crate::controller::{ControllerInfo, ControllerState};

const RETRY_INTERVAL: Duration = Duration::from_secs(5);

trait VirtualPadTarget {
    fn update(&mut self, report: &XGamepad) -> Result<(), vigem_client::Error>;

    /// Latest force-feedback amplitude (0..=255) published by the virtual
    /// pad's notification callback, if any has not been drained yet.
    fn take_rumble(&mut self) -> Option<u8> {
        None
    }
}

trait VirtualPadBackend {
    type Pad: VirtualPadTarget;

    fn attach(&mut self, slot: u8) -> Result<Self::Pad, vigem_client::Error>;
}

/// Latest rumble amplitude shared between the ViGEm notification thread and
/// the main loop. Only the newest value is kept so game-driven updates cannot
/// back up while the main loop is busy.
#[derive(Default)]
struct RumbleMailbox {
    latest: Mutex<Option<u8>>,
}

impl RumbleMailbox {
    fn publish(&self, large_motor: u8, small_motor: u8) {
        // Match the original BetterJoy mapping: one HD-rumble amplitude from
        // the stronger of the Xbox 360's two force-feedback motors.
        let amplitude = large_motor.max(small_motor);
        *self
            .latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(amplitude);
    }

    fn take(&self) -> Option<u8> {
        self.latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

/// Joins the ViGEm notification thread when the pad is dropped. The pad's
/// `target` field is declared before this guard, so the target is unplugged
/// first, which aborts the pending notification and lets the thread exit.
struct NotificationThread(Option<JoinHandle<()>>);

impl Drop for NotificationThread {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = handle.join();
        }
    }
}

struct VigemPad {
    target: Xbox360Wired<Client>,
    feedback: Arc<RumbleMailbox>,
    _notification: Option<NotificationThread>,
}

impl VirtualPadTarget for VigemPad {
    fn update(&mut self, report: &XGamepad) -> Result<(), vigem_client::Error> {
        self.target.update(report)
    }

    fn take_rumble(&mut self) -> Option<u8> {
        self.feedback.take()
    }
}

struct VigemBackend;

impl VirtualPadBackend for VigemBackend {
    type Pad = VigemPad;

    fn attach(&mut self, _slot: u8) -> Result<VigemPad, vigem_client::Error> {
        let client = Client::connect()?;
        let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
        target.plugin()?;
        // Dropping `target` on failure unplugs it again (Xbox360Wired's Drop).
        target.wait_ready()?;
        let feedback = Arc::new(RumbleMailbox::default());
        let notification = match target.request_notification() {
            Ok(request) => {
                let feedback = Arc::clone(&feedback);
                let handle = request.spawn_thread(move |_, event| {
                    feedback.publish(event.large_motor, event.small_motor);
                });
                Some(NotificationThread(Some(handle)))
            }
            // Input still works without force-feedback notifications; the
            // pad simply stays silent instead of failing to attach.
            Err(_) => None,
        };
        Ok(VigemPad {
            target,
            feedback,
            _notification: notification,
        })
    }
}

struct VirtualPad<P> {
    slot: u8,
    target: P,
    last_report: Option<XGamepad>,
    submitted_at: Option<Instant>,
    /// Set while updates fail with `TargetNotReady`; a target that stays not
    /// ready beyond `RETRY_INTERVAL` is assumed stale and rebuilt.
    not_ready_since: Option<Instant>,
}

/// Mirrors each connected physical controller to a virtual Xbox 360 pad.
pub struct XboxOutput {
    engine: OutputEngine<VigemBackend>,
}

impl Default for XboxOutput {
    fn default() -> Self {
        Self {
            engine: OutputEngine::new(VigemBackend),
        }
    }
}

impl XboxOutput {
    /// Successful, changed reports in the most recent update only.
    pub fn submissions(&self) -> impl Iterator<Item = (u8, Instant)> + '_ {
        self.engine
            .pads
            .iter()
            .filter_map(|pad| Some((pad.slot, pad.submitted_at?)))
    }
    pub fn update(&mut self, controllers: &[ControllerInfo]) -> Vec<String> {
        self.engine.update_at(controllers, Instant::now())
    }

    /// Select whether the virtual pad swaps A/B and X/Y (original `SwapAB`/`SwapXY`).
    pub fn set_button_swaps(&mut self, swap_ab: bool, swap_xy: bool) {
        self.engine.swap_ab = swap_ab;
        self.engine.swap_xy = swap_xy;
    }

    /// Drain force-feedback amplitude updates (`slot`, 0..=255) received from
    /// the virtual pads since the previous call. The main loop forwards these
    /// to the matching physical controller's rumble output queue.
    pub fn take_rumble(&mut self) -> Vec<(u8, u8)> {
        self.engine.take_rumble()
    }
}

struct OutputEngine<B: VirtualPadBackend> {
    backend: B,
    pads: Vec<VirtualPad<B::Pad>>,
    retry_after: Option<Instant>,
    pending_rumble: Vec<(u8, u8)>,
    swap_ab: bool,
    swap_xy: bool,
}

impl<B: VirtualPadBackend> OutputEngine<B> {
    fn new(backend: B) -> Self {
        Self {
            backend,
            pads: Vec::new(),
            retry_after: None,
            pending_rumble: Vec::new(),
            swap_ab: false,
            swap_xy: false,
        }
    }

    fn take_rumble(&mut self) -> Vec<(u8, u8)> {
        std::mem::take(&mut self.pending_rumble)
    }

    fn update_at(&mut self, controllers: &[ControllerInfo], now: Instant) -> Vec<String> {
        let mut messages = Vec::new();
        // Dropping a virtual pad unplugs its target. Do this before attaching,
        // so a disconnected controller's pad is removed and a reused slot gets
        // a fresh target.
        self.pads.retain(|pad| {
            let keep = controllers
                .iter()
                .any(|controller| controller.slot == pad.slot && controller.state.connected);
            if !keep {
                messages.push(format!("已移除控制器 {} 的虚拟 Xbox 360 手柄。", pad.slot));
            }
            keep
        });
        for pad in &mut self.pads {
            pad.submitted_at = None;
        }

        let mut failed_slots = Vec::new();
        for controller in controllers.iter().filter(|pad| pad.state.connected) {
            let slot = controller.slot;
            if self.pads.iter().all(|pad| pad.slot != slot) {
                if self.retry_after.is_some_and(|deadline| now < deadline) {
                    continue;
                }
                match self.backend.attach(slot) {
                    Ok(target) => {
                        self.pads.push(VirtualPad {
                            slot,
                            target,
                            last_report: None,
                            submitted_at: None,
                            not_ready_since: None,
                        });
                        self.retry_after = None;
                        messages.push(format!("已为控制器 {} 创建虚拟 Xbox 360 手柄。", slot));
                    }
                    Err(error) => {
                        self.retry_after = Some(now + RETRY_INTERVAL);
                        messages.push(format!("ViGEm 虚拟手柄连接失败：{error:?}"));
                        // Continue so pads that already exist in other slots are
                        // still updated; retry_after throttles further attaches.
                        continue;
                    }
                }
            }

            let Some(pad) = self.pads.iter_mut().find(|pad| pad.slot == slot) else {
                continue;
            };
            let report = map_to_xbox_with_swaps(&controller.state, self.swap_ab, self.swap_xy);
            if pad.last_report == Some(report) {
                continue;
            }
            match pad.target.update(&report) {
                Ok(()) => {
                    pad.submitted_at = Some(Instant::now());
                    pad.last_report = Some(report);
                    pad.not_ready_since = None;
                }
                Err(error @ vigem_client::Error::TargetNotReady) => {
                    // Usually transient: keep the target and retry the same
                    // report next tick, logging only on the first failure of
                    // the streak. ViGEm also reports a vanished target as
                    // TargetNotReady, so give up and rebuild after a deadline.
                    let first_failure = pad.not_ready_since.is_none();
                    let since = *pad.not_ready_since.get_or_insert(now);
                    if now.saturating_duration_since(since) >= RETRY_INTERVAL {
                        messages.push(format!(
                            "虚拟 Xbox 360 手柄 {slot} 持续未就绪，将重建：{error:?}"
                        ));
                        failed_slots.push(slot);
                    } else if first_failure {
                        messages.push(format!(
                            "虚拟 Xbox 360 手柄 {slot} 尚未就绪，将重试更新：{error:?}"
                        ));
                    }
                }
                Err(error) => {
                    // The target handle is no longer usable (for example after
                    // the ViGEm bus restarted). Drop the pad so it is recreated
                    // once the retry backoff expires.
                    messages.push(format!(
                        "虚拟 Xbox 360 手柄 {slot} 更新失败，将重建：{error:?}"
                    ));
                    failed_slots.push(slot);
                }
            }
        }

        if !failed_slots.is_empty() {
            self.pads.retain(|pad| !failed_slots.contains(&pad.slot));
            self.retry_after = Some(now + RETRY_INTERVAL);
        }
        // Collect force-feedback after removals so rumble from a pad that
        // just disconnected or failed is discarded with its target.
        for pad in &mut self.pads {
            if let Some(amplitude) = pad.target.take_rumble() {
                self.pending_rumble.push((pad.slot, amplitude));
            }
        }
        messages
    }
}

/// Final-output deadzone compensation ignores inputs below this normalized
/// radius so stationary gyro noise cannot be pushed across a game deadzone.
pub const OUTPUT_DEADZONE_ENGAGE: f32 = 0.01;

/// Apply optional radial deadzone compensation to final virtual-pad sticks.
///
/// `deadzones` holds the configured game deadzone radius for the left and right
/// stick (`0` disables compensation). The transform runs after physical-stick
/// deadzone handling and gyro addition, on the signed `[-1, 1]` stick vector:
/// magnitudes in `(OUTPUT_DEADZONE_ENGAGE, 1)` are mapped to
/// `d + (1 - d) * magnitude` without changing direction, so a game subtracting
/// `d` recovers the original magnitude. Magnitudes at or beyond full travel are
/// left untouched, preserving the existing square-corner range.
pub fn apply_output_deadzone(sticks: &mut [[f32; 2]; 2], deadzones: [f32; 2]) {
    for (stick, deadzone) in sticks.iter_mut().zip(deadzones) {
        if !deadzone.is_finite() || deadzone <= 0.0 {
            continue;
        }
        let deadzone = deadzone.min(0.8);
        let x = stick[0] * 2.0 - 1.0;
        let y = stick[1] * 2.0 - 1.0;
        let magnitude = x.hypot(y);
        if !magnitude.is_finite() || magnitude <= OUTPUT_DEADZONE_ENGAGE {
            *stick = [0.5, 0.5];
            continue;
        }
        if magnitude >= 1.0 {
            continue;
        }
        let scale = (deadzone + (1.0 - deadzone) * magnitude) / magnitude;
        *stick = [((x * scale) + 1.0) * 0.5, ((y * scale) + 1.0) * 0.5];
    }
}

/// Map the normalized Pro Controller state to an Xbox 360 pad.
pub fn map_to_xbox(state: &ControllerState) -> XGamepad {
    map_to_xbox_with_swaps(state, false, false)
}

/// Map the normalized Pro Controller state to an Xbox 360 pad, optionally
/// swapping A/B (`swap_ab`) and X/Y (`swap_xy`) as the original `SwapAB` and
/// `SwapXY` settings do.
pub fn map_to_xbox_with_swaps(state: &ControllerState, swap_ab: bool, swap_xy: bool) -> XGamepad {
    let pressed = |index: u8| state.buttons & (1 << index) != 0;
    let mut bits = 0u16;
    let mut set = |index: u8, flag: u16| {
        if pressed(index) {
            bits |= flag;
        }
    };
    set(3, XButtons::UP);
    set(0, XButtons::DOWN);
    set(2, XButtons::LEFT);
    set(1, XButtons::RIGHT);
    set(8, XButtons::START);
    set(6, XButtons::BACK);
    set(10, XButtons::LTHUMB);
    set(17, XButtons::RTHUMB);
    set(11, XButtons::LB);
    set(18, XButtons::RB);
    set(7, XButtons::GUIDE);
    // Match the original C# `output.a = buttons[!swapAB ? B : A]` mapping.
    // With swaps disabled, physical Switch buttons map by Xbox face-button
    // position; enabling a swap makes the printed button labels match instead.
    set(if swap_ab { 14 } else { 13 }, XButtons::A);
    set(if swap_ab { 13 } else { 14 }, XButtons::B);
    set(if swap_xy { 16 } else { 15 }, XButtons::X);
    set(if swap_xy { 15 } else { 16 }, XButtons::Y);

    XGamepad {
        buttons: XButtons::from(bits),
        left_trigger: if pressed(12) { u8::MAX } else { 0 },
        right_trigger: if pressed(19) { u8::MAX } else { 0 },
        thumb_lx: signed_axis_to_i16(stick_signed(state.sticks[0][0])),
        thumb_ly: signed_axis_to_i16(stick_signed(state.sticks[0][1])),
        thumb_rx: signed_axis_to_i16(stick_signed(state.sticks[1][0])),
        thumb_ry: signed_axis_to_i16(stick_signed(state.sticks[1][1])),
    }
}

fn stick_signed(value: f32) -> f32 {
    value.clamp(0.0, 1.0) * 2.0 - 1.0
}

fn signed_axis_to_i16(value: f32) -> i16 {
    (value.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_deadzone_compensation_is_radial_and_disabled_at_zero() {
        let original = [[0.525, 0.5], [1.0, 1.0]];
        let mut disabled = original;
        apply_output_deadzone(&mut disabled, [0.0, 0.0]);
        assert_eq!(disabled, original);

        let mut sticks = [[0.5, 0.5], [0.525, 0.5]];
        apply_output_deadzone(&mut sticks, [0.0, 0.2]);
        assert_eq!(sticks[0], [0.5, 0.5]);
        assert!((sticks[1][0] - 0.62).abs() < 1e-6);
        assert!((sticks[1][1] - 0.5).abs() < 1e-6);

        // 0.24 raw output minus a 0.20 game deadzone rescales to 0.05.
        let effective = (sticks[1][0] * 2.0 - 1.0 - 0.2) / 0.8;
        assert!((effective - 0.05).abs() < 1e-6);
    }

    #[test]
    fn output_deadzone_preserves_direction_full_range_and_center_gate() {
        let mut sticks = [[0.65, 0.7], [1.0, 1.0]];
        // Signed vector [0.3, 0.4] has magnitude 0.5 and maps to 0.6.
        apply_output_deadzone(&mut sticks, [0.2, 0.2]);
        assert!((sticks[0][0] - 0.68).abs() < 1e-6);
        assert!((sticks[0][1] - 0.74).abs() < 1e-6);
        assert_eq!(sticks[1], [1.0, 1.0]);

        let mut center_noise = [[0.503, 0.503], [0.497, 0.497]];
        apply_output_deadzone(&mut center_noise, [0.2, 0.2]);
        assert_eq!(center_noise, [[0.5, 0.5], [0.5, 0.5]]);
    }

    #[test]
    fn maps_pro_buttons_triggers_and_centered_sticks_like_original_defaults() {
        let state = ControllerState {
            buttons: (1 << 3) | (1 << 14) | (1 << 18) | (1 << 12),
            sticks: [[0.5, 0.5]; 2],
            ..ControllerState::default()
        };
        let mapped = map_to_xbox(&state);
        assert_eq!(
            mapped.buttons.raw,
            XButtons::UP | XButtons::B | XButtons::RB
        );
        assert_eq!(mapped.left_trigger, 255);
        assert_eq!(mapped.thumb_lx, 0);
        assert_eq!(mapped.thumb_ly, 0);
        assert_eq!(mapped.thumb_rx, 0);
        assert_eq!(mapped.thumb_ry, 0);
    }

    #[test]
    fn maps_a_and_b_independently_without_cross_triggering() {
        let mut state = ControllerState {
            buttons: 1 << 14, // Switch A
            ..ControllerState::default()
        };
        let a = map_to_xbox(&state);
        // Original defaults map Switch A's right-side position to Xbox B.
        assert_eq!(a.buttons.raw & XButtons::A, 0);
        assert_eq!(a.buttons.raw & XButtons::B, XButtons::B);

        state.buttons = 1 << 13; // Switch B
        let b = map_to_xbox(&state);
        assert_eq!(b.buttons.raw & XButtons::A, XButtons::A);
        assert_eq!(b.buttons.raw & XButtons::B, 0);
    }

    #[test]
    fn swapping_ab_still_emits_exactly_one_face_button() {
        let state = ControllerState {
            buttons: 1 << 14, // Switch A becomes Xbox A when swapping is on
            ..ControllerState::default()
        };
        let mapped = map_to_xbox_with_swaps(&state, true, false);
        assert_eq!(
            mapped.buttons.raw & (XButtons::A | XButtons::B),
            XButtons::A
        );
    }

    #[test]
    fn face_button_swap_flags_match_original_label_mapping() {
        let state = ControllerState {
            buttons: (1 << 14) | (1 << 16), // Switch A + X
            ..ControllerState::default()
        };
        let defaults = map_to_xbox_with_swaps(&state, false, false);
        assert_eq!(
            defaults.buttons.raw & (XButtons::A | XButtons::B),
            XButtons::B
        );
        assert_eq!(
            defaults.buttons.raw & (XButtons::X | XButtons::Y),
            XButtons::Y
        );

        let swapped = map_to_xbox_with_swaps(&state, true, true);
        assert_eq!(
            swapped.buttons.raw & (XButtons::A | XButtons::B),
            XButtons::A
        );
        assert_eq!(
            swapped.buttons.raw & (XButtons::X | XButtons::Y),
            XButtons::X
        );
    }

    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    #[derive(Default)]
    struct FakeState {
        attached: Vec<u8>,
        dropped: Vec<u8>,
        update_attempts: Vec<(u8, XGamepad)>,
        rumble_events: VecDeque<(u8, u8)>,
        attach_results: VecDeque<Result<(), vigem_client::Error>>,
        update_results: VecDeque<Result<(), vigem_client::Error>>,
    }

    struct FakeBackend {
        state: Rc<RefCell<FakeState>>,
    }

    struct FakePad {
        slot: u8,
        state: Rc<RefCell<FakeState>>,
    }

    impl Drop for FakePad {
        fn drop(&mut self) {
            self.state.borrow_mut().dropped.push(self.slot);
        }
    }

    impl VirtualPadTarget for FakePad {
        fn update(&mut self, report: &XGamepad) -> Result<(), vigem_client::Error> {
            let mut state = self.state.borrow_mut();
            state.update_attempts.push((self.slot, *report));
            state.update_results.pop_front().unwrap_or(Ok(()))
        }

        fn take_rumble(&mut self) -> Option<u8> {
            let mut state = self.state.borrow_mut();
            let index = state
                .rumble_events
                .iter()
                .position(|&(slot, _)| slot == self.slot)?;
            state
                .rumble_events
                .remove(index)
                .map(|(_, amplitude)| amplitude)
        }
    }

    impl VirtualPadBackend for FakeBackend {
        type Pad = FakePad;

        fn attach(&mut self, slot: u8) -> Result<FakePad, vigem_client::Error> {
            let result = self
                .state
                .borrow_mut()
                .attach_results
                .pop_front()
                .unwrap_or(Ok(()));
            result?;
            self.state.borrow_mut().attached.push(slot);
            Ok(FakePad {
                slot,
                state: Rc::clone(&self.state),
            })
        }
    }

    fn controller(slot: u8, connected: bool) -> ControllerInfo {
        ControllerInfo {
            slot,
            mac: [0; 6],
            state: ControllerState {
                connected,
                ..ControllerState::default()
            },
        }
    }

    fn pressed_a(mut controller: ControllerInfo) -> ControllerInfo {
        controller.state.buttons = 1 << 14;
        controller
    }

    fn engine() -> (OutputEngine<FakeBackend>, Rc<RefCell<FakeState>>) {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let engine = OutputEngine::new(FakeBackend {
            state: Rc::clone(&state),
        });
        (engine, state)
    }

    #[test]
    fn removes_pad_on_disconnect_and_creates_fresh_pad_on_reconnect() {
        let (mut output, state) = engine();
        let now = Instant::now();

        let created = output.update_at(&[controller(0, true)], now);
        assert!(created.iter().any(|message| message.contains("创建")));
        assert_eq!(state.borrow().attached, vec![0]);
        assert_eq!(state.borrow().update_attempts.len(), 1);

        // Physical controller disappears (poll removed it before this update).
        let removed = output.update_at(&[controller(0, false)], now + Duration::from_millis(10));
        assert!(removed.iter().any(|message| message.contains("移除")));
        assert_eq!(state.borrow().dropped, vec![0]);
        assert!(output.pads.is_empty());

        // Reconnect in the same slot creates a new virtual device.
        let recreated = output.update_at(&[controller(0, true)], now + Duration::from_millis(20));
        assert!(recreated.iter().any(|message| message.contains("创建")));
        assert_eq!(state.borrow().attached, vec![0, 0]);
        assert_eq!(state.borrow().update_attempts.len(), 2);
    }

    #[test]
    fn disconnect_only_removes_the_pad_of_the_missing_slot() {
        let (mut output, state) = engine();
        let now = Instant::now();
        output.update_at(&[controller(0, true), controller(1, true)], now);
        assert_eq!(state.borrow().attached, vec![0, 1]);

        // Slot 0 disconnects; slot 1 stays connected and keeps its target.
        let messages = output.update_at(&[controller(1, true)], now + Duration::from_millis(10));
        assert!(messages.iter().any(|message| message.contains("控制器 0")));
        assert_eq!(state.borrow().dropped, vec![0]);
        assert_eq!(output.pads.len(), 1);
        assert_eq!(output.pads[0].slot, 1);
    }

    #[test]
    fn attach_failure_backs_off_without_blocking_updates_to_existing_pads() {
        let (mut output, state) = engine();
        let now = Instant::now();
        state.borrow_mut().attach_results.push_back(Ok(()));
        state
            .borrow_mut()
            .attach_results
            .push_back(Err(vigem_client::Error::BusNotFound));

        let messages = output.update_at(&[controller(0, true), controller(1, true)], now);
        assert_eq!(state.borrow().attached, vec![0]);
        assert!(messages
            .iter()
            .any(|message| message.contains("ViGEm 虚拟手柄连接失败")));

        // During backoff slot 1 is not retried, but slot 0 still receives input.
        let messages = output.update_at(
            &[pressed_a(controller(0, true)), controller(1, true)],
            now + Duration::from_secs(1),
        );
        assert!(messages.is_empty());
        assert_eq!(state.borrow().attached, vec![0]);
        assert_eq!(state.borrow().update_attempts.len(), 2);
        assert_eq!(state.borrow().update_attempts[1].0, 0);

        // Once the deadline passes, slot 1 attaches successfully.
        let messages = output.update_at(
            &[controller(0, true), controller(1, true)],
            now + Duration::from_secs(6),
        );
        assert!(messages
            .iter()
            .any(|message| message.contains("控制器 1 创建")));
        assert_eq!(state.borrow().attached, vec![0, 1]);
        assert!(output.retry_after.is_none());
    }

    #[test]
    fn recreates_pad_after_non_transient_update_failure_with_backoff() {
        let (mut output, state) = engine();
        let now = Instant::now();
        output.update_at(&[controller(0, true)], now);
        assert_eq!(state.borrow().attached, vec![0]);

        // Simulate a handle that broke (e.g. ViGEmBus restarted).
        state
            .borrow_mut()
            .update_results
            .push_back(Err(vigem_client::Error::WinError(1167)));

        let messages = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(1),
        );
        assert!(messages.iter().any(|message| message.contains("将重建")));
        assert_eq!(state.borrow().dropped, vec![0]);
        assert!(output.pads.is_empty());
        assert_eq!(state.borrow().update_attempts.len(), 2);

        // Backoff holds off reattach for a while.
        let messages = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(2),
        );
        assert!(messages.is_empty());
        assert_eq!(state.borrow().attached, vec![0]);
        assert_eq!(state.borrow().update_attempts.len(), 2);

        // After the backoff, a fresh virtual pad is attached and updated.
        let messages = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(7),
        );
        assert!(messages.iter().any(|message| message.contains("创建")));
        assert_eq!(state.borrow().attached, vec![0, 0]);
        assert_eq!(state.borrow().update_attempts.len(), 3);
        assert!(output.retry_after.is_none());
    }

    #[test]
    fn target_not_ready_keeps_pad_retries_same_report_and_logs_once() {
        let (mut output, state) = engine();
        let now = Instant::now();
        output.update_at(&[controller(0, true)], now);
        state.borrow_mut().update_results.extend([
            Err(vigem_client::Error::TargetNotReady),
            Err(vigem_client::Error::TargetNotReady),
            Ok(()),
        ]);

        let first = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_millis(1),
        );
        assert_eq!(first.len(), 1);
        assert!(first[0].contains("尚未就绪"));
        assert!(state.borrow().dropped.is_empty());
        assert_eq!(state.borrow().update_attempts.len(), 2);

        // Second consecutive failure retries the same report without another log.
        let second = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_millis(2),
        );
        assert!(second.is_empty());
        assert_eq!(state.borrow().update_attempts.len(), 3);

        // Third attempt succeeds on the original target.
        assert!(output.pads[0].submitted_at.is_none());
        let third = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_millis(3),
        );
        assert!(third.is_empty());
        assert_eq!(state.borrow().update_attempts.len(), 4);
        assert_eq!(state.borrow().attached, vec![0]);
        assert!(state.borrow().dropped.is_empty());

        // The retried report is now recorded, so an unchanged state sends nothing.
        assert!(output.pads[0].submitted_at.is_some());
        output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_millis(4),
        );
        assert!(output.pads[0].submitted_at.is_none());
        assert_eq!(state.borrow().update_attempts.len(), 4);
    }

    #[test]
    fn target_not_ready_past_deadline_rebuilds_pad_after_backoff() {
        let (mut output, state) = engine();
        let now = Instant::now();
        output.update_at(&[controller(0, true)], now);
        state.borrow_mut().update_results.extend([
            Err(vigem_client::Error::TargetNotReady),
            Err(vigem_client::Error::TargetNotReady),
            Err(vigem_client::Error::TargetNotReady),
        ]);

        let first = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(1),
        );
        assert_eq!(first.len(), 1);
        assert!(state.borrow().dropped.is_empty());

        // Still within the deadline: retry without dropping the target.
        let second = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(2),
        );
        assert!(second.is_empty());
        assert!(state.borrow().dropped.is_empty());
        assert_eq!(state.borrow().attached, vec![0]);

        // Deadline reached: the stale target is dropped and reattach is backed off.
        let expired = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(6),
        );
        assert_eq!(expired.len(), 1);
        assert!(expired[0].contains("持续未就绪"));
        assert_eq!(state.borrow().dropped, vec![0]);
        assert!(output.pads.is_empty());
        assert!(output.retry_after.is_some());

        let during_backoff = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(7),
        );
        assert!(during_backoff.is_empty());
        assert_eq!(state.borrow().attached, vec![0]);

        let rebuilt = output.update_at(
            &[pressed_a(controller(0, true))],
            now + Duration::from_secs(12),
        );
        assert!(rebuilt.iter().any(|message| message.contains("创建")));
        assert_eq!(state.borrow().attached, vec![0, 0]);
        assert!(output.retry_after.is_none());
    }

    #[test]
    fn rumble_mailbox_publishes_latest_motor_amplitude() {
        let mailbox = RumbleMailbox::default();
        assert_eq!(mailbox.take(), None);

        mailbox.publish(32, 200);
        mailbox.publish(180, 10);
        assert_eq!(mailbox.take(), Some(180));
        assert_eq!(mailbox.take(), None);

        // A zero-motor stop notification must still be delivered.
        mailbox.publish(0, 0);
        assert_eq!(mailbox.take(), Some(0));
    }

    #[test]
    fn drains_rumble_from_connected_pads_and_discards_it_for_removed_pads() {
        let (mut output, state) = engine();
        let now = Instant::now();
        output.update_at(&[controller(0, true), controller(1, true)], now);

        state.borrow_mut().rumble_events.extend([(0, 192), (1, 0)]);
        output.update_at(
            &[controller(0, true), controller(1, true)],
            now + Duration::from_millis(1),
        );
        assert_eq!(output.take_rumble(), vec![(0, 192), (1, 0)]);
        assert!(output.take_rumble().is_empty());

        // Rumble still pending on a pad that disconnects is discarded, while
        // another connected pad's rumble is delivered normally.
        state.borrow_mut().rumble_events.extend([(0, 255), (1, 77)]);
        output.update_at(&[controller(1, true)], now + Duration::from_millis(2));
        assert_eq!(output.take_rumble(), vec![(1, 77)]);
        assert!(output.take_rumble().is_empty());
    }
}
