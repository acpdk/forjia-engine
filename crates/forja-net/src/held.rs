use forja_schema::{Controls, InputFrame, MAX_AXIS};
use serde::{Deserialize, Serialize};

/// What a player holds in one tick, in a few bytes: by number instead of by name.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub(crate) struct Held {
    /// One bit for each action, without the last bytes that hold nothing.
    actions: Vec<u8>,
    /// The axes that are not at rest, in order.
    axes: Vec<(u8, f32)>,
}

/// What every player does in one tick; nothing for who is not in the game.
pub(crate) type Tick = Vec<Option<Held>>;

/// The same holds, each once with for how many ticks.
pub(crate) fn runs<'a>(holds: impl Iterator<Item = &'a Held>) -> Vec<(u16, Held)> {
    let mut runs: Vec<(u16, Held)> = Vec::new();
    for held in holds {
        match runs.last_mut() {
            Some((count, last)) if last == held => *count = count.saturating_add(1),
            _ => runs.push((1, held.clone())),
        }
    }
    runs
}

impl Held {
    /// What does not come back equal from [`Held::frame`] was never something that a player can do.
    pub(crate) fn of(frame: &InputFrame, controls: &Controls) -> Self {
        let mut held = Self::default();
        for (number, _) in
            controls.actions.iter().enumerate().filter(|(_, name)| frame.actions.contains(**name))
        {
            held.press(number);
        }
        let axes = controls.axes.iter().zip(0..=u8::MAX).filter_map(|(name, number)| {
            let value = frame.axes.get(*name).copied().filter(|it| it.is_finite() && *it != 0.0)?;
            Some((number, value.clamp(-MAX_AXIS, MAX_AXIS)))
        });
        held.axes = axes.collect();
        held
    }

    pub(crate) fn frame(&self, controls: &Controls) -> InputFrame {
        let actions = controls.actions.iter().enumerate();
        let actions = actions.filter(|(number, _)| self.holds(*number));
        let axes = self.axes.iter().filter_map(|(number, value)| {
            Some((controls.axes.get(usize::from(*number))?.to_string(), *value))
        });
        InputFrame {
            actions: actions.map(|(_, name)| (*name).to_string()).collect(),
            axes: axes.collect(),
        }
    }

    /// What nobody can do.
    pub(crate) fn unknown() -> Self {
        Self { actions: vec![0], axes: Vec::new() }
    }

    /// Whether a player of a game with these controls can do it.
    pub(crate) fn is_possible(&self, controls: &Controls) -> bool {
        let bits = self.actions.len().saturating_mul(8);
        let known = (controls.actions.len()..bits).all(|number| !self.holds(number));
        let trimmed = self.actions.last() != Some(&0);
        let in_order = self.axes.is_sorted_by(|(one, _), (next, _)| one < next);
        let in_range = self.axes.iter().all(|(number, value)| {
            // A value that is not a number is not in any range.
            let is_right = *value != 0.0 && value.abs() <= MAX_AXIS;
            usize::from(*number) < controls.axes.len() && is_right
        });
        known && trimmed && in_order && in_range
    }

    /// The actions that it holds and `other` does not.
    pub(crate) fn actions_without(&self, other: &Self) -> Self {
        let numbers = 0..self.actions.len().saturating_mul(8);
        let mut found = Self::default();
        numbers.filter(|it| self.holds(*it) && !other.holds(*it)).for_each(|it| found.press(it));
        found
    }

    /// Also holds the actions of `other`.
    pub(crate) fn add_actions(&mut self, other: &Self) {
        let numbers = 0..other.actions.len().saturating_mul(8);
        numbers.filter(|it| other.holds(*it)).for_each(|it| self.press(it));
    }

    fn holds(&self, number: usize) -> bool {
        let bit = 1_u8 << (number % 8);
        self.actions.get(number / 8).is_some_and(|byte| byte & bit != 0)
    }

    fn press(&mut self, number: usize) {
        let place = number / 8;
        if self.actions.len() <= place {
            self.actions.resize(place.saturating_add(1), 0);
        }
        if let Some(byte) = self.actions.get_mut(place) {
            *byte |= 1 << (number % 8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> Controls {
        let actions = vec!["a", "b", "c", "d", "e", "f", "g", "h", "jump"];
        Controls { actions, axes: vec!["x", "y"], players: 2 }
    }

    fn frame(actions: &[&str], y: f32) -> InputFrame {
        InputFrame {
            actions: actions.iter().map(ToString::to_string).collect(),
            axes: [("y".to_string(), y)].into(),
        }
    }

    #[test]
    fn what_is_held_comes_back_equal_in_a_few_bytes() {
        let whole = frame(&["b", "jump"], -0.25);
        let held = Held::of(&whole, &controls());
        assert_eq!(held.frame(&controls()), whole);
        assert!(held.is_possible(&controls()));
        assert!(postcard::to_allocvec(&held).unwrap().len() <= 9);
        assert_eq!(Held::of(&frame(&[], 0.0), &controls()), Held::default());
        assert_eq!(Held::of(&frame(&[], f32::NAN), &controls()), Held::default());
    }

    #[test]
    fn what_no_player_can_do_is_found() {
        let is_possible = |actions: &[u8], axes: &[(u8, f32)]| {
            Held { actions: actions.to_vec(), axes: axes.to_vec() }.is_possible(&controls())
        };
        assert!(is_possible(&[0, 1], &[(0, 1.0), (1, -MAX_AXIS)]));
        assert!(!is_possible(&[0, 2], &[]), "an action that the game does not have");
        assert!(!is_possible(&[1, 0], &[]), "two ways to say the same");
        assert!(!is_possible(&[], &[(2, 1.0)]) && !is_possible(&[], &[(1, 1.0), (0, 1.0)]));
        for value in [f32::NAN, f32::INFINITY, MAX_AXIS * 1.1, 0.0] {
            assert!(!is_possible(&[], &[(0, value)]), "{value}");
        }
    }

    #[test]
    fn actions_are_added_and_taken_away() {
        let held = |actions: &[&str]| Held::of(&frame(actions, 0.0), &controls());
        assert_eq!(held(&["a", "jump"]).actions_without(&held(&["jump"])), held(&["a"]));
        let mut both = held(&["a"]);
        both.add_actions(&held(&["jump"]));
        assert_eq!(both, held(&["a", "jump"]));
    }
}
