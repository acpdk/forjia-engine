use std::collections::{BTreeMap, BTreeSet};

use crate::Control;

/// The keyboard and the mouse. SDL never gives this number to another device.
pub(crate) const KEYBOARD_AND_MOUSE: u32 = 0;

/// Where every control of every device is now, and what was pressed since the last tick.
#[derive(Clone, Debug, Default)]
pub struct ControlState {
    values: BTreeMap<(Control, u32), f32>,
    /// Pressed since the last tick, so that a press shorter than a tick still counts.
    pressed: BTreeSet<Control>,
}

impl ControlState {
    /// Every control that is not at rest, or has moved, with its value on one device.
    pub fn moved(&self) -> impl Iterator<Item = (&Control, f32)> {
        self.values.iter().map(|((control, _), value)| (control, *value))
    }

    pub(crate) fn press(&mut self, device: u32, control: Control, is_down: bool) {
        if is_down {
            self.pressed.insert(control.clone());
            self.values.insert((control, device), 1.0);
        } else {
            self.values.remove(&(control, device));
        }
    }

    pub(crate) fn place(&mut self, device: u32, control: Control, value: f32) {
        self.values.insert((control, device), value);
    }

    pub(crate) fn push(&mut self, control: Control, distance: f32) {
        *self.values.entry((control, KEYBOARD_AND_MOUSE)).or_default() += distance;
    }

    /// Forgets a device that is gone, so that nothing stays held.
    pub(crate) fn remove_device(&mut self, device: u32) {
        self.values.retain(|(_, owner), _| *owner != device);
    }

    /// Value of a control: the furthest from rest of the devices that have it, or nothing when
    /// none has moved it yet.
    pub(crate) fn value(&self, control: &Control) -> Option<f32> {
        let on_wheel = control.on_wheel().and_then(|control| self.furthest(&control));
        let values = self.furthest(control).into_iter().chain(on_wheel);
        values.max_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    /// Whether a switch is held now or was pressed since the last tick.
    pub(crate) fn is_down(&self, control: &Control) -> bool {
        let pressed = |control: &Control| self.pressed.contains(control);
        self.value(control).is_some()
            || pressed(control)
            || control.on_wheel().is_some_and(|control| pressed(&control))
    }

    /// Starts the next tick: presses and mouse travel are counted from zero.
    pub(crate) fn begin_tick(&mut self) {
        self.pressed.clear();
        self.values.retain(|(control, _), _| !control.is_relative());
    }

    fn furthest(&self, control: &Control) -> Option<f32> {
        let devices = (control.clone(), u32::MIN)..=(control.clone(), u32::MAX);
        let values = self.values.range(devices).map(|(_, value)| *value);
        values.max_by(|a, b| a.abs().total_cmp(&b.abs()))
    }
}
