use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Where a character wants to go, and what it may do on the way. Write what is not usual, as in
/// `Trip { drop: 2.0, ..Trip::to(place) }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    /// The place, such as the `position` of another entity. With gravity, it arrives when it stands
    /// there with the place between its feet and its head, or one step away from them.
    pub to: Vec3,
    /// How near is enough, in metres, seen from above. What is solid, such as a chest or a door,
    /// needs more than half its width and half the one of the character: nothing stands inside.
    pub near: f32,
    /// It does not look further than this from where it is, in metres. Looking costs time, and most
    /// of it when there is no way.
    pub farthest: f32,
    /// From how high it lets itself fall, in metres; with 0 it never leaves the ground.
    pub drop: f32,
}

impl Trip {
    /// The usual trip: exactly there, within 20 metres and without falling.
    pub fn to(place: Vec3) -> Self {
        Self { to: place, near: 0.0, farthest: 20.0, drop: 0.0 }
    }

    /// Without what is no number or beyond any level.
    pub(crate) fn sane(self) -> Option<Self> {
        const FARTHEST: f32 = 1e4;
        let numbers = [self.near, self.farthest, self.drop];
        let is_sane = self.to.abs().cmple(Vec3::splat(FARTHEST * FARTHEST)).all()
            && !numbers.iter().any(|it| it.is_nan());
        let [near, farthest, drop] = numbers.map(|it| it.clamp(0.0, FARTHEST));
        is_sane.then_some(Self { to: self.to, near, farthest, drop })
    }
}

/// The way of a character, found by `World::find_path`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Path {
    /// Where its centre goes, in straight lines seen from above. The first point is the first one to
    /// go to, not where it is. Empty when it is already as near as it can be.
    pub points: Vec<Vec3>,
    /// Whether it ends where it was asked. If not, it ends as near as it found.
    pub arrives: bool,
    /// Whether it stopped looking because it had looked at too much, so there may be a way that it
    /// does not know.
    pub gave_up: bool,
}
