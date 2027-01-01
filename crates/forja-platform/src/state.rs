use std::collections::{BTreeMap, BTreeSet};

use forja_schema::MAX_AXIS;

use crate::Control;

/// The keyboard and the mouse. SDL never gives this number to another device.
pub(crate) const KEYBOARD_AND_MOUSE: u32 = 0;
/// The place of the pointer. It is of no device, so that it stays when one leaves.
const POINTER: u32 = u32::MAX - 1;

/// Where every control of every device is now, and what happened since the last tick.
#[derive(Clone, Debug, Default)]
pub struct ControlState {
    readings: BTreeMap<(Control, u32), Reading>,
    /// Pressed since the last tick, so that a press shorter than a tick still counts.
    pressed: BTreeSet<Control>,
}

/// One control of one device.
#[derive(Clone, Copy, Debug)]
struct Reading {
    value: f32,
    /// Lowest and highest of the values that arrived since the last tick.
    range: Option<[f32; 2]>,
}

impl Reading {
    fn extremes(&self) -> [f32; 2] {
        self.range.unwrap_or([self.value; 2])
    }
}

impl ControlState {
    /// Lowest and highest value of every control that moved since the last tick or is not at rest.
    pub fn moved(&self) -> BTreeMap<&str, [f32; 2]> {
        let mut moved = BTreeMap::<&str, [f32; 2]>::new();
        for ((control, _), reading) in &self.readings {
            let range = moved.entry(control.name()).or_insert(reading.extremes());
            *range = widest(*range, reading.extremes());
        }
        moved.extend(self.pressed.iter().map(|control| (control.name(), [0.0, 1.0])));
        moved
    }

    pub(crate) fn press(&mut self, device: u32, control: Control, is_down: bool) {
        if is_down {
            self.pressed.insert(control.clone());
            self.place(device, control, 1.0);
        } else {
            self.readings.remove(&(control, device));
        }
    }

    pub(crate) fn place(&mut self, device: u32, control: Control, value: f32) {
        let reading =
            self.readings.entry((control, device)).or_insert(Reading { value, range: None });
        let range = reading.range.map_or([value; 2], |range| widest(range, [value; 2]));
        *reading = Reading { value, range: Some(range) };
    }

    /// Adds mouse travel, never so much that it stops being a number.
    pub(crate) fn push(&mut self, control: Control, distance: f32) {
        let travelled = self.values(&control).next().unwrap_or(0.0);
        let total = (travelled + distance).clamp(-MAX_AXIS, MAX_AXIS);
        self.place(KEYBOARD_AND_MOUSE, control, total);
    }

    /// Puts the pointer at a place of the picture, from -1 to 1 to the right and down. It may be beyond.
    pub(crate) fn point_at(&mut self, place: [f32; 2]) {
        for (control, value) in Control::pointer_axes().into_iter().zip(place) {
            self.place(POINTER, control, value.clamp(-MAX_AXIS, MAX_AXIS));
        }
    }

    /// Forgets a device that is gone, so that nothing stays held.
    pub(crate) fn remove_device(&mut self, device: u32) {
        self.readings.retain(|(_, owner), _| *owner != device);
    }

    /// Value of a control on each device that has moved it.
    pub(crate) fn values(&self, control: &Control) -> impl Iterator<Item = f32> {
        self.readings(control).map(|reading| reading.value)
    }

    /// Whether a device has the control past `threshold` on the side of `sign`, or had it since
    /// the last tick.
    pub(crate) fn passed(&self, control: &Control, sign: f32, threshold: f32) -> bool {
        self.readings(control).any(|it| it.extremes().iter().any(|value| value * sign > threshold))
    }

    /// Whether a switch is held now or was pressed since the last tick.
    pub(crate) fn is_down(&self, control: &Control) -> bool {
        let was_pressed = |control: &Control| self.pressed.contains(control);
        self.readings(control).next().is_some()
            || was_pressed(control)
            || control.on_wheel().is_some_and(|control| was_pressed(&control))
    }

    /// Starts the next tick: presses and mouse travel are counted from zero.
    pub fn begin_tick(&mut self) {
        self.pressed.clear();
        self.readings.retain(|(control, _), _| !control.is_relative());
        for reading in self.readings.values_mut() {
            reading.range = None;
        }
    }

    fn readings(&self, control: &Control) -> impl Iterator<Item = &Reading> {
        [Some(control.clone()), control.on_wheel()].into_iter().flatten().flat_map(|control| {
            let devices = (control.clone(), u32::MIN)..=(control, u32::MAX);
            self.readings.range(devices).map(|(_, reading)| reading)
        })
    }
}

fn widest([low, high]: [f32; 2], [other_low, other_high]: [f32; 2]) -> [f32; 2] {
    [low.min(other_low), high.max(other_high)]
}
