//! Which things have not moved for a while, whose shadows are kept apart from the rest.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;

use glam::{Mat4, Vec2, Vec3};

use crate::kept::Map;
use crate::sight::{Ball, Places, Sight};

/// Pictures between one time and the next that things become still. All that stopped does it at
/// once, because each time the parts of the maps around them are drawn again.
const PICTURES: u32 = 30;
/// With less work than this in what is still, a map is drawn whole instead of copied. It is a guess:
/// no card has measured it.
const LEAST_WORK: u32 = 32;

/// The things that are where they were some pictures ago, without knowing which entity each one is.
#[derive(Default)]
pub(crate) struct StillThings {
    /// In the order of their marks, which say all of a thing.
    still: RefCell<Vec<(u64, Ball)>>,
    /// The marks of everything when the last ones became still, in order.
    last: RefCell<Vec<u64>>,
    pictures: Cell<u32>,
}

impl StillThings {
    /// Says to each of `all` which of its things are still in this picture. Returns where one
    /// becomes still or is no more.
    pub(crate) fn update(&self, all: &mut [&mut Places]) -> Vec<Ball> {
        let mut still = self.still.borrow_mut();
        let pictures = self.pictures.get().saturating_add(1);
        // Nothing was seen before the first picture, and what is in the second too is taken as still, so that
        // a level does not begin with every map whole.
        let is_first = self.last.borrow().is_empty();
        let is_time = pictures >= PICTURES || is_first;
        self.pictures.set(match (is_time, is_first) {
            (true, true) => PICTURES.saturating_sub(1),
            (true, false) => 0,
            _ => pictures,
        });

        let mut are_here = vec![false; still.len()];
        for (_, mark) in all.iter().flat_map(|it| it.things()) {
            if let Ok(place) = still.binary_search_by_key(&mark, |(mark, _)| *mark)
                && let Some(is_here) = are_here.get_mut(place)
            {
                *is_here = true;
            }
        }
        let mut changed = Vec::new();
        let mut are_here = are_here.into_iter();
        still.retain(|(_, ball)| {
            let is_here = are_here.next() == Some(true);
            if !is_here {
                changed.push(*ball);
            }
            is_here
        });
        if is_time {
            let mut now: Vec<(u64, Ball)> =
                all.iter().flat_map(|it| it.things()).map(|(ball, mark)| (mark, ball)).collect();
            now.sort_unstable_by_key(|(mark, _)| *mark);
            now.dedup_by_key(|(mark, _)| *mark);
            let marks = now.iter().map(|(mark, _)| *mark).collect();
            let last = self.last.replace(marks);
            now.retain(|(mark, _)| last.binary_search(mark).is_ok());
            let is_new = |(mark, _): &&(u64, Ball)| {
                still.binary_search_by_key(mark, |(mark, _)| *mark).is_err()
            };
            changed.extend(now.iter().filter(is_new).map(|(_, ball)| *ball));
            *still = now;
        }
        for places in all {
            places.tell_still(|mark| still.binary_search_by_key(&mark, |(it, _)| *it).is_ok());
        }
        changed
    }

    pub(crate) fn forget(&self) {
        self.still.take();
        self.last.take();
        self.pictures.set(0);
    }
}

/// The shadow maps of one texture with only what is still, in another texture that is as large.
#[derive(Default)]
pub(crate) struct StillMaps {
    texture: OnceCell<(wgpu::TextureView, wgpu::BindGroup)>,
    held: RefCell<BTreeMap<(u32, u32), Held>>,
}

/// A map that was wanted, by its corner.
struct Held {
    map: Map,
    /// Whether the texture has it, but for `old`.
    is_drawn: bool,
    /// Where what is still changed since it was drawn.
    old: Vec<Part>,
}

/// How to draw a map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// Everything in it.
    Whole,
    /// First what is still in these parts of the other texture, and then what moves over a copy of
    /// it.
    Copied(Vec<Part>),
}

/// Part of a map, in pixels from its corner: from left to right and from top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) across: (u32, u32),
    pub(crate) down: (u32, u32),
}

impl StillMaps {
    /// Both a place to draw and what reads it. `new` makes them.
    pub(crate) fn texture(
        &self,
        new: impl FnOnce() -> (wgpu::TextureView, wgpu::BindGroup),
    ) -> &(wgpu::TextureView, wgpu::BindGroup) {
        self.texture.get_or_init(new)
    }

    /// Notes where each map sees that what is still changed. Only that is drawn again, so that no picture
    /// takes much longer because something stops or goes.
    pub(crate) fn update(&self, changed: &[Ball]) {
        if changed.is_empty() {
            return;
        }
        for held in self.held.borrow_mut().values_mut().filter(|it| it.is_drawn) {
            let sight = Sight::new(held.map.matrix, held.map.side);
            for ball in changed.iter().filter(|ball| sight.sees(**ball)) {
                add_part(&mut held.old, part_around(&held.map, *ball));
            }
        }
    }

    /// How to draw a map that has changed, with this much work in what is still in it. One that was
    /// not wanted before is not worth to be kept yet: it may be another in the next picture.
    pub(crate) fn way(&self, map: &Map, still: u32) -> Way {
        if still < LEAST_WORK || map.origin.is_none() {
            return Way::Whole;
        }
        let mut held = self.held.borrow_mut();
        let before = held.insert(map.corner, Held { map: *map, is_drawn: false, old: Vec::new() });
        let new = before.as_ref().and_then(|before| parts_new_in(map, before));
        let (Some(before), Some(new)) = (before, new) else {
            let square = |map: &Map| (map.corner, map.side);
            held.retain(|corner, it| {
                *corner == map.corner || !overlap(square(&it.map), square(map))
            });
            return Way::Whole;
        };
        held.insert(map.corner, Held { map: *map, is_drawn: true, old: Vec::new() });
        let whole = Part { across: (0, map.side), down: (0, map.side) };
        Way::Copied(if before.is_drawn { new } else { vec![whole] })
    }

    pub(crate) fn forget(&self) {
        self.held.take();
    }
}

/// The part of a map that may show something of the ball, or all of it when the ball is around its lamp.
fn part_around(map: &Map, ball: Ball) -> Part {
    let side = map.side as f32;
    let (mut low, mut high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    for corner in 0..8_u8 {
        let to = |bit: u8| if corner & bit == 0 { -ball.radius } else { ball.radius };
        let at = ball.middle + Vec3::new(to(1), to(2), to(4));
        let at = map.matrix.mul_vec4(at.extend(1.0));
        if at.w <= 0.0 {
            return Part { across: (0, map.side), down: (0, map.side) };
        }
        let at = Vec2::new(1.0 + at.x / at.w, 1.0 - at.y / at.w) * side / 2.0;
        (low, high) = (low.min(at), high.max(at));
    }
    // A pixel more, for what rounding leaves. What is not a number is 0, and is never seen.
    let span = |low: f32, high: f32| {
        ((low - 1.0).floor().clamp(0.0, side) as u32, (high + 1.0).ceil().clamp(0.0, side) as u32)
    };
    Part { across: span(low.x, high.x), down: span(low.y, high.y) }
}

/// Adds a part to others, as one with those that it touches, so that nothing is drawn twice.
fn add_part(parts: &mut Vec<Part>, mut part: Part) {
    let touch = |a: (u32, u32), b: (u32, u32)| a.0 <= b.1 && b.0 <= a.1;
    let join = |a: (u32, u32), b: (u32, u32)| (a.0.min(b.0), a.1.max(b.1));
    while let Some(place) =
        parts.iter().position(|it| touch(it.across, part.across) && touch(it.down, part.down))
    {
        let other = parts.swap_remove(place);
        part = Part { across: join(other.across, part.across), down: join(other.down, part.down) };
    }
    parts.push(part);
}

/// What `map` sees that the texture does not have, when it moved less than half of its side and is the same
/// but for that.
fn parts_new_in(map: &Map, held: &Held) -> Option<Vec<Part>> {
    let before = &held.map;
    let ((x, y), (old_x, old_y)) = (map.origin?, before.origin?);
    // Without where they are, which is the last number of the first rows.
    let shape = |map: &Map| {
        let mut shape = map.matrix;
        if map.origin != Some((0, 0)) {
            (shape.w_axis.x, shape.w_axis.y) = (0.0, 0.0);
        }
        shape
    };
    if map.side != before.side || shape(map) != shape(before) {
        return None;
    }
    let side = map.side;
    let (right, down) =
        (i64::from(x).saturating_sub(old_x.into()), i64::from(y).saturating_sub(old_y.into()));
    let more = right.unsigned_abs().saturating_add(down.unsigned_abs());
    if more.saturating_mul(2) >= u64::from(side) {
        return None;
    }
    let strip = |by: i64| {
        let wide = u32::try_from(by.unsigned_abs()).unwrap_or(side).min(side);
        if by > 0 { (side.saturating_sub(wide), side) } else { (0, wide) }
    };
    let parts = [
        Part { across: strip(right), down: (0, side) },
        Part { across: (0, side), down: strip(down) },
    ];
    let is_some = |(start, end): (u32, u32)| start < end;
    // What was there before is now as much to the other side.
    let moved = |(from, to): (u32, u32), by: i64| {
        let within = |it: u32| i64::from(it).saturating_sub(by).clamp(0, i64::from(side));
        let within = |it: u32| u32::try_from(within(it)).unwrap_or(0);
        (within(from), within(to))
    };
    let old = held.old.iter();
    let old = old.map(|it| Part { across: moved(it.across, right), down: moved(it.down, down) });
    let parts = parts.into_iter().chain(old);
    Some(parts.filter(|it| is_some(it.across) && is_some(it.down)).collect())
}

/// Where the corner of a map is in the texture of what is still, from the corner of its place. What
/// it saw before stays where it was, and what is new goes on from the other side.
pub(crate) fn start_of(map: &Map) -> (u32, u32) {
    let (x, y) = map.origin.unwrap_or_default();
    let within = |it: i32| {
        let start = i64::from(it).checked_rem_euclid(i64::from(map.side));
        start.and_then(|it| u32::try_from(it).ok()).unwrap_or(0)
    };
    (within(x), within(y))
}

/// A piece of a part that is together in the texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    /// Where the corner of the whole map would be.
    pub(crate) corner: (f32, f32),
    /// Left, top, width and height of the piece in the texture.
    pub(crate) square: [u32; 4],
    /// What it is of the map.
    pub(crate) part: Part,
}

/// Where a part of a map is in the texture, in up to four pieces.
pub(crate) fn pieces_of(map: &Map, part: Part) -> impl Iterator<Item = Piece> {
    let (left, top) = start_of(map);
    let side = map.side;
    // What is before the other side, and what goes on from this one.
    let cut = move |start: u32, (from, to): (u32, u32), corner: u32| {
        let end = side.saturating_sub(start);
        [(from, to.min(end), 0), (from.max(end), to, side)].into_iter().filter_map(
            move |(from, to, back)| {
                let size = to.checked_sub(from).filter(|it| *it > 0)?;
                let first = start.saturating_add(from).saturating_sub(back);
                let whole = corner as f32 + start as f32 - back as f32;
                Some((whole, corner.saturating_add(first), size, (from, to)))
            },
        )
    };
    let (column, row) = map.corner;
    cut(left, part.across, column).flat_map(move |(x, left, width, across)| {
        cut(top, part.down, row).map(move |(y, top, height, down)| Piece {
            corner: (x, y),
            square: [left, top, width, height],
            part: Part { across, down },
        })
    })
}

/// What is seen in a part of a map, and a pixel around it.
pub(crate) fn sight_of(map: &Map, part: Part) -> Sight {
    let side = map.side as f32;
    let span = |(from, to): (u32, u32)| {
        let (from, to) = (from as f32 - 1.0, to as f32 + 1.0);
        // How much it grows until it is as wide as the map, and where its middle is, from -1 to 1.
        (side / (to - from), (from + to) / side - 1.0)
    };
    let ((wide, x), (high, y)) = (span(part.across), span(part.down));
    let near = Mat4::from_scale(Vec3::new(wide, high, 1.0));
    let near = near.mul_mat4(&Mat4::from_translation(Vec3::new(-x, y, 0.0)));
    let near = Sight::new(near.mul_mat4(&map.matrix), map.side);
    Sight::new(map.matrix, map.side).within(&near)
}

type Square = ((u32, u32), u32);

fn overlap((a, a_side): Square, (b, b_side): Square) -> bool {
    let is_before = |a: u32, side, b: u32| a.saturating_add(side) <= b;
    !(is_before(a.0, a_side, b.0)
        || is_before(b.0, b_side, a.0)
        || is_before(a.1, a_side, b.1)
        || is_before(b.1, b_side, a.1))
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    fn places(at: &[f32]) -> Places {
        let mut places = Places::default();
        for x in at {
            let ball = Ball { middle: Vec3::X * *x, radius: 1.0 };
            places.push(&x.to_le_bytes(), ball, 0);
        }
        places
    }

    /// Where something changed in each picture, along x, and what is still in the last one.
    fn show(things: &StillThings, pictures: u32, at: &[f32]) -> (Vec<f32>, Vec<bool>) {
        let mut changed = Vec::new();
        let mut still = Vec::new();
        for _ in 0..pictures {
            let mut places = places(at);
            changed.extend(things.update(&mut [&mut places]).iter().map(|it| it.middle.x));
            still = (0..places.count()).map(|it| places.is_still(it)).collect();
        }
        changed.sort_by(f32::total_cmp);
        (changed, still)
    }

    #[test]
    fn what_stays_becomes_still_and_what_moves_stops_being_it_at_once() {
        let things = StillThings::default();
        // At the beginning two pictures are enough.
        assert_eq!(show(&things, 1, &[1.0]), (vec![], vec![false]));
        assert_eq!(show(&things, 1, &[1.0, 2.0]), (vec![1.0], vec![true, false]));
        assert_eq!(show(&things, PICTURES - 1, &[1.0, 2.0]), (vec![], vec![true, false]));
        assert_eq!(show(&things, 1, &[1.0, 2.0]), (vec![2.0], vec![true; 2]));
        assert_eq!(show(&things, 9, &[1.0, 2.0]), (vec![], vec![true; 2]));
        // Another order or a new thing does not change the others.
        assert_eq!(show(&things, 1, &[5.0, 2.0, 1.0]), (vec![], vec![false, true, true]));
        assert_eq!(show(&things, 1, &[1.0, 3.0]), (vec![2.0], vec![true, false]));
        things.forget();
        assert_eq!(show(&things, 1, &[1.0]), (vec![], vec![false]));
    }

    fn map(corner: (u32, u32), side: u32, x: f32) -> Map {
        let matrix = Mat4::from_translation(Vec3::X * x);
        Map { corner, side, matrix, origin: Some((0, 0)) }
    }

    fn copied(parts: &[[u32; 4]]) -> Way {
        let part = |[left, right, top, bottom]: [u32; 4]| Part {
            across: (left, right),
            down: (top, bottom),
        };
        Way::Copied(parts.iter().copied().map(part).collect())
    }

    #[test]
    fn a_map_is_kept_while_it_and_what_is_still_in_it_are_the_same() {
        let maps = StillMaps::default();
        let way = |map: &Map| maps.way(map, LEAST_WORK);
        let whole = copied(&[[0, 8, 0, 8]]);
        let (left, right) = (map((0, 0), 8, 0.0), map((8, 0), 8, 0.0));
        for map in [&left, &right] {
            assert_eq!(maps.way(map, LEAST_WORK - 1), Way::Whole);
            assert_eq!(way(map), Way::Whole);
            assert_eq!(way(map), whole);
            assert_eq!(way(map), copied(&[]));
            assert_eq!(way(&Map { origin: None, ..*map }), Way::Whole);
            assert_eq!(way(map), copied(&[]));
        }
        // Another lamp.
        assert_eq!(way(&map((0, 0), 8, 1.0)), Way::Whole);
        assert_eq!(way(&left), Way::Whole);
        assert_eq!(way(&right), copied(&[]));
        // Out of what it sees, and then in it.
        maps.update(&[Ball { middle: Vec3::X * 9.0, radius: 1.0 }]);
        assert_eq!(way(&right), copied(&[]));
        maps.update(&[Ball { middle: Vec3::new(0.5, 0.5, 0.0), radius: 0.2 }]);
        assert_eq!(way(&right), copied(&[[4, 8, 0, 4]]));
        assert_eq!(way(&right), copied(&[]));
        // It waits while the map moves.
        maps.update(&[Ball { middle: Vec3::ZERO, radius: 0.1 }]);
        // A larger one takes the place of both.
        assert_eq!(way(&map((0, 0), 16, 0.0)), Way::Whole);
        assert_eq!(way(&right), Way::Whole);
    }

    #[test]
    fn what_changes_in_a_map_is_drawn_once_and_only_where_it_is() {
        let part = |[left, right, top, bottom]: [u32; 4]| Part {
            across: (left, right),
            down: (top, bottom),
        };
        let mut parts = Vec::new();
        for it in [[0, 2, 0, 2], [6, 8, 0, 2], [1, 3, 1, 3]] {
            add_part(&mut parts, part(it));
        }
        assert_eq!(parts, [part([6, 8, 0, 2]), part([0, 3, 0, 3])]);
        add_part(&mut parts, part([3, 6, 0, 1]));
        assert_eq!(parts, [part([0, 8, 0, 3])], "one that joins the others");

        // A lamp that looks along -Z.
        let matrix = glam::camera::rh::proj::directx::perspective(1.5, 1.0, 0.1, 50.0);
        let map = Map { matrix, side: 64, ..map((0, 0), 64, 0.0) };
        let around = |z, radius| part_around(&map, Ball { middle: Vec3::Z * z, radius });
        let Part { across: (left, right), down } = around(-9.0, 1.0);
        assert!(left > 24 && right < 40 && down == (left, right), "{left} {right} {down:?}");
        assert_eq!(around(-1.0, 2.0), part([0, 64, 0, 64]), "the lamp is inside");
    }

    #[test]
    fn a_map_that_moves_only_draws_what_it_did_not_see() {
        let maps = StillMaps::default();
        let at = |x: i32, y: i32| Map {
            origin: Some((x, y)),
            matrix: Mat4::from_translation(Vec3::new(-x as f32, y as f32, 0.0) / 4.0),
            ..map((8, 0), 8, 0.0)
        };
        let way = |x, y| maps.way(&at(x, y), LEAST_WORK);
        assert_eq!(way(5, 5), Way::Whole);
        assert_eq!(way(6, 5), copied(&[[0, 8, 0, 8]]));
        assert_eq!(way(7, 5), copied(&[[7, 8, 0, 8]]));
        assert_eq!(way(5, 6), copied(&[[0, 2, 0, 8], [0, 8, 7, 8]]));
        assert_eq!(way(5, 3), copied(&[[0, 8, 0, 3]]));
        assert_eq!(way(9, 3), Way::Whole, "half of it is new");
        assert_eq!(way(9, 3), copied(&[[0, 8, 0, 8]]));
        // What changed goes with the rest, and what leaves the map is forgotten.
        let middle = at(9, 3).matrix.inverse().transform_point3(Vec3::new(0.0, 0.0, 0.0));
        maps.update(&[Ball { middle, radius: 0.1 }]);
        assert_eq!(way(10, 3), copied(&[[7, 8, 0, 8], [1, 5, 2, 6]]));

        assert_eq!(start_of(&at(-3, 9)), (5, 1));
        let part = Part { across: (2, 6), down: (0, 8) };
        let pieces: Vec<Piece> = pieces_of(&at(-3, 8), part).collect();
        let expected = [
            Piece {
                corner: (13.0, 0.0),
                square: [15, 0, 1, 8],
                part: Part { across: (2, 3), down: (0, 8) },
            },
            Piece {
                corner: (5.0, 0.0),
                square: [8, 0, 3, 8],
                part: Part { across: (3, 6), down: (0, 8) },
            },
        ];
        assert_eq!(pieces, expected);
    }

    #[test]
    fn a_part_sees_only_what_is_in_it() {
        let part = Part { across: (6, 8), down: (0, 4) };
        let sight = sight_of(&map((0, 0), 8, 0.0), part);
        let sees = |x, y| sight.sees(Ball { middle: Vec3::new(x, y, 0.5), radius: 0.0 });
        assert!(sees(0.75, 0.5) && sees(0.3, -0.2), "a pixel more");
        assert!(!sees(0.2, 0.5) && !sees(0.75, -0.3));
    }
}
