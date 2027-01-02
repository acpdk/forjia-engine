use std::collections::BTreeMap;

use forja_schema::{Corner, TouchArea, TouchKind, TouchMark};

use crate::{Control, ControlState};

/// The touch screens, all as one. SDL counts its devices up from 1 and never gets here.
pub(crate) const TOUCH: u32 = u32::MAX;

/// How far from the middle of a stick a finger still takes it, in radii. A thumb lands without looking, and
/// would otherwise miss a small stick.
const STICK_REACH: f32 = 1.5;

/// SDL's numbers for a touch screen and for a finger on it.
pub(crate) type FingerId = (u64, u64);

/// The areas of a touch screen that work as buttons and sticks, and the fingers on them.
#[derive(Clone, Debug, Default)]
pub struct TouchPad {
    areas: Vec<(TouchArea, Vec<Control>)>,
    /// The area each finger landed in, by its place in `areas`.
    fingers: BTreeMap<FingerId, usize>,
    /// Whether the game reads the pointer, which a finger outside every area moves.
    has_pointer: bool,
    /// The finger that moves it now.
    pointing: Option<FingerId>,
}

/// The window and its part free of notches and rounded corners, in the same unit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    pub(crate) size: [f32; 2],
    pub(crate) safe_from: [f32; 2],
    pub(crate) safe_size: [f32; 2],
    /// The share of it that the picture covers, in its middle.
    pub(crate) picture: [f32; 2],
}

impl TouchPad {
    pub(crate) fn new(areas: &BTreeMap<String, TouchArea>, has_pointer: bool) -> Self {
        let areas = areas.iter().map(|(name, area)| {
            let controls = area.kind.controls(name).iter().map(|it| Control::touch(it)).collect();
            (area.clone(), controls)
        });
        Self { areas: areas.collect(), has_pointer, ..Self::default() }
    }

    /// Whether a finger does nothing here.
    pub(crate) fn is_empty(&self) -> bool {
        self.areas.is_empty() && !self.has_pointer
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
                let reach = if area.kind == TouchKind::Stick { STICK_REACH } else { 1.0 };
                *distance <= reach && !(is_taken && area.kind == TouchKind::Stick)
            })
            .min_by(|a, b| a.3.total_cmp(&b.3));
        let Some((index, area, controls, _)) = nearest else {
            if self.has_pointer && self.pointing.is_none() {
                self.pointing = Some(finger);
                state.point_at(screen.in_picture(at));
                state.press(TOUCH, Control::pointer_down(), true);
            }
            return;
        };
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
        if self.pointing == Some(finger) {
            state.point_at(screen.in_picture(at));
        }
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
        if self.pointing == Some(finger) {
            self.pointing = None;
            state.press(TOUCH, Control::pointer_down(), false);
        }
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

    /// How every area looks on a window with `density` pixels in each unit of `screen`.
    pub(crate) fn marks(
        &self,
        screen: Screen,
        density: f32,
        state: &ControlState,
    ) -> Vec<TouchMark> {
        let value = |control| state.values(control).next().unwrap_or_default();
        let marks = self.areas.iter().enumerate().map(|(index, (area, controls))| TouchMark {
            centre: screen.centre_of(area).map(|it| it * density),
            radius: area.radius * screen.shorter_side() * density,
            knob: match &controls[..] {
                [x, y] => Some([value(x), value(y)]),
                _ => None,
            },
            is_held: self.fingers.values().any(|it| *it == index),
            label: area.label.clone(),
        });
        marks.collect()
    }

    /// How every area looks on a picture without notches, when nobody touches it.
    pub fn marks_at_rest(&self, width: u32, height: u32) -> Vec<TouchMark> {
        let size = [width as f32, height as f32];
        let screen = Screen { size, safe_from: [0.0; 2], safe_size: size, picture: [1.0; 2] };
        self.marks(screen, 1.0, &ControlState::default())
    }

    /// Forgets every finger, so that nothing stays held.
    pub(crate) fn lift_all(&mut self, state: &mut ControlState) {
        self.fingers.clear();
        self.pointing = None;
        state.remove_device(TOUCH);
    }
}

impl Screen {
    /// A square without notches.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) const WHOLE: Self =
        Self { size: [1.0; 2], safe_from: [0.0; 2], safe_size: [1.0; 2], picture: [1.0; 2] };

    /// A place in shares of the window, as one of the picture: from -1 to 1 to the right and down.
    pub(crate) fn in_picture(self, at: [f32; 2]) -> [f32; 2] {
        let [across, down] = self.picture;
        let ([x, y], from_middle) = (at, |share: f32, size: f32| (share * 2.0 - 1.0) / size);
        [from_middle(x, across), from_middle(y, down)]
    }

    /// Areas are measured in shares of it.
    fn shorter_side(self) -> f32 {
        let [width, height] = self.safe_size;
        width.min(height).max(1.0)
    }

    fn centre_of(self, area: &TouchArea) -> [f32; 2] {
        let is_right = matches!(area.corner, Corner::TopRight | Corner::BottomRight);
        let is_bottom = matches!(area.corner, Corner::BottomLeft | Corner::BottomRight);
        let along = |from: f32, safe: f32, is_far: bool, offset: f32| {
            let distance = offset * self.shorter_side();
            if is_far { from + safe - distance } else { from + distance }
        };
        let ([left, top], [width, height]) = (self.safe_from, self.safe_size);
        let [across, down] = area.offset;
        [along(left, width, is_right, across), along(top, height, is_bottom, down)]
    }

    /// How far a point is from the centre of an area, in radii: to the right and down.
    fn radii_to(self, area: &TouchArea, at: [f32; 2]) -> [f32; 2] {
        let ([x, y], [width, height]) = (at, self.size);
        let [centre_x, centre_y] = self.centre_of(area);
        let radius = area.radius * self.shorter_side();
        [(x * width - centre_x) / radius, (y * height - centre_y) / radius]
    }
}

fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

#[cfg(test)]
#[path = "touch_tests.rs"]
mod tests;
