use serde::Serialize;

/// What the player should feel in the hands. Each strength goes from 0 to 1, where 1 is the most
/// the device can do; `push` goes from -1 to 1. A device ignores what it does not have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Forces {
    /// Turns the wheel: -1 to the left, 1 to the right. For what the road does to the wheels.
    pub push: f32,
    /// Pulls the wheel to its centre, more the further it is.
    pub spring: f32,
    /// Resists turning, more the faster it turns.
    pub damper: f32,
    /// Resists turning, the same at any speed.
    pub friction: f32,
    /// Shakes a gamepad.
    pub rumble: f32,
}

impl Forces {
    /// These forces brought within their limits and then multiplied by `strength`, from 0 to 1. What
    /// is not a number becomes 0.
    pub fn scaled(self, strength: f32) -> Self {
        let within = |value: f32, lowest: f32| {
            if value.is_nan() { 0.0 } else { value.clamp(lowest, 1.0) * strength.clamp(0.0, 1.0) }
        };
        Self {
            push: within(self.push, -1.0),
            spring: within(self.spring, 0.0),
            damper: within(self.damper, 0.0),
            friction: within(self.friction, 0.0),
            rumble: within(self.rumble, 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_rule_can_ask_for_more_than_the_player_allows() {
        let wild =
            Forces { push: -9.0, spring: 0.5, damper: -1.0, friction: f32::NAN, rumble: 9.0 };
        let expected = Forces { push: -0.5, spring: 0.25, damper: 0.0, friction: 0.0, rumble: 0.5 };
        assert_eq!(wild.scaled(0.5), expected);
        assert_eq!(wild.scaled(0.0), Forces::default());
        let endless = Forces { push: f32::INFINITY, ..Forces::default() };
        assert_eq!((endless.scaled(1.0).push, endless.scaled(0.0).push), (1.0, 0.0));
    }
}
