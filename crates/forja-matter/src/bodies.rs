use glam::Vec2;

/// The outline of a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    /// Half of its width and height.
    Box(Vec2),
    /// Its radius.
    Ball(f32),
    /// Half of the line in its middle, which stands, and its radius.
    Capsule(f32, f32),
}

/// A body that matter touches.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving {
    /// Its outline.
    pub form: Form,
    /// Its centre, in metres from the lower left corner.
    pub place: Vec2,
    /// The cosine and the sine of how it is turned.
    pub turn: Vec2,
    /// Metres per second.
    pub speed: Vec2,
    /// Radians per second.
    pub spin: f32,
    /// What other things, such as a floor, took from its speed since the last step: its speed now
    /// less the one that [`crate::Matter::step`] left, with the gravity of a step. Nothing for one that
    /// nothing else touches. Without it, a stone on the floor would push water as if it still fell.
    pub held: Vec2,
    /// The same for its spin.
    pub held_spin: f32,
    /// One divided by its kilograms. 0 for what matter does not move.
    pub light: f32,
    /// One divided by its inertia. 0 for what matter does not turn.
    pub loose: f32,
}

impl Moving {
    /// Adds to its speed, `times` times, what all but matter does in a step. `fall` is what gravity does.
    pub(crate) fn add_others(&mut self, fall: Vec2, times: f32) {
        /// Falls that count at most: a hit does not last.
        const MOST: f32 = 3.0;
        if self.light > 0.0 {
            let most = fall.length() * MOST;
            self.speed += (fall + self.held.clamp_length_max(most)) * times;
            let most = most / self.reach();
            self.spin += self.held_spin.clamp(-most, most) * times;
        }
    }

    /// Metres from the nearest side. Negative inside.
    pub(crate) fn far(&self, at: Vec2) -> f32 {
        let away = at - self.place;
        let own = Vec2::new(away.dot(self.turn), away.dot(Vec2::new(-self.turn.y, self.turn.x)));
        match self.form {
            Form::Box(half) => {
                let past = own.abs() - half;
                past.max(Vec2::ZERO).length() + past.x.max(past.y).min(0.0)
            }
            Form::Ball(radius) => own.length() - radius,
            Form::Capsule(half, radius) => {
                Vec2::new(own.x, own.y - own.y.clamp(-half, half)).length() - radius
            }
        }
    }

    pub(crate) fn reach(&self) -> f32 {
        match self.form {
            Form::Box(half) => half.length(),
            Form::Ball(radius) => radius,
            Form::Capsule(half, radius) => half + radius,
        }
    }

    pub(crate) fn speed_at(&self, at: Vec2) -> Vec2 {
        let away = at - self.place;
        self.speed + Vec2::new(-away.y, away.x) * self.spin
    }
}
