//! What the walls of a level hide from the camera, so that nothing of it is drawn nor lights. The processor
//! finds it before the picture, without waiting for the graphics card, and the picture is the same.

#![allow(clippy::arithmetic_side_effects, reason = "they are numbers with a point")]

use std::ops::RangeInclusive;

use forja_schema::{FAR_METRES, NEAR_METRES, Shape};
use glam::{DVec3, Mat4, Quat, Vec3, Vec3A};

use crate::Item;
use crate::sight::Ball;

/// Parts of the picture, across and down. A wall counts only in those that it fills.
const COLUMNS: usize = 64;
const ROWS: usize = 36;
/// Most boxes that are looked at, the largest in the picture first.
const MOST_BOXES: usize = 16;
/// A box that takes less than this, as a side of its largest face by the same one and by its distance twice,
/// hides too little to look at it.
const LEAST_SEEN: f32 = 0.01;
/// Metres that a box counts as smaller on each side, more than what rounding may move it.
const SMALLER: f32 = 0.001;
/// How much farther than a wall something has to be, as a part of its distance and of all that is seen.
const BEHIND: (f32, f32) = (1.0001, 0.000_001);

/// A value at the left top corner of the picture, and what it changes to the other side of it.
struct Across {
    start: Vec3A,
    right: Vec3A,
    down: Vec3A,
}

/// The first and the last of the parts, across and down.
type Parts = (RangeInclusive<usize>, RangeInclusive<usize>);

/// How far the nearest wall that fills each part of a picture is, from 0 to 1.
pub(crate) struct Hidden {
    depths: Vec<f32>,
    /// From the scene to the picture.
    matrix: Mat4,
    /// Towards where the camera looks, and how far in front of it the centre of the scene is.
    forwards: (Vec3, f32),
}

impl Hidden {
    /// Nothing when no box hides anything. `boxes` have to be solid, and drawn in the same picture.
    pub(crate) fn new<'a>(matrix: Mat4, boxes: impl Iterator<Item = &'a Item>) -> Option<Self> {
        let back = matrix.as_dmat4().inverse();
        let place = |x: f64, y: f64, z: f64| back.project_point3(DVec3::new(x, y, z));
        let (near, far) = (across(&place, 0.0), across(&place, 1.0));
        let eye = place(0.0, 0.0, 0.0).as_vec3();
        let forwards = (place(0.0, 0.0, 1.0).as_vec3() - eye).normalize_or_zero();
        let forwards = (forwards, NEAR_METRES - forwards.dot(eye));
        // What is so near may be cut open, because nothing nearer than here is drawn.
        let open = near.start.distance(eye.into());
        let mut seen: Vec<(f32, &Item)> = boxes
            .filter(|it| it.shape == Shape::Box)
            .filter_map(|it| Some((size_from((eye, open), forwards, it)?, it)))
            .filter(|(size, _)| *size > LEAST_SEEN)
            .collect();
        seen.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        let depths = vec![f32::INFINITY; COLUMNS.saturating_mul(ROWS)];
        let mut hidden = Self { depths, matrix, forwards };
        for (_, item) in seen.into_iter().take(MOST_BOXES) {
            if !hidden.hides(Ball::around(item)) {
                hidden.add(item, &near, &far);
            }
        }
        hidden.depths.iter().any(|it| it.is_finite()).then_some(hidden)
    }

    /// Adds a wall where it fills a whole part. Where a line from the camera goes into a box is never farther
    /// inside a part than at one of its corners, because a box has no hollows.
    fn add(&mut self, item: &Item, near: &Across, far: &Across) {
        let turn = Quat::from_array(item.rotation).inverse();
        let half = Vec3A::from(item.size) / 2.0 - SMALLER;
        if half.min_element() <= 0.0 {
            return;
        }
        let middle = Vec3A::from(item.position);
        let own = |it: &Across, from: Vec3A| Across {
            start: turn * (it.start - from),
            right: turn * it.right / COLUMNS as f32,
            down: turn * it.down / ROWS as f32,
        };
        let (start, end) = (own(near, middle), own(far, middle));
        let enters = |column: usize, row: usize| {
            let (column, row) = (column as f32, row as f32);
            let from = start.start + start.right * column + start.down * row;
            let way = (end.start + end.right * column + end.down * row - from).recip();
            let (a, b) = ((-half - from) * way, (half - from) * way);
            let (enter, leave) = (a.min(b).max_element(), a.max(b).min_element());
            // What is not a number hides nothing.
            if enter > 0.0 && enter <= leave { enter } else { f32::INFINITY }
        };
        let (columns, rows) = self.parts_of(item);
        let line = |row: usize, to: &mut [f32]| {
            for (column, enter) in to.iter_mut().enumerate() {
                *enter = enters(columns.start().saturating_add(column), row);
            }
        };
        let count = columns.end().saturating_sub(*columns.start()).saturating_add(2);
        let (mut above, mut below) = (vec![0.0; count], vec![0.0; count]);
        line(*rows.start(), &mut above);
        for row in rows {
            line(row.saturating_add(1), &mut below);
            let start = row.saturating_mul(COLUMNS).saturating_add(*columns.start());
            let corners = above.windows(2).zip(below.windows(2));
            for (depth, (above, below)) in self.depths.iter_mut().skip(start).zip(corners) {
                let farthest = above.iter().chain(below).copied().fold(0.0, f32::max);
                *depth = depth.min(farthest);
            }
            std::mem::swap(&mut above, &mut below);
        }
    }

    /// The parts that a box may take: all if some of it is beside or behind the camera.
    fn parts_of(&self, item: &Item) -> Parts {
        let turn = Quat::from_array(item.rotation);
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for corner in 0..8_u8 {
            let side = |bit: u8| if corner & bit == 0 { -0.5 } else { 0.5 };
            let own = Vec3::from(item.size) * Vec3::new(side(1), side(2), side(4));
            let clip = self.matrix * (Vec3::from(item.position) + turn * own).extend(1.0);
            if clip.w < NEAR_METRES {
                return (0..=COLUMNS.saturating_sub(1), 0..=ROWS.saturating_sub(1));
            }
            let place = clip.truncate() / clip.w;
            (low, high) = (low.min(place), high.max(place));
        }
        (part(low.x, COLUMNS)..=part(high.x, COLUMNS), part(-high.y, ROWS)..=part(-low.y, ROWS))
    }

    /// Whether a wall hides all of the ball. What is out of the picture is not hidden.
    pub(crate) fn hides(&self, ball: Ball) -> bool {
        let (forwards, start) = self.forwards;
        let nearest = forwards.dot(ball.middle) + start - ball.radius;
        let nearest = (nearest - NEAR_METRES) / (FAR_METRES - NEAR_METRES);
        // So is what is not a number.
        if !(nearest > 0.0 && ball.radius >= 0.0) {
            return false;
        }
        let is_before = |depth: &f32| depth * BEHIND.0 + BEHIND.1 < nearest;
        // Most things are not behind a wall, and their middle alone already says it.
        let clip = self.matrix * ball.middle.extend(1.0);
        let (column, row) = (part(clip.x / clip.w, COLUMNS), part(-clip.y / clip.w, ROWS));
        let middle = self.depths.get(row.saturating_mul(COLUMNS).saturating_add(column));
        if !middle.is_some_and(is_before) {
            return false;
        }
        let side = |row: usize| {
            let (toward, start) = (self.matrix.row(row).truncate(), self.matrix.row(row).w);
            (toward.dot(ball.middle) + start, toward.length() * ball.radius)
        };
        let ((x, wide), (y, high), (w, deep)) = (side(0), side(1), side(3));
        let (closest, farthest) = (w - deep, w + deep);
        if closest <= 0.0 {
            return false;
        }
        let least = |it: f32| (it / closest).min(it / farthest);
        let most = |it: f32| (it / closest).max(it / farthest);
        let columns = part(least(x - wide), COLUMNS)..=part(most(x + wide), COLUMNS);
        let rows = part(-most(y + high), ROWS)..=part(-least(y - high), ROWS);
        rows.into_iter().all(|row| {
            let start = row.saturating_mul(COLUMNS);
            let depths = self.depths.get(start..start.saturating_add(COLUMNS));
            let depths = depths.and_then(|it| it.get(columns.clone()));
            depths.is_some_and(|it| it.iter().all(is_before))
        })
    }
}

/// Which of the parts along a side has a place from -1 to 1. What is outside goes to the edge.
fn part(place: f32, count: usize) -> usize {
    // Conversions stay within the range of the number.
    (((place * 0.5 + 0.5) * count as f32) as usize).min(count.saturating_sub(1))
}

/// All the places of the picture that are as far as `z`.
fn across(place: &impl Fn(f64, f64, f64) -> DVec3, z: f64) -> Across {
    let start = place(-1.0, 1.0, z);
    Across {
        start: start.as_vec3a(),
        right: (place(1.0, 1.0, z) - start).as_vec3a(),
        down: (place(-1.0, -1.0, z) - start).as_vec3a(),
    }
}

/// About how much of what is around `eye` a box takes. Nothing if the place where the picture begins, which
/// goes `open` metres to its corners, may cut it: what is there is not drawn.
fn size_from((eye, open): (Vec3, f32), (toward, start): (Vec3, f32), item: &Item) -> Option<f32> {
    let half = Vec3::from(item.size) / 2.0;
    let turn = Quat::from_array(item.rotation).inverse();
    let middle = Vec3::from(item.position);
    let away = ((turn * (eye - middle)).abs() - half).max(Vec3::ZERO).length_squared();
    let nearest = toward.dot(middle) + start - (turn * toward).abs().dot(half);
    let size = half * 2.0;
    let face = (size.x * size.y).max(size.y * size.z).max(size.z * size.x);
    let is_whole = away > open * open || (away > 0.0 && nearest > 2.0 * NEAR_METRES);
    is_whole.then(|| face / away)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

    use forja_schema::{Camera, Projection};

    use super::*;
    use crate::frame::view_projection;

    const PERSPECTIVE: Projection = Projection::Perspective { fov_degrees: 60.0 };

    fn wall(position: [f32; 3], size: [f32; 3], turn: f32) -> Item {
        let rotation = Quat::from_rotation_y(turn).to_array();
        Item { id: 0, shape: Shape::Box, position, rotation, size, color: [1.0; 3] }
    }

    /// From the centre of the scene towards -Z.
    fn seen(projection: Projection, walls: &[Item]) -> Option<Hidden> {
        let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
        Hidden::new(view_projection(&camera, 16.0 / 9.0), walls.iter())
    }

    fn ball(x: f32, y: f32, z: f32, radius: f32) -> Ball {
        Ball { middle: Vec3::new(x, y, z), radius }
    }

    #[test]
    fn a_wall_hides_only_what_is_whole_behind_it() {
        for projection in [PERSPECTIVE, Projection::Orthographic { height: 12.0 }] {
            let hidden = seen(projection, &[wall([0.0, 0.0, -5.0], [6.0, 4.0, 0.2], 0.0)]).unwrap();
            assert!(hidden.hides(ball(0.0, 0.0, -8.0, 1.0)));
            assert!(!hidden.hides(ball(0.0, 0.0, -3.0, 1.0)), "in front");
            assert!(!hidden.hides(ball(0.0, 0.0, -5.5, 1.0)), "through it");
            assert!(!hidden.hides(ball(5.5, 0.0, -8.0, 1.0)), "beside it");
            assert!(!hidden.hides(ball(0.0, 0.0, -8.0, 4.0)), "larger");
            assert!(!hidden.hides(ball(0.0, 0.0, 8.0, 1.0)), "behind the camera");
            assert!(!hidden.hides(ball(f32::NAN, 0.0, -8.0, 1.0)));
        }
    }

    #[test]
    fn what_hides_nothing_is_not_looked_at() {
        let round = Item { shape: Shape::Ball, ..wall([0.0, 0.0, -5.0], [6.0; 3], 0.0) };
        let around = wall([0.0; 3], [4.0; 3], 0.0);
        let small = wall([0.0, 0.0, -50.0], [1.0; 3], 0.0);
        let cut = wall([0.0, 0.0, -0.3], [4.0, 4.0, 0.4], 0.0);
        for item in [round, around, small, cut] {
            assert!(seen(PERSPECTIVE, &[item]).is_none(), "{item:?}");
        }
    }

    /// Looks with lines from the camera at what was said to be hidden.
    #[test]
    fn nothing_that_is_seen_is_hidden() {
        let mut seed = 7_u32;
        let mut dice = |low: f32, high: f32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            low + (high - low) * ((seed >> 8) as f32 / 16_777_216.0)
        };
        let mut found = 0;
        for _ in 0..300 {
            let walls: Vec<Item> = (0..6)
                .map(|_| {
                    let position = [dice(-6.0, 6.0), dice(-3.0, 3.0), dice(-12.0, 0.0)];
                    let size = [dice(0.1, 8.0), dice(0.1, 6.0), dice(0.1, 2.0)];
                    wall(position, size, dice(-3.0, 3.0))
                })
                .collect();
            let Some(hidden) = seen(PERSPECTIVE, &walls) else { continue };
            for _ in 0..100 {
                let radius = dice(0.05, 2.0);
                let ball = ball(dice(-12.0, 12.0), dice(-6.0, 6.0), dice(-25.0, -1.0), radius);
                if !hidden.hides(ball) {
                    continue;
                }
                found += 1;
                for _ in 0..60 {
                    let way = Vec3::new(dice(-1.0, 1.0), dice(-1.0, 1.0), dice(-1.0, 1.0));
                    let end = ball.middle + way.normalize_or_zero() * radius;
                    let clip = hidden.matrix.project_point3(end);
                    if clip.x.abs() > 1.0 || clip.y.abs() > 1.0 {
                        continue;
                    }
                    assert!(walls.iter().any(|it| stops(it, end)), "{ball:?} {end} {walls:?}");
                }
            }
        }
        assert!(found > 1_000, "{found}");
    }

    /// Whether a box is between the centre of the scene and `end`.
    fn stops(item: &Item, end: Vec3) -> bool {
        let turn = Quat::from_array(item.rotation).inverse();
        let (from, way) = (turn * -Vec3::from(item.position), turn * end);
        let half = Vec3::from(item.size) / 2.0;
        let (a, b) = ((-half - from) / way, (half - from) / way);
        let (enter, leave) = (a.min(b).max_element(), a.max(b).min_element());
        enter <= leave && enter > 0.0 && enter < 1.0
    }
}
