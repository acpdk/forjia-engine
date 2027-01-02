//! Which part of a shadow map shows something else than when it was drawn, so that only that is drawn again.

use std::cell::RefCell;

use glam::Vec3;

use crate::kept::Map;
use crate::sight::{Ball, Places};
use crate::still::Part;

/// Most parts of a map that are drawn apart. With more, one covers them all.
const MOST_PARTS: usize = 4;
/// With more things than this that changed, looking for the place of each one takes longer than it saves.
const MOST_CHANGES: usize = 256;
/// Nothing nearer than this to what sees a map, as a part of its distance, has a place in it.
const NEAREST: f32 = 0.001;

/// What was not still in the last picture, by the numbers that say all of each thing.
#[derive(Default)]
pub(crate) struct Movers(RefCell<Vec<(u64, Ball)>>);

impl Movers {
    /// Where something that is not still came, went or changed since the last picture.
    pub(crate) fn update<'a>(&self, all: impl Iterator<Item = &'a Places>) -> Vec<Ball> {
        let mut now: Vec<_> =
            all.flat_map(Places::moving).map(|(ball, mark)| (mark, ball)).collect();
        now.sort_unstable_by_key(|(mark, _)| *mark);
        let changed = only_in_one(&self.0.borrow(), &now);
        self.0.replace(now);
        changed
    }

    pub(crate) fn forget(&self) {
        self.0.take();
    }
}

/// What is in only one of two lists, each in the order of its numbers.
pub(crate) fn only_in_one<T: Copy>(last: &[(u64, T)], now: &[(u64, T)]) -> Vec<T> {
    let mut changed = Vec::new();
    let (mut before, mut after) = (last.iter().peekable(), now.iter().peekable());
    loop {
        let (a, b) = match (before.peek(), after.peek()) {
            (Some((a, _)), Some((b, _))) => (a <= b, b <= a),
            (None, None) => break,
            (a, b) => (a.is_some(), b.is_some()),
        };
        let gone = a.then(|| before.next()).flatten();
        let come = b.then(|| after.next()).flatten();
        if gone.is_none() || come.is_none() {
            changed.extend(gone.or(come).map(|(_, it)| *it));
        }
    }
    changed
}

/// What changed in a map since it was drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Touched {
    /// Nothing out of these parts.
    Parts(Vec<Part>),
    /// Nobody knows, or too much.
    All,
}

impl Touched {
    pub(crate) const NOTHING: Self = Self::Parts(Vec::new());

    /// Adds the places of `changed` in `map`.
    pub(crate) fn add(&mut self, map: &Map, changed: &[Ball]) {
        if changed.len() > MOST_CHANGES {
            *self = Self::All;
        }
        for ball in changed {
            let Self::Parts(parts) = self else { return };
            match place_of(map, *ball) {
                Place::Out => {}
                Place::In(part) => join(parts, part),
                Place::Unknown => *self = Self::All,
            }
        }
        // Each part has all that is in it drawn again, so many of them are not worth it.
        let area = |part: &Part| {
            let length = |(from, to): (u32, u32)| u64::from(to.saturating_sub(from));
            length(part.across).saturating_mul(length(part.down))
        };
        if let Self::Parts(parts) = self {
            if parts.len() > MOST_PARTS {
                let one = parts.drain(..).reduce(both);
                parts.extend(one);
            }
            let side = u64::from(map.side);
            let sum = parts.iter().map(area).fold(0, u64::saturating_add);
            if sum.saturating_mul(2) > side.saturating_mul(side) {
                *self = Self::All;
            }
        }
    }
}

/// Where something is in a map.
pub(crate) enum Place {
    Out,
    In(Part),
    Unknown,
}

/// The square of a map around a ball, and a pixel more.
pub(crate) fn place_of(map: &Map, ball: Ball) -> Place {
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for corner in 0..8_u32 {
        let sign = |bit: u32| if corner >> bit & 1 == 0 { -1.0 } else { 1.0 };
        let corner = ball.middle + Vec3::new(sign(0), sign(1), sign(2)) * ball.radius;
        let seen = map.matrix.mul_vec4(corner.extend(1.0));
        let at = seen.truncate() / seen.w;
        // Behind what sees the map, or beside it.
        if !at.is_finite() || seen.w < NEAREST * ball.radius.max(1.0) {
            return Place::Unknown;
        }
        (low, high) = (low.min(at), high.max(at));
    }
    let side = map.side as f32;
    let pixels = |from: f32, to: f32| {
        let from = ((from + 1.0) / 2.0 * side - 1.0).floor().clamp(0.0, side);
        let to = ((to + 1.0) / 2.0 * side + 1.0).ceil().clamp(0.0, side);
        (from as u32, to as u32)
    };
    let part = Part { across: pixels(low.x, high.x), down: pixels(-high.y, -low.y) };
    let is_empty = |(from, to): (u32, u32)| from >= to;
    if is_empty(part.across) || is_empty(part.down) { Place::Out } else { Place::In(part) }
}

/// Adds a part, with those that it touches as one.
pub(crate) fn join(parts: &mut Vec<Part>, mut part: Part) {
    let meet = |a: (u32, u32), b: (u32, u32)| a.0 <= b.1 && b.0 <= a.1;
    while let Some(index) =
        parts.iter().position(|it| meet(it.across, part.across) && meet(it.down, part.down))
    {
        part = both(part, parts.swap_remove(index));
    }
    parts.push(part);
}

/// The smallest part that has two others.
fn both(a: Part, b: Part) -> Part {
    Part {
        across: (a.across.0.min(b.across.0), a.across.1.max(b.across.1)),
        down: (a.down.0.min(b.down.0), a.down.1.max(b.down.1)),
    }
}

#[cfg(test)]
mod tests {
    use glam::camera::rh::proj::directx;

    use super::*;

    /// A map of 100 pixels that sees 10 metres across from above `x`.
    fn map(x: f32) -> Map {
        let matrix = directx::orthographic(x - 5.0, x + 5.0, -5.0, 5.0, -50.0, 50.0);
        Map { corner: (0, 0), side: 100, matrix, origin: None }
    }

    fn ball(x: f32, y: f32, radius: f32) -> Ball {
        Ball { middle: Vec3::new(x, y, 0.0), radius }
    }

    fn after(map: &Map, changed: &[Ball]) -> Touched {
        let mut touched = Touched::NOTHING;
        touched.add(map, changed);
        touched
    }

    fn parts(of: &[[u32; 4]]) -> Touched {
        let part = |[left, right, top, bottom]: [u32; 4]| Part {
            across: (left, right),
            down: (top, bottom),
        };
        Touched::Parts(of.iter().copied().map(part).collect())
    }

    #[test]
    fn only_the_places_of_what_changed_in_a_map_are_drawn_again() {
        let map = map(0.0);
        assert_eq!(after(&map, &[]), Touched::NOTHING);
        assert_eq!(after(&map, &[ball(20.0, 0.0, 1.0)]), Touched::NOTHING);
        // With a pixel more on each side. Up in the scene is up in the map, whose rows go down.
        assert_eq!(after(&map, &[ball(0.05, 2.05, 0.5)]), parts(&[[44, 57, 23, 36]]));
        // What is partly out of the map, and what is apart.
        let corners = [ball(-5.0, 5.0, 0.55), ball(5.0, -5.0, 0.55)];
        assert_eq!(after(&map, &corners), parts(&[[0, 7, 0, 7], [93, 100, 93, 100]]));
        // Where something was and where it is now are one part when they touch.
        let step = [ball(0.05, 2.05, 0.5), ball(0.55, 2.05, 0.5)];
        assert_eq!(after(&map, &step), parts(&[[44, 62, 23, 36]]));
    }

    #[test]
    fn a_map_with_too_much_to_draw_again_is_drawn_whole() {
        let map = map(0.0);
        assert_eq!(after(&map, &[ball(0.0, 0.0, 4.0)]), Touched::All);
        // One part covers them all when there are many.
        let row: Vec<_> = (0..5_u8).map(|it| ball(f32::from(it) * 2.0 - 3.95, 0.05, 0.3)).collect();
        assert_eq!(after(&map, &row), parts(&[[6, 95, 45, 54]]));
        let many = vec![ball(20.0, 0.0, 1.0); MOST_CHANGES + 1];
        assert_eq!(after(&map, &many), Touched::All);
        // Nobody knows where in the map of a lamp what is behind it, or around it, is.
        let lamp = Map { matrix: directx::perspective(1.5, 1.0, 0.1, 50.0), ..map };
        assert_eq!(after(&lamp, &[ball(0.0, 0.0, 1.0)]), Touched::All);
        let far = Ball { middle: Vec3::Z * -9.0, radius: 1.0 };
        assert_eq!(after(&lamp, &[far]), parts(&[[42, 58, 42, 58]]));
    }

    #[test]
    fn what_moves_is_told_where_it_was_and_where_it_is() {
        let movers = Movers::default();
        let show = |at: &[f32]| {
            let mut places = Places::default();
            for x in at {
                places.push(&x.to_le_bytes(), ball(*x, 0.0, 1.0), 0);
            }
            let mut changed: Vec<_> =
                movers.update([&places].into_iter()).iter().map(|it| it.middle.x).collect();
            changed.sort_by(f32::total_cmp);
            changed
        };
        assert_eq!(show(&[1.0, 2.0]), [1.0, 2.0]);
        // The order does not matter.
        assert!(show(&[2.0, 1.0]).is_empty());
        assert_eq!(show(&[1.0, 3.0]), [2.0, 3.0]);
        assert_eq!(show(&[3.0]), [1.0]);
        movers.forget();
        assert_eq!(show(&[3.0]), [3.0]);
    }
}
