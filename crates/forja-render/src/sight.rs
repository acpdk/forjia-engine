use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use glam::{Mat4, Vec3, Vec4};

use crate::Item;

/// Pixels that something has to sway for anybody to see it.
const SEEN_SWAY: f32 = 0.5;

/// Pixels that something has to move between two pictures for the steady one to need to know it.
const SEEN_MOVE: f32 = 1.0;
/// Pixels of a shadow map that something may sway before the map is drawn again: with more, shadows go on in
/// steps that are seen.
const SEEN_STEP: f32 = 0.5;
/// More pixels than this change in every picture.
const MOST_SWAY: f32 = 1_000.0;
/// How much of its reach something that sways goes in a second: what trees do in a strong wind, where most of
/// the reach is how far they lean.
const SWAY_SPEED: f32 = 0.75;

/// What a camera, the sun or a lamp sees, to leave out what is outside.
pub(crate) struct Sight {
    /// Its sides, as the direction inwards and how far the centre of the scene is inside.
    sides: [(Vec3, f32); 6],
    /// How far away a place is, as the direction and where the scene begins; always 1 without
    /// perspective.
    away: (Vec3, f32),
    /// Pixels of one metre that is 1 away.
    pixels: f32,
    /// Nothing for every thing, or whether it sees only what is still or only the rest.
    only_still: Option<bool>,
}

/// A ball around a thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ball {
    pub(crate) middle: Vec3,
    pub(crate) radius: f32,
}

/// From where a picture is seen, whatever the way it looks.
#[derive(Clone, Copy, Default)]
pub(crate) struct Eye {
    pub(crate) position: Vec3,
    /// Pixels of one metre that is 1 away.
    pub(crate) pixels: f32,
    pub(crate) has_perspective: bool,
}

impl Sight {
    /// `matrix` goes from the scene to a picture with `height` pixels from top to bottom.
    pub(crate) fn new(matrix: Mat4, height: u32) -> Self {
        let [x, y, z, w] = [0, 1, 2, 3].map(|index| {
            let row = matrix.row(index);
            (row.truncate(), row.w)
        });
        let add = |(a, from): (Vec3, f32), (b, to): (Vec3, f32), sign: f32| {
            (a + b * sign, from + to * sign)
        };
        let sides =
            [add(w, x, 1.0), add(w, x, -1.0), add(w, y, 1.0), add(w, y, -1.0), z, add(w, z, -1.0)];
        let sides = sides.map(|(inwards, start)| {
            let length = inwards.length();
            (inwards / length, start / length)
        });
        let pixels = y.0.length() * height as f32 / 2.0;
        Self { sides, away: w, pixels, only_still: None }
    }

    /// The same, but only for the things that are still, or for the others.
    pub(crate) fn only(self, still: bool) -> Self {
        Self { only_still: Some(still), ..self }
    }

    /// Only what `part` sees too, as large as here.
    pub(crate) fn within(self, part: &Self) -> Self {
        Self { sides: part.sides, ..self }
    }

    /// Whether it sees only what is still.
    pub(crate) fn is_only_still(&self) -> bool {
        self.only_still == Some(true)
    }

    /// Whether some of the ball may be seen. What is not a number may.
    pub(crate) fn sees(&self, ball: Ball) -> bool {
        let is_out =
            |(inwards, start): &(Vec3, f32)| inwards.dot(ball.middle) + start < -ball.radius;
        !self.sides.iter().any(is_out)
    }

    /// Whether far things look as large as near ones.
    pub(crate) fn is_flat(&self) -> bool {
        self.away.0 == Vec3::ZERO
    }

    /// How far away a place is, as a direction and where the scene begins, and the pixels of one metre
    /// that is 1 away.
    pub(crate) fn scale(&self) -> (Vec4, f32) {
        let (forwards, start) = self.away;
        (forwards.extend(start), self.pixels)
    }

    /// Pixels that one metre of the ball takes where it is nearest; without end when the camera is
    /// inside.
    pub(crate) fn pixels_of_metre(&self, ball: Ball) -> f32 {
        let (forwards, start) = self.away;
        let away = forwards.dot(ball.middle) + start - ball.radius * forwards.length();
        if away > 0.0 { self.pixels / away } else { f32::INFINITY }
    }
}

/// Things to draw together, in the order of their bytes.
#[derive(Default)]
pub(crate) struct Places {
    /// What the shaders read.
    pub(crate) bytes: Vec<u8>,
    things: Vec<(Ball, u64)>,
    /// How much work each one is, where a box is 1.
    works: Vec<u32>,
    /// Which are still, from when [`Self::tell_still`] says it. Until then none is.
    are_still: Vec<bool>,
    /// Metres that the first ones sway around their places all the time, and nothing for the others.
    sways: Vec<f32>,
    /// Seconds since the game began, for those that sway, over the pictures that share out the work.
    seconds: f32,
    /// Seconds since the last picture.
    ago: f32,
}

impl Places {
    /// `mark` changes with everything that its bytes do not say, such as its pose.
    pub(crate) fn push(&mut self, bytes: &[u8], ball: Ball, mark: u64) {
        let mut hasher = DefaultHasher::new();
        (bytes, mark).hash(&mut hasher);
        self.bytes.extend(bytes);
        self.things.push((ball, hasher.finish()));
        self.works.push(1);
    }

    /// Adds things that are ready, with the bytes and the work of each one.
    /// Each may leave its ball `reach` metres.
    pub(crate) fn extend(
        &mut self,
        bytes: &[u8],
        things: &[(Ball, u64)],
        (work, reach): (u32, f32),
    ) {
        self.bytes.extend(bytes);
        let wider = |ball: &Ball| Ball { radius: ball.radius + reach, ..*ball };
        self.things.extend(things.iter().map(|(ball, mark)| (wider(ball), *mark)));
        self.works.resize(self.things.len(), work);
    }

    /// Says that those from `first` on sway up to `metres` around their places.
    pub(crate) fn sway(&mut self, first: usize, metres: f32, (seconds, ago): (f32, f32)) {
        self.sways.truncate(first);
        self.sways.resize(first, 0.0);
        self.sways.resize(self.things.len(), metres);
        self.seconds = seconds;
        self.ago = self.ago.max(ago.abs());
    }

    /// Pixels that a thing sways as `sight` sees it; 0 when nobody sees it move.
    fn sway_in(&self, place: usize, sight: &Sight) -> f32 {
        let metres = self.sways.get(place).copied().filter(|it| *it > 0.0);
        let ball = self.things.get(place).map(|(ball, _)| *ball);
        let pixels = metres.zip(ball).map(|(it, ball)| it * sight.pixels_of_metre(ball));
        pixels.filter(|it| *it > SEEN_SWAY).unwrap_or(0.0).min(MOST_SWAY)
    }

    fn sways_in(&self, place: usize, sight: &Sight) -> bool {
        self.sway_in(place, sight) > 0.0
    }

    /// Says how much work the last one is.
    pub(crate) fn set_work(&mut self, work: u32) {
        if let Some(last) = self.works.last_mut() {
            *last = work;
        }
    }

    /// The ball around each thing, and a number that changes with all that it is.
    pub(crate) fn things(&self) -> impl Iterator<Item = (Ball, u64)> + '_ {
        self.things.iter().copied()
    }

    /// Those that are not still, the same way.
    pub(crate) fn moving(&self) -> impl Iterator<Item = (Ball, u64)> + '_ {
        (0..).zip(self.things()).filter(|(place, _)| !self.is_still(*place)).map(|(_, it)| it)
    }

    /// Whether `sight` sees something that sways.
    pub(crate) fn has_sway_in(&self, sight: &Sight) -> bool {
        (0..self.sways.len()).any(|place| {
            self.sways_in(place, sight) && self.ball(place as u32).is_some_and(|it| sight.sees(it))
        })
    }

    /// `is_still` answers for the number of each thing.
    pub(crate) fn tell_still(&mut self, is_still: impl Fn(u64) -> bool) {
        self.are_still = self.things.iter().map(|(_, mark)| is_still(*mark)).collect();
    }

    pub(crate) fn is_still(&self, place: u32) -> bool {
        self.are_still.get(place as usize) == Some(&true)
    }

    /// The work of all that is still in sight.
    pub(crate) fn still_work(&self, sight: &Sight) -> u32 {
        let all = self.things.iter().zip(&self.works).zip(&self.are_still).enumerate();
        let still = all.filter(|(place, (((ball, _), _), is_still))| {
            **is_still && sight.sees(*ball) && !self.sways_in(*place, sight)
        });
        still.fold(0, |sum, (_, ((_, work), _))| sum.saturating_add(*work))
    }

    pub(crate) fn count(&self) -> u32 {
        u32::try_from(self.things.len()).unwrap_or(u32::MAX)
    }

    /// The things of `range` in sight, with those that follow each other together.
    pub(crate) fn seen(&self, range: Range<u32>, sight: &Sight) -> Vec<Range<u32>> {
        let is_seen = |place: &u32| {
            let place = *place;
            let is_still = || self.is_still(place) && !self.sways_in(place as usize, sight);
            let is_wanted = sight.only_still.is_none_or(|it| it == is_still());
            let ball = self.things.get(place as usize).map(|(ball, _)| *ball);
            is_wanted && ball.is_some_and(|ball| sight.sees(ball))
        };
        together(range.filter(is_seen))
    }

    /// Those of `places` that moved, without what only sways and went too little to be seen.
    pub(crate) fn gone_on(&self, places: Vec<Range<u32>>, sight: &Sight) -> Vec<Range<u32>> {
        let has_gone_on = |place: &u32| {
            let metres = self.sways.get(*place as usize).copied().filter(|it| *it > 0.0);
            let step = metres
                .zip(self.ball(*place))
                .map(|(metres, ball)| metres * SWAY_SPEED * self.ago * sight.pixels_of_metre(ball));
            step.is_none_or(|it| it > SEEN_MOVE)
        };
        together(places.into_iter().flatten().filter(has_gone_on))
    }

    /// The ball around a thing.
    pub(crate) fn ball(&self, place: u32) -> Option<Ball> {
        self.things.get(place as usize).map(|(ball, _)| *ball)
    }

    /// Adds to `hasher` everything in sight.
    pub(crate) fn mark(&self, sight: &Sight, hasher: &mut DefaultHasher) {
        // Those of a group change their order when the camera moves.
        let seen = self.things.iter().enumerate().filter(|(_, (ball, _))| sight.sees(*ball));
        let mut most = 0.0_f32;
        let sum = seen.fold(0_u64, |sum, (place, (_, mark))| {
            most = most.max(self.sway_in(place, sight));
            sum.wrapping_add(*mark)
        });
        // Another number each time that something may have gone on enough. Each map has its own start,
        // so that not all change together.
        let steps = self.seconds * most * SWAY_SPEED / SEEN_STEP + most.fract();
        (sum, steps as u64).hash(hasher);
        // Where what comes next begins.
        u64::MAX.hash(hasher);
    }
}

/// `ago`, or 0 when what sways up to `pixels` has not moved enough since then for the steady picture to
/// need to know it.
pub(crate) fn seen_ago(ago: f32, pixels: f32) -> f32 {
    if pixels * SWAY_SPEED * ago.abs() > SEEN_MOVE { ago } else { 0.0 }
}

/// Joins the places that follow each other.
pub(crate) fn together(places: impl Iterator<Item = u32>) -> Vec<Range<u32>> {
    let mut found: Vec<Range<u32>> = Vec::new();
    for place in places {
        let after = place.saturating_add(1);
        match found.last_mut() {
            Some(last) if last.end == place => last.end = after,
            _ => found.push(place..after),
        }
    }
    found
}

/// A number that changes with `value`.
pub(crate) fn mark_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

impl Ball {
    /// The one around the box of an entity.
    pub(crate) fn around(item: &Item) -> Self {
        Self { middle: item.position.into(), radius: Vec3::from(item.size).length() / 2.0 }
    }

    /// The one around some points.
    pub(crate) fn of(points: &[Vec3]) -> Self {
        let first = points.first().copied().unwrap_or_default();
        let low = points.iter().copied().fold(first, Vec3::min);
        let high = points.iter().copied().fold(first, Vec3::max);
        Self { middle: low.midpoint(high), radius: low.distance(high) / 2.0 }
    }

    pub(crate) fn touches(self, other: Self) -> bool {
        self.middle.distance(other.middle) <= self.radius + other.radius
    }
}

#[cfg(test)]
mod tests {
    use forja_schema::{Camera, Projection};

    use super::*;
    use crate::frame::view_projection;

    #[test]
    fn sees_what_touches_the_picture_and_nothing_else() {
        // Looks along -Z, as far to the sides as forwards.
        let place =
            |projection| Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
        let camera = place(Projection::Perspective { fov_degrees: 90.0 });
        let sight = Sight::new(view_projection(&camera, 1.0), 100);
        let sees =
            |sight: &Sight, x, y, z| sight.sees(Ball { middle: Vec3::new(x, y, z), radius: 1.0 });
        // The edge is at 45 degrees, so a ball leaves it 1.41 metres beyond.
        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            assert!(sees(&sight, x * 11.3, y * 11.3, -10.0), "{x} {y}");
            assert!(!sees(&sight, x * 11.5, y * 11.5, -10.0), "{x} {y}");
        }
        assert!(sees(&sight, 0.0, 0.0, 0.8));
        assert!(!sees(&sight, 0.0, 0.0, 1.0));
        assert!(sees(&sight, 0.0, 0.0, -999.0));
        assert!(!sees(&sight, 0.0, 0.0, -1010.0));
        assert!(sees(&sight, f32::NAN, 0.0, 0.0));
        // Ten metres away the picture is 20 metres high.
        let pixels =
            |sight: &Sight, z, radius| sight.pixels_of_metre(Ball { middle: Vec3::Z * z, radius });
        assert!((pixels(&sight, -11.0, 1.0) - 5.0).abs() < 0.001);
        assert_eq!(pixels(&sight, -1.0, 2.0), f32::INFINITY);

        let camera = place(Projection::Orthographic { height: 4.0 });
        let sight = Sight::new(view_projection(&camera, 1.0), 100);
        assert!(sees(&sight, 2.9, -2.9, -10.0));
        assert!(!sees(&sight, 3.1, 0.0, -10.0));
        assert!((pixels(&sight, -11.0, 1.0) - 25.0).abs() < 0.001);
    }

    #[test]
    fn what_sways_counts_only_where_it_is_seen_to_move() {
        let mark = |side, seconds| {
            let mut places = Places::default();
            places.extend(&[], &[(Ball { middle: Vec3::ZERO, radius: 1.0 }, 7)], (1, 0.5));
            places.tell_still(|_| true);
            places.sway(0, 0.5, (seconds, 1.0 / 60.0));
            // It sees 20 metres.
            let sight = Sight::new(Mat4::from_scale(Vec3::splat(0.1)), side);
            let mut hasher = DefaultHasher::new();
            places.mark(&sight, &mut hasher);
            let gone = places.gone_on(places.seen(0..1, &sight), &sight);
            (hasher.finish(), gone.len(), places.still_work(&sight))
        };
        // Half a metre is a quarter of a pixel, and then 25.
        let (few, many) = (10, 1_000);
        assert_eq!(mark(few, 0.0).0, mark(few, 9.0).0);
        assert_ne!(mark(many, 0.0).0, mark(many, 1.0 / 30.0).0);
        assert_eq!([mark(few, 0.0).1, mark(many, 0.0).1, mark(8 * many, 0.0).1], [0, 0, 1]);
        assert_eq!([mark(few, 0.0).2, mark(many, 0.0).2], [1, 0]);
    }
}
