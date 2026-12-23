//! Pure Rust state machine for Switch Pro special-button mappings.
//!
//! Two independent sources are tracked, in this order: Capture and Home (see
//! [`Source`]). Each source has a [`Mapping`]:
//!
//! - [`Mapping::Disabled`] never produces output.
//! - [`Mapping::Key`] and [`Mapping::Mouse`] produce a single
//!   [`Action::Click`] on the press edge.
//! - [`Mapping::TargetButton`] holds the target bit for as long as the source
//!   is pressed. The target index is the bit
//!   index in the caller's 32-bit controller button mask (the
//!   `ControllerState::buttons` representation); the caller can OR
//!   [`Keymap::target_button_mask`] into that mask or apply the emitted
//!   [`Event::TargetButton`] transitions. Indices at or above
//!   [`TARGET_BUTTON_BITS`] are ignored.
//!
//! A mapping change releases whatever target button the changed source still
//! holds. The new mapping is only acted on at a press edge observed from a
//! released state, so a button that stays pressed across a mapping change
//! does not press the new mapping or click it.
//! [`Keymap::disconnect`] applies the same rule to every source and resets the
//! state machine to a fresh state so no key or target button can stick.
//!
//! When several sources map to the same target button, the state is
//! aggregated: only one `true` transition is emitted when the first holder
//! activates, and only one `false` when the last holder releases. This module
//! performs no OS I/O, configuration or GUI work; it only reports events for
//! the caller to apply.

/// Number of special button sources.
pub const SOURCE_COUNT: usize = 2;

/// Number of bits in the target button mask (`ControllerState::buttons` is a
/// `u32`). Valid [`Mapping::TargetButton`] indices are `0..TARGET_BUTTON_BITS`.
pub const TARGET_BUTTON_BITS: usize = 32;

/// Source index order used by [`Keymap::update`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Source {
    Capture = 0,
    Home = 1,
}

impl Source {
    /// All sources in the array order expected by [`Keymap::update`].
    pub const ALL: [Self; SOURCE_COUNT] = [Self::Capture, Self::Home];

    /// Index of this source in the arrays passed to [`Keymap::update`].
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Pro sources emit a single [`Action::Click`] for `Key`/`Mouse`
    /// mappings. `TargetButton` mappings are held while pressed.
    pub const fn is_tap(self) -> bool {
        true
    }
}

/// Action carried by a [`Event::Key`] or [`Event::Mouse`] event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Complete press-and-release tap, emitted once on a press edge for
    /// Capture/Home mapped to `Key` or `Mouse`.
    Click,
    /// Key/mouse button went down on a press edge (hold mappings only).
    Down,
    /// Key/mouse button came back up on a release edge, mapping change or
    /// disconnect (hold mappings only).
    Up,
}

/// Mapping configured for one special button source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mapping {
    /// No output for this source.
    #[default]
    Disabled,
    /// Keyboard key identified by the caller's virtual-key code.
    Key(u16),
    /// Mouse button identified by the caller's button id.
    Mouse(u16),
    /// Controller button bit index (`0..TARGET_BUTTON_BITS`) to hold while the
    /// source is pressed.
    TargetButton(u8),
}

/// Output produced by [`Keymap::update`] and [`Keymap::disconnect`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    /// Key action. `code` is the [`Mapping::Key`] value.
    Key { code: u16, action: Action },
    /// Mouse action. `button` is the [`Mapping::Mouse`] value.
    Mouse { button: u16, action: Action },
    /// Aggregate target button state changed. `index` is the bit index to set
    /// (`pressed == true`) or clear (`pressed == false`) in the controller's
    /// button mask.
    TargetButton { index: u8, pressed: bool },
}

/// Key or mouse input currently held by a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeldInput {
    Key(u16),
    Mouse(u16),
}

impl HeldInput {
    fn event(self, action: Action) -> Event {
        match self {
            Self::Key(code) => Event::Key { code, action },
            Self::Mouse(button) => Event::Mouse { button, action },
        }
    }
}

/// Whether `index` addresses a bit in a 32-bit controller button mask.
fn valid_target(index: u8) -> bool {
    usize::from(index) < TARGET_BUTTON_BITS
}

/// Special-button mapping state machine for one controller.
///
/// Feed every controller sample to [`Keymap::update`] and apply the returned
/// events in order. Call [`Keymap::disconnect`] when the controller goes away
/// and apply the returned release events before dropping the state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    /// Input level seen in the previous `update`, per source.
    pressed: [bool; SOURCE_COUNT],
    /// Mapping in effect for each source.
    mappings: [Mapping; SOURCE_COUNT],
    /// Key/mouse input currently held down by each source, if any.
    held_inputs: [Option<HeldInput>; SOURCE_COUNT],
    /// Target bit currently held by each source, if any.
    held_targets: [Option<u8>; SOURCE_COUNT],
    /// Aggregate target button state already reported to the caller.
    target_state: [bool; TARGET_BUTTON_BITS],
}

impl Keymap {
    /// Create a fresh state machine with all inputs released and all mappings
    /// disabled.
    pub const fn new() -> Self {
        Self {
            pressed: [false; SOURCE_COUNT],
            mappings: [Mapping::Disabled; SOURCE_COUNT],
            held_inputs: [None; SOURCE_COUNT],
            held_targets: [None; SOURCE_COUNT],
            target_state: [false; TARGET_BUTTON_BITS],
        }
    }

    /// Advance the state machine by one controller sample.
    ///
    /// `pressed` and `mappings` are indexed by [`Source::index`]:
    /// `[Capture, Home]`, matching [`Source::ALL`]. `true` in `pressed` means the source is currently
    /// held. If `mappings` differs from the mappings seen by the previous
    /// call, the changed sources release any held key/mouse button and target
    /// button before the new mappings are stored; the new mapping is only
    /// acted on at a press edge observed from a released state.
    ///
    /// Returned events are ordered deterministically: mapping-change releases
    /// come first, then press/release events in source order, then aggregate
    /// target button transitions in ascending bit-index order.
    #[must_use = "the returned events must be applied by the caller"]
    pub fn update(
        &mut self,
        pressed: [bool; SOURCE_COUNT],
        mappings: [Mapping; SOURCE_COUNT],
    ) -> Vec<Event> {
        let mut events = Vec::new();

        // Mapping changes release any input/target still held by that source.
        for (index, mapping) in mappings.into_iter().enumerate() {
            if self.mappings[index] == mapping {
                continue;
            }
            self.release_source(index, &mut events);
            self.mappings[index] = mapping;
        }

        // Process edges against the current mappings.
        for index in 0..SOURCE_COUNT {
            let was_pressed = self.pressed[index];
            let is_pressed = pressed[index];
            self.pressed[index] = is_pressed;
            match (was_pressed, is_pressed) {
                (false, true) => self.press_source(index, &mut events),
                (true, false) => self.release_source(index, &mut events),
                _ => {}
            }
        }

        // Publish changes of the aggregate target button state.
        self.emit_target_transitions(&mut events);
        events
    }

    /// Release every held key/mouse button and target button, for example
    /// when the controller disconnects.
    ///
    /// The returned events include an `Up` for each input that was held and a
    /// `TargetButton { pressed: false }` for each target still held. The state
    /// machine is reset to the same state as [`Keymap::new`], including
    /// disabled mappings, so the next pressed sample is treated as a fresh
    /// press edge. Calling this more than once without new input in between
    /// emits no further events.
    #[must_use = "the returned release events must be applied by the caller"]
    pub fn disconnect(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        for index in 0..SOURCE_COUNT {
            self.release_source(index, &mut events);
            self.pressed[index] = false;
            self.mappings[index] = Mapping::Disabled;
        }
        self.emit_target_transitions(&mut events);
        events
    }

    /// Target buttons currently held by this state machine as a bitmask.
    ///
    /// This is the aggregate state reported by [`Event::TargetButton`] and
    /// can be ORed directly into the caller's `ControllerState::buttons`
    /// mask. Out-of-range target indices never set a bit.
    #[must_use]
    pub fn target_button_mask(&self) -> u32 {
        let mut mask = 0u32;
        for (index, held) in self.target_state.iter().enumerate() {
            if *held {
                mask |= 1u32 << index;
            }
        }
        mask
    }

    /// Handle a press edge for `index` using its stored mapping.
    fn press_source(&mut self, index: usize, events: &mut Vec<Event>) {
        let tap = Source::ALL[index].is_tap();
        match self.mappings[index] {
            Mapping::Disabled => {}
            Mapping::Key(code) => self.press_input(index, tap, HeldInput::Key(code), events),
            Mapping::Mouse(button) => {
                self.press_input(index, tap, HeldInput::Mouse(button), events);
            }
            Mapping::TargetButton(target) => {
                if valid_target(target) {
                    self.held_targets[index] = Some(target);
                }
            }
        }
    }

    /// Emit or latch a Key/Mouse press for `index`.
    fn press_input(&mut self, index: usize, tap: bool, input: HeldInput, events: &mut Vec<Event>) {
        if tap {
            // A click is a complete down/up pair. If another source already
            // holds this same input, injecting that pair would release its
            // hold early; treat the tap as redundant instead.
            if !self.held_inputs.contains(&Some(input)) {
                events.push(input.event(Action::Click));
            }
        } else {
            // Only the first holder of an input emits Down.
            if !self.held_inputs.contains(&Some(input)) {
                events.push(input.event(Action::Down));
            }
            self.held_inputs[index] = Some(input);
        }
    }

    /// Release any key/mouse input and target button held by `index`.
    ///
    /// `Up` is emitted only when no other source holds the same input; target
    /// button transitions are emitted afterwards by
    /// [`Self::emit_target_transitions`].
    fn release_source(&mut self, index: usize, events: &mut Vec<Event>) {
        if let Some(input) = self.held_inputs[index].take() {
            if !self.held_inputs.contains(&Some(input)) {
                events.push(input.event(Action::Up));
            }
        }
        self.held_targets[index] = None;
    }

    /// Emit `TargetButton` events for bits whose aggregate held state changed.
    fn emit_target_transitions(&mut self, events: &mut Vec<Event>) {
        let held_targets = &self.held_targets;
        for (index, active) in self.target_state.iter_mut().enumerate() {
            let held = held_targets.contains(&Some(index as u8));
            if *active != held {
                *active = held;
                events.push(Event::TargetButton {
                    index: index as u8,
                    pressed: held,
                });
            }
        }
    }
}

impl Default for Keymap {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> [bool; SOURCE_COUNT] {
        [false; SOURCE_COUNT]
    }

    fn pressed(sources: &[Source]) -> [bool; SOURCE_COUNT] {
        let mut state = [false; SOURCE_COUNT];
        for &source in sources {
            state[source.index()] = true;
        }
        state
    }

    fn map(source: Source, mapping: Mapping) -> [Mapping; SOURCE_COUNT] {
        let mut mappings = [Mapping::Disabled; SOURCE_COUNT];
        mappings[source.index()] = mapping;
        mappings
    }

    fn key(code: u16, action: Action) -> Event {
        Event::Key { code, action }
    }

    fn mouse(button: u16, action: Action) -> Event {
        Event::Mouse { button, action }
    }

    fn target(index: u8, pressed: bool) -> Event {
        Event::TargetButton { index, pressed }
    }

    #[test]
    fn capture_and_home_click_once_per_press_edge_for_key_and_mouse() {
        let mut keymap = Keymap::new();
        let mut mappings = [Mapping::Disabled; SOURCE_COUNT];
        mappings[Source::Capture.index()] = Mapping::Key(0x2c);
        mappings[Source::Home.index()] = Mapping::Mouse(1);

        assert_eq!(keymap.update(none(), mappings), vec![]);
        assert_eq!(
            keymap.update(pressed(&[Source::Capture]), mappings),
            vec![key(0x2c, Action::Click)]
        );
        assert_eq!(keymap.update(pressed(&[Source::Capture]), mappings), vec![]);
        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), mappings),
            vec![mouse(1, Action::Click)]
        );
        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), mappings),
            vec![]
        );
        assert_eq!(keymap.update(none(), mappings), vec![]);
        assert_eq!(
            keymap.update(pressed(&[Source::Home]), mappings),
            vec![mouse(1, Action::Click)]
        );

        mappings[Source::Capture.index()] = Mapping::Mouse(2);
        mappings[Source::Home.index()] = Mapping::Key(0x2d);
        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), mappings),
            vec![mouse(2, Action::Click)]
        );
        assert_eq!(keymap.update(none(), mappings), vec![]);
        assert_eq!(
            keymap.update(pressed(&[Source::Home]), mappings),
            vec![key(0x2d, Action::Click)]
        );
        assert_eq!(keymap.update(none(), mappings), vec![]);
    }

    #[test]
    fn disabled_never_emits_events() {
        let mut keymap = Keymap::new();
        assert_eq!(keymap.disconnect(), vec![]);
        assert_eq!(
            keymap.update([true; SOURCE_COUNT], [Mapping::Disabled; SOURCE_COUNT]),
            vec![]
        );
        assert_eq!(
            keymap.update(none(), [Mapping::Disabled; SOURCE_COUNT]),
            vec![]
        );
        assert_eq!(keymap.target_button_mask(), 0);
    }

    #[test]
    fn target_button_tracks_held_state_for_capture_and_home() {
        let mut keymap = Keymap::new();
        let mut mappings = [Mapping::Disabled; SOURCE_COUNT];
        mappings[Source::Capture.index()] = Mapping::TargetButton(1);
        mappings[Source::Home.index()] = Mapping::TargetButton(31);

        assert_eq!(
            keymap.update(pressed(&[Source::Capture]), mappings),
            vec![target(1, true)]
        );
        assert_eq!(keymap.target_button_mask(), 1 << 1);
        assert_eq!(keymap.update(pressed(&[Source::Capture]), mappings), vec![]);
        assert_eq!(keymap.update(none(), mappings), vec![target(1, false)]);
        assert_eq!(keymap.target_button_mask(), 0);

        assert_eq!(
            keymap.update(pressed(&[Source::Home]), mappings),
            vec![target(31, true)]
        );
        assert_eq!(keymap.target_button_mask(), 1 << 31);
        assert_eq!(keymap.update(none(), mappings), vec![target(31, false)]);
        assert_eq!(keymap.target_button_mask(), 0);
    }

    #[test]
    fn click_mapping_change_while_held_does_not_click_until_next_press() {
        let mut keymap = Keymap::new();
        let held = pressed(&[Source::Capture]);
        let first = map(Source::Capture, Mapping::Key(0x61));
        assert_eq!(keymap.update(held, first), vec![key(0x61, Action::Click)]);

        let second = map(Source::Capture, Mapping::Key(0x62));
        assert_eq!(keymap.update(held, second), vec![]);
        assert_eq!(keymap.update(held, second), vec![]);
        assert_eq!(keymap.update(none(), second), vec![]);
        assert_eq!(keymap.update(held, second), vec![key(0x62, Action::Click)]);

        let third = map(Source::Capture, Mapping::Mouse(4));
        assert_eq!(keymap.update(held, third), vec![]);
        assert_eq!(keymap.update(none(), third), vec![]);
        let fourth = map(Source::Capture, Mapping::Key(0x63));
        assert_eq!(keymap.update(held, fourth), vec![key(0x63, Action::Click)]);
    }

    #[test]
    fn enabling_a_click_mapping_while_held_does_not_click() {
        let mut keymap = Keymap::new();
        let held = pressed(&[Source::Home]);
        let disabled = [Mapping::Disabled; SOURCE_COUNT];
        assert_eq!(keymap.update(held, disabled), vec![]);

        let enabled = map(Source::Home, Mapping::Mouse(0));
        assert_eq!(keymap.update(held, enabled), vec![]);
        assert_eq!(keymap.update(held, enabled), vec![]);
        assert_eq!(keymap.update(none(), enabled), vec![]);
        assert_eq!(keymap.update(held, enabled), vec![mouse(0, Action::Click)]);
    }

    #[test]
    fn target_mapping_change_while_held_returns_target_to_false() {
        let mut keymap = Keymap::new();
        let held = pressed(&[Source::Home]);
        let first = map(Source::Home, Mapping::TargetButton(4));
        assert_eq!(keymap.update(held, first), vec![target(4, true)]);
        assert_eq!(keymap.target_button_mask(), 1 << 4);

        let second = map(Source::Home, Mapping::TargetButton(5));
        assert_eq!(keymap.update(held, second), vec![target(4, false)]);
        assert_eq!(keymap.target_button_mask(), 0);
        assert_eq!(keymap.update(held, second), vec![]);
        assert_eq!(keymap.update(none(), second), vec![]);
        assert_eq!(keymap.update(held, second), vec![target(5, true)]);
        assert_eq!(keymap.update(none(), second), vec![target(5, false)]);

        assert_eq!(keymap.update(held, second), vec![target(5, true)]);
        let key_map = map(Source::Home, Mapping::Key(0x70));
        assert_eq!(keymap.update(held, key_map), vec![target(5, false)]);
        assert_eq!(keymap.update(held, key_map), vec![]);
        assert_eq!(keymap.update(none(), key_map), vec![]);
        assert_eq!(keymap.update(held, key_map), vec![key(0x70, Action::Click)]);
    }

    #[test]
    fn target_is_cleared_when_mapping_changes_on_the_release_edge() {
        let mut keymap = Keymap::new();
        let held = pressed(&[Source::Home]);
        let target_map = map(Source::Home, Mapping::TargetButton(9));
        assert_eq!(keymap.update(held, target_map), vec![target(9, true)]);
        assert_eq!(keymap.target_button_mask(), 1 << 9);

        assert_eq!(
            keymap.update(none(), [Mapping::Disabled; SOURCE_COUNT]),
            vec![target(9, false)]
        );
        assert_eq!(keymap.target_button_mask(), 0);
    }

    #[test]
    fn disconnect_releases_held_targets_and_clicks() {
        let mut keymap = Keymap::new();
        assert_eq!(keymap.disconnect(), vec![]);

        let mut mappings = [Mapping::Disabled; SOURCE_COUNT];
        mappings[Source::Capture.index()] = Mapping::Key(0x30);
        mappings[Source::Home.index()] = Mapping::TargetButton(6);

        let active = pressed(&[Source::Capture, Source::Home]);
        assert_eq!(
            keymap.update(active, mappings),
            vec![key(0x30, Action::Click), target(6, true)]
        );
        assert_eq!(keymap.target_button_mask(), 1 << 6);
        assert_eq!(keymap.disconnect(), vec![target(6, false)]);
        assert_eq!(keymap.target_button_mask(), 0);
        assert_eq!(keymap.disconnect(), vec![]);

        assert_eq!(keymap.update(none(), mappings), vec![]);
        assert_eq!(
            keymap.update(active, mappings),
            vec![key(0x30, Action::Click), target(6, true)]
        );
    }

    #[test]
    fn pressed_sample_after_disconnect_is_a_fresh_press_edge() {
        let mut keymap = Keymap::new();
        let mappings = map(Source::Capture, Mapping::Key(0x20));
        let held = pressed(&[Source::Capture]);
        assert_eq!(
            keymap.update(held, mappings),
            vec![key(0x20, Action::Click)]
        );
        assert_eq!(keymap.disconnect(), vec![]);
        assert_eq!(
            keymap.update(held, mappings),
            vec![key(0x20, Action::Click)]
        );
        assert_eq!(keymap.disconnect(), vec![]);
    }

    #[test]
    fn shared_target_button_is_held_until_last_source_releases() {
        let mut keymap = Keymap::new();
        let mut mappings = [Mapping::Disabled; SOURCE_COUNT];
        mappings[Source::Capture.index()] = Mapping::TargetButton(3);
        mappings[Source::Home.index()] = Mapping::TargetButton(3);

        assert_eq!(
            keymap.update(pressed(&[Source::Capture]), mappings),
            vec![target(3, true)]
        );
        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), mappings),
            vec![]
        );
        assert_eq!(keymap.update(pressed(&[Source::Home]), mappings), vec![]);
        assert_eq!(keymap.target_button_mask(), 1 << 3);
        assert_eq!(keymap.update(none(), mappings), vec![target(3, false)]);
        assert_eq!(keymap.target_button_mask(), 0);

        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), mappings),
            vec![target(3, true)]
        );
        let mut only_home = mappings;
        only_home[Source::Capture.index()] = Mapping::Disabled;
        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), only_home),
            vec![]
        );
        assert_eq!(keymap.target_button_mask(), 1 << 3);
        assert_eq!(keymap.update(pressed(&[Source::Home]), only_home), vec![]);
        assert_eq!(keymap.update(none(), only_home), vec![target(3, false)]);
        assert_eq!(keymap.target_button_mask(), 0);

        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), only_home),
            vec![target(3, true)]
        );
        assert_eq!(keymap.disconnect(), vec![target(3, false)]);
    }

    #[test]
    fn out_of_range_target_indices_are_ignored() {
        let mut keymap = Keymap::new();
        let mut mappings = [Mapping::Disabled; SOURCE_COUNT];
        mappings[Source::Capture.index()] = Mapping::TargetButton(TARGET_BUTTON_BITS as u8);
        mappings[Source::Home.index()] = Mapping::TargetButton(255);

        assert_eq!(
            keymap.update(pressed(&[Source::Capture, Source::Home]), mappings),
            vec![]
        );
        assert_eq!(keymap.target_button_mask(), 0);
        assert_eq!(keymap.update(none(), mappings), vec![]);

        mappings[Source::Capture.index()] = Mapping::TargetButton(31);
        assert_eq!(
            keymap.update(pressed(&[Source::Capture]), mappings),
            vec![target(31, true)]
        );
        mappings[Source::Capture.index()] = Mapping::TargetButton(TARGET_BUTTON_BITS as u8);
        assert_eq!(
            keymap.update(pressed(&[Source::Capture]), mappings),
            vec![target(31, false)]
        );
        assert_eq!(keymap.target_button_mask(), 0);
    }

    #[test]
    fn simultaneous_edges_are_reported_in_deterministic_order() {
        let mut keymap = Keymap::new();
        let mut mappings = [Mapping::Disabled; SOURCE_COUNT];
        mappings[Source::Capture.index()] = Mapping::Key(0x01);
        mappings[Source::Home.index()] = Mapping::TargetButton(4);

        assert_eq!(
            keymap.update([true; SOURCE_COUNT], mappings),
            vec![key(0x01, Action::Click), target(4, true)]
        );
        assert_eq!(keymap.update(none(), mappings), vec![target(4, false)]);
    }
}
