use std::collections::BTreeMap;

use forja_schema::{Corner, TouchArea, TouchKind};

use crate::{Control, ControlState};

/// The touch screens, all as one. SDL counts its devices up from 1 and never gets here.
pub(crate) const TOUCH: u32 = u32::MAX;

/// SDL's numbers for a touch screen and for a finger on it.
pub(crate) type FingerId = (u64, u64);

/// The areas of a touch screen that work as buttons and sticks, and the fingers on them.
#[derive(Clone, Debug, Default)]
pub struct TouchPad {
    areas: Vec<(TouchArea, Vec<Control>)>,
    /// The area each finger landed in, by its place in `areas`.
    fingers: BTreeMap<FingerId, usize>,
}

/// The window and its part free of notches and rounded corners, in the same unit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    pub(crate) size: [f32; 2],
    pub(crate) safe_from: [f32; 2],
    pub(crate) safe_size: [f32; 2],
}

impl TouchPad {
    pub(crate) fn new(areas: &BTreeMap<String, TouchArea>) -> Self {
        let areas = areas.iter().map(|(name, area)| {
            let controls = area.kind.controls(name).iter().map(|it| Control::touch(it)).collect();
            (area.clone(), controls)
        });
        Self { areas: areas.collect(), fingers: BTreeMap::new() }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.areas.is_empty()
    }

    /// A finger lands at `at`, in shares of the window.
    pub(crate) fn land(
        &mut self,
        finger: FingerId,
        at: [f32; 2],
        screen: Screen,
        state: &mut ControlState,
    ) {
        let distance = |area: &TouchArea| {
            let [x, y] = screen.radii_to(area, at);
            length(x, y)
        };
        let nearest = self
            .areas
            .iter()
            .enumerate()
            .map(|(index, (area, controls))| (index, area, controls, distance(area)))
            .filter(|(index, area, _, distance)| {
                // A second finger on a stick would fight with the first.
                let is_taken = self.fingers.values().any(|it| it == index);
                *distance <= 1.0 && !(is_taken && area.kind == TouchKind::Stick)
            })
            .min_by(|a, b| a.3.total_cmp(&b.3));
        let Some((index, area, controls, _)) = nearest else { return };
        self.fingers.insert(finger, index);
        match area.kind {
            TouchKind::Button => {
                for control in controls {
                    state.press(TOUCH, control.clone(), true);
                }
            }
            TouchKind::Stick => self.slide(finger, at, screen, state),
        }
    }

    /// A finger is now at `at`. It keeps the area it landed in, wherever it goes.
    pub(crate) fn slide(
        &self,
        finger: FingerId,
        at: [f32; 2],
        screen: Screen,
        state: &mut ControlState,
    ) {
        let Some((area, controls)) = self.fingers.get(&finger).and_then(|it| self.areas.get(*it))
        else {
            return;
        };
        // Only landing presses a button: pressing again would hold it one tick after it is let go.
        if area.kind == TouchKind::Stick {
            let [x, y] = screen.radii_to(area, at);
            let beyond = length(x, y).max(1.0);
            for (control, value) in controls.iter().zip([x / beyond, y / beyond]) {
                state.place(TOUCH, control.clone(), value);
            }
        }
    }

    /// A finger leaves the screen.
    pub(crate) fn lift(&mut self, finger: FingerId, state: &mut ControlState) {
        let Some(index) = self.fingers.remove(&finger) else { return };
        if self.fingers.values().any(|it| *it == index) {
            return;
        }
        let Some((area, controls)) = self.areas.get(index) else { return };
        for control in controls {
            match area.kind {
                TouchKind::Button => state.press(TOUCH, control.clone(), false),
                TouchKind::Stick => state.place(TOUCH, control.clone(), 0.0),
            }
        }
    }

    /// Forgets every finger, so that nothing stays held.
    pub(crate) fn lift_all(&mut self, state: &mut ControlState) {
        self.fingers.clear();
        state.remove_device(TOUCH);
    }
}

impl Screen {
    /// A square without notches.
    pub(crate) const WHOLE: Self =
        Self { size: [1.0; 2], safe_from: [0.0; 2], safe_size: [1.0; 2] };

    /// How far a point is from the centre of an area, in radii: to the right and down.
    fn radii_to(self, area: &TouchArea, at: [f32; 2]) -> [f32; 2] {
        let [safe_width, safe_height] = self.safe_size;
        let shorter = safe_width.min(safe_height).max(1.0);
        let is_right = matches!(area.corner, Corner::TopRight | Corner::BottomRight);
        let is_bottom = matches!(area.corner, Corner::BottomLeft | Corner::BottomRight);
        let along = |at: f32, size: f32, from: f32, safe: f32, is_far: bool, offset: f32| {
            let distance = offset * shorter;
            let centre = if is_far { from + safe - distance } else { from + distance };
            (at * size - centre) / (area.radius * shorter)
        };
        let ([x, y], [width, height], [left, top]) = (at, self.size, self.safe_from);
        let [across, down] = area.offset;
        [
            along(x, width, left, safe_width, is_right, across),
            along(y, height, top, safe_height, is_bottom, down),
        ]
    }
}

fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

#[cfg(test)]
#[path = "touch_tests.rs"]
mod tests;
