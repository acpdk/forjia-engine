use std::collections::BTreeMap;

use crate::touch::FingerId;

/// A box of the window, in shares of its width and height, to the right and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowBox {
    /// Its upper left corner.
    pub from: [f32; 2],
    /// Its lower right corner.
    pub to: [f32; 2],
}

/// What the player points at and chooses among some boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pointed {
    /// The box that the player chooses, by its number, or the last one that the mouse or a finger
    /// went to.
    pub at: Option<usize>,
    /// Whether they were pressed and let go in it, so that the player chooses it.
    pub is_chosen: bool,
}

/// What presses: a finger, or nothing for the mouse.
pub(crate) type Pointer = Option<FingerId>;

/// Whether the player uses the mouse. The system also tells where it is when it appears.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mouse {
    #[default]
    Unseen,
    /// It did not move from where it was first seen.
    Still([f32; 2]),
    Moving,
}

/// Boxes from which the player chooses one with the mouse or a finger.
#[derive(Debug, Default)]
pub(crate) struct Choices {
    boxes: Vec<WindowBox>,
    /// The box in which each one was pressed.
    pressed: BTreeMap<Pointer, usize>,
    mouse: Mouse,
    pointed: Pointed,
}

impl Choices {
    /// Offers other boxes. What was pressed before does nothing in them.
    pub(crate) fn offer(&mut self, boxes: Vec<WindowBox>) {
        if self.boxes != boxes {
            let mouse = if self.is_empty() { Mouse::Unseen } else { self.mouse };
            *self = Self { boxes, mouse, ..Self::default() };
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// Whether it was pressed in one of the boxes.
    pub(crate) fn press(&mut self, pointer: Pointer, at: [f32; 2]) -> bool {
        let Some(index) = self.find(at) else { return false };
        self.pressed.insert(pointer, index);
        self.go_to(index);
        true
    }

    /// The mouse is over `at`.
    pub(crate) fn hover(&mut self, at: [f32; 2]) {
        if self.mouse == Mouse::Unseen {
            self.mouse = Mouse::Still(at);
        } else if self.mouse != Mouse::Still(at) {
            self.mouse = Mouse::Moving;
            if let Some(index) = self.find(at) {
                self.go_to(index);
            }
        }
    }

    /// It is let go. Outside of the box in which it was pressed, the player thought better of it.
    pub(crate) fn lift(&mut self, pointer: Pointer, at: [f32; 2]) {
        let pressed = self.pressed.remove(&pointer);
        if let Some(index) = self.find(at).filter(|index| pressed == Some(*index)) {
            self.go_to(index);
            self.pointed.is_chosen = true;
        }
    }

    /// The system took it away.
    pub(crate) fn cancel(&mut self, pointer: Pointer) {
        self.pressed.remove(&pointer);
    }

    pub(crate) fn cancel_all(&mut self) {
        self.pressed.clear();
    }

    /// What happened since the last time.
    pub(crate) fn take(&mut self) -> Pointed {
        std::mem::take(&mut self.pointed)
    }

    fn go_to(&mut self, index: usize) {
        // What comes after a choice in the same tick does not change it.
        if !self.pointed.is_chosen {
            self.pointed.at = Some(index);
        }
    }

    fn find(&self, [x, y]: [f32; 2]) -> Option<usize> {
        self.boxes.iter().position(|WindowBox { from: [left, top], to: [right, bottom] }| {
            (*left..*right).contains(&x) && (*top..*bottom).contains(&y)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINGER: Pointer = Some((7, 1));
    const MOUSE: Pointer = None;

    /// Two boxes, one under the other.
    fn choices() -> Choices {
        let boxes =
            [0.25, 0.5].map(|top| WindowBox { from: [0.25, top], to: [0.75, top + 0.25] }).to_vec();
        let mut choices = Choices::default();
        choices.offer(boxes);
        choices
    }

    fn pointed(at: usize, is_chosen: bool) -> Pointed {
        Pointed { at: Some(at), is_chosen }
    }

    #[test]
    fn a_box_is_chosen_when_it_is_let_go_in_it() {
        for pointer in [FINGER, MOUSE] {
            let mut choices = choices();
            assert!(choices.press(pointer, [0.5, 0.6]));
            assert_eq!(choices.take(), pointed(1, false));
            choices.lift(pointer, [0.3, 0.7]);
            assert_eq!(choices.take(), pointed(1, true));
            assert_eq!(choices.take(), Pointed::default(), "only once");

            // Within a tick too.
            choices.press(pointer, [0.5, 0.3]);
            choices.lift(pointer, [0.5, 0.3]);
            assert_eq!(choices.take(), pointed(0, true));
        }
    }

    #[test]
    fn what_ends_or_starts_somewhere_else_chooses_nothing() {
        let mut choices = choices();
        assert!(!choices.press(FINGER, [0.1, 0.3]), "it is of the touch buttons");
        choices.lift(FINGER, [0.5, 0.3]);
        assert_eq!(choices.take(), Pointed::default());
        choices.press(FINGER, [0.5, 0.3]);
        choices.lift(FINGER, [0.5, 0.6]);
        assert_eq!(choices.take(), pointed(0, false));
        choices.press(FINGER, [0.5, 0.3]);
        choices.cancel(FINGER);
        choices.press(MOUSE, [0.5, 0.3]);
        choices.cancel_all();
        choices.lift(FINGER, [0.5, 0.3]);
        choices.lift(MOUSE, [0.5, 0.3]);
        assert_eq!(choices.take(), pointed(0, false));
    }

    #[test]
    fn what_was_pressed_in_other_boxes_chooses_nothing_in_the_new_ones() {
        let mut choices = choices();
        let boxes = choices.boxes.clone();
        choices.press(MOUSE, [0.5, 0.3]);
        choices.offer(boxes.clone());
        assert_eq!(choices.take(), pointed(0, false), "they are the same ones");
        choices.offer(Vec::new());
        choices.offer(boxes);
        choices.lift(MOUSE, [0.5, 0.3]);
        assert_eq!(choices.take(), Pointed::default());
    }

    #[test]
    fn a_mouse_points_only_once_it_moves() {
        let mut choices = choices();
        choices.hover([0.5, 0.6]);
        choices.hover([0.5, 0.6]);
        assert_eq!(choices.take(), Pointed::default(), "it was there when they appeared");
        choices.hover([0.5, 0.3]);
        assert_eq!(choices.take(), pointed(0, false));
        choices.hover([0.1, 0.3]);
        assert_eq!(choices.take(), Pointed::default());
    }

    #[test]
    fn what_was_chosen_stays_chosen_until_it_is_taken() {
        let mut choices = choices();
        choices.hover([0.1, 0.1]);
        choices.press(MOUSE, [0.5, 0.3]);
        choices.lift(MOUSE, [0.5, 0.3]);
        choices.hover([0.5, 0.6]);
        choices.press(FINGER, [0.5, 0.6]);
        choices.lift(FINGER, [0.5, 0.6]);
        assert_eq!(choices.take(), pointed(0, true));
    }

    #[test]
    fn a_mouse_points_at_where_it_was_first_seen_when_it_comes_back() {
        let mut choices = choices();
        for at in [[0.5, 0.6], [0.5, 0.3], [0.5, 0.6]] {
            choices.hover(at);
        }
        assert_eq!(choices.take(), pointed(1, false));
    }
}
