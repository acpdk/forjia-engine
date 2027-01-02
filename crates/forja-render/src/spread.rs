//! Shares out between pictures what costs the same however few pixels they have: the shadow maps of the sun
//! that are far away, and what rooms reflect. What stops moving ends as if it had not been shared out.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use crate::Item;
use crate::shadows::{MAPS, SIDE, ShadowMap};

/// The most pictures among which it is worth sharing out: at 60 a second, 4 are not seen.
pub const MOST_SPREAD: u32 = 4;

/// Pixels that a map may be from where it should before it cannot wait: a small part of its side.
const FAR: i32 = SIDE as i32 / 32;
/// How different the direction of the sun may be, in each number of the matrix as a share of its scale.
const TURNED: f32 = 0.01;

/// The maps of the sun for one picture, and which of them to draw again if what they show changed.
pub(crate) type SunMaps = [(ShadowMap, bool); MAPS];

/// The maps of the sun that the camera sees. The finest is always new, and the others take turns.
#[derive(Default)]
pub(crate) struct SunTurns {
    pictures: Cell<u32>,
    held: RefCell<Option<[ShadowMap; MAPS]>>,
}

impl SunTurns {
    /// The maps to use now. `is_kept` says if the texture still has the one of a place.
    pub(crate) fn next(
        &self,
        wanted: &[ShadowMap; MAPS],
        spread: u32,
        is_kept: impl Fn(usize) -> bool,
    ) -> SunMaps {
        let picture = self.pictures.get();
        self.pictures.set(picture.wrapping_add(1));
        let held = self.held.take();
        let mut at = 0..MAPS;
        let next = wanted.map(|wanted| {
            let index = at.next().unwrap_or(0);
            let held = held.as_ref().and_then(|held| held.get(index));
            let waits = !is_turn(index, picture, spread) && is_kept(index);
            match held.filter(|held| waits && are_near(held, &wanted)) {
                Some(held) => (*held, false),
                None => (wanted, true),
            }
        });
        self.held.replace(Some(next.map(|(map, _)| map)));
        next
    }

    pub(crate) fn forget(&self) {
        self.held.take();
    }
}

/// Whether the map `index` is drawn in this picture.
fn is_turn(index: usize, picture: u32, spread: u32) -> bool {
    match (spread, index) {
        (..=1, _) | (_, 0) => true,
        (2..=3, 1) => true,
        (2..=3, _) => index % 2 == picture as usize % 2,
        // The second one twice as often as those that are further.
        (_, 1) => picture.is_multiple_of(2),
        (_, _) => picture % 4 == if index == 2 { 1 } else { 3 },
    }
}

/// Whether a map still serves where another is wanted.
fn are_near(held: &ShadowMap, wanted: &ShadowMap) -> bool {
    let is_near = |a: i32, b: i32| a.abs_diff(b) <= FAR.unsigned_abs();
    let ((x, y), (to_x, to_y)) = (held.origin, wanted.origin);
    let (a, b) = (held.matrix, wanted.matrix);
    let mut axes = [(a.x_axis, b.x_axis), (a.y_axis, b.y_axis), (a.z_axis, b.z_axis)].into_iter();
    held.pixel == wanted.pixel
        && is_near(x, to_x)
        && is_near(y, to_y)
        && axes.all(|(a, b)| {
            a.abs_diff_eq(b, TURNED * a.abs().max_element().max(b.abs().max_element()))
        })
}

/// Some of the work of what a room reflects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RoomPart {
    /// The sides to draw.
    pub(crate) sides: Range<usize>,
    /// Whether their light bounces once after them.
    pub(crate) bounces: bool,
    /// Whether it bounces again and is joined, which is when the room has something new to show.
    pub(crate) is_last: bool,
}

const fn part(sides: Range<usize>, bounces: bool, is_last: bool) -> RoomPart {
    RoomPart { sides, bounces, is_last }
}

/// The work of a room in as many parts as `spread`. Each takes about as long as the others in a room with
/// many things; with a few, the bounces take longer.
fn parts_of(spread: u32) -> &'static [RoomPart] {
    const WHOLE: &[RoomPart] = &[part(0..6, true, true)];
    const HALVES: &[RoomPart] = &[part(0..6, true, false), part(0..0, false, true)];
    const QUARTERS: &[RoomPart] = &[
        part(0..3, false, false),
        part(3..6, false, false),
        part(0..0, true, false),
        part(0..0, false, true),
    ];
    match spread {
        ..=1 => WHOLE,
        2..=3 => HALVES,
        _ => QUARTERS,
    }
}

/// What rooms reflect. Only one is half done, because they share where their sides are drawn.
#[derive(Default)]
pub(crate) struct RoomTurns {
    /// For each room, where it was and what it has or will have when it is done.
    rooms: RefCell<Vec<(Item, Option<u64>)>>,
    half_done: Cell<Option<HalfDone>>,
    last: Cell<usize>,
    /// The number of the flames that each room shows, or nothing while what is behind them is new.
    flames: RefCell<Vec<Option<u64>>>,
}

#[derive(Clone, Copy)]
struct HalfDone {
    room: usize,
    mark: u64,
    next: usize,
    parts: &'static [RoomPart],
    /// Whether its sides show different moments.
    is_mixed: bool,
}

impl RoomTurns {
    /// The rooms to draw now, whole or in part, in order. `rooms` says where each one is and a number that
    /// changes with what it shows.
    pub(crate) fn next(&self, rooms: &[(Item, u64)], spread: u32) -> Vec<(usize, RoomPart)> {
        let mut known = self.rooms.borrow_mut();
        known.truncate(rooms.len());
        let mut due = Vec::new();
        for (index, (room, mark)) in rooms.iter().enumerate() {
            let is_same = known.get(index).is_some_and(|(before, _)| is_same_place(before, room));
            let has_it = known.get(index).is_some_and(|(_, before)| *before == Some(*mark));
            if is_same && (has_it || spread > 1) {
                continue;
            }
            // What another place or nothing shows cannot wait.
            due.extend(parts_of(1).iter().map(|part| (index, part.clone())));
            let now = (*room, Some(*mark));
            match known.get_mut(index) {
                Some(before) => *before = now,
                None => known.push(now),
            }
        }
        if let Some(half) = self.half_done.get()
            && (!due.is_empty() || half.room >= rooms.len())
        {
            // Its sides were written over.
            self.half_done.set(None);
            if let Some((_, mark)) = known.get_mut(half.room)
                && !due.iter().any(|(room, _)| *room == half.room)
            {
                *mark = None;
            }
        }
        let needs = |known: &[(Item, Option<u64>)], index: usize| {
            let mark = rooms.get(index).map(|(_, mark)| *mark);
            known.get(index).is_some_and(|(_, before)| *before != mark)
        };
        let half = self.half_done.get().map(|half| half.room);
        let is_needed = |index: &usize| needs(&known, *index) || half == Some(*index);
        // As many parts as rooms, so that each one takes as long however many there are.
        for _ in 0..(0..rooms.len()).filter(is_needed).count() {
            let half = self.half_done.get().or_else(|| {
                let after = self.last.get().saturating_add(1);
                let mut order = (after..rooms.len()).chain(0..after.min(rooms.len()));
                let room = order.find(|index| needs(&known, *index))?;
                let mark = rooms.get(room).map(|(_, mark)| *mark)?;
                self.last.set(room);
                Some(HalfDone { room, mark, next: 0, parts: parts_of(spread), is_mixed: false })
            });
            let Some(mut half) = half else { break };
            let Some(part) = half.parts.get(half.next) else { break };
            half.is_mixed |= rooms.get(half.room).is_some_and(|(_, mark)| *mark != half.mark);
            half.next = half.next.saturating_add(1);
            if let Some((_, mark)) = known.get_mut(half.room) {
                *mark = (!part.is_last || !half.is_mixed).then_some(half.mark);
            }
            self.half_done.set((!part.is_last).then_some(half));
            due.push((half.room, part.clone()));
        }
        let mut flames = self.flames.borrow_mut();
        for (room, _) in due.iter().filter(|(_, part)| part.is_last) {
            if let Some(shown) = flames.get_mut(*room) {
                *shown = None;
            }
        }
        due
    }

    /// The rooms whose flames are to be drawn now, after what [`Self::next`] says. `marks` changes with
    /// the flames of each one. Those of a room that is half done wait for the rest of it, because nobody
    /// sees its new sides until then.
    pub(crate) fn flames(&self, marks: &[u64]) -> Vec<usize> {
        let mut shown = self.flames.borrow_mut();
        shown.resize(marks.len(), None);
        let half = self.half_done.get().map(|half| half.room);
        let all = shown.iter_mut().zip(marks).enumerate().filter(|(index, _)| half != Some(*index));
        let due = all.filter_map(|(index, (shown, mark))| {
            (shown.replace(*mark) != Some(*mark)).then_some(index)
        });
        due.collect()
    }

    pub(crate) fn forget(&self) {
        self.rooms.take();
        self.flames.take();
        self.half_done.set(None);
    }
}

fn is_same_place(a: &Item, b: &Item) -> bool {
    (a.position, a.rotation, a.size) == (b.position, b.rotation, b.size)
}

#[cfg(test)]
mod tests {
    use forja_schema::Shape;

    use super::*;

    fn room(x: f32) -> Item {
        let (rotation, size) = ([0.0, 0.0, 0.0, 1.0], [4.0; 3]);
        Item { id: 0, shape: Shape::Box, position: [x, 0.0, 0.0], rotation, size, color: [1.0; 3] }
    }

    fn whole(room: usize) -> (usize, RoomPart) {
        (room, part(0..6, true, true))
    }

    #[test]
    fn a_room_has_each_side_and_each_bounce_once_and_in_order() {
        for spread in [1, 2, MOST_SPREAD] {
            let parts = parts_of(spread);
            assert_eq!(parts.len(), spread as usize);
            let sides: Vec<usize> = parts.iter().flat_map(|part| part.sides.clone()).collect();
            assert_eq!(sides, (0..6).collect::<Vec<_>>(), "{spread}");
            let bounces = parts.iter().position(|part| part.bounces).unwrap();
            assert!(parts[bounces + 1..].iter().all(|it| it.sides.is_empty() && !it.bounces));
            let last = parts.iter().position(|part| part.is_last);
            assert_eq!(last, parts.len().checked_sub(1), "{spread}");
        }
    }

    #[test]
    fn rooms_take_turns_and_one_seen_for_the_first_time_does_not_wait() {
        let turns = RoomTurns::default();
        let rooms = |mark: u64| [(room(0.0), mark), (room(9.0), mark)];
        assert_eq!(turns.next(&rooms(1), 4), [whole(0), whole(1)]);
        assert_eq!(turns.next(&rooms(1), 4), []);
        let mut done = [0; 2];
        for mark in 2..18 {
            let due = turns.next(&rooms(mark), 4);
            assert_eq!(due.len(), 2, "as many parts as rooms");
            for (room, part) in due {
                done[room] += u32::from(part.is_last);
            }
        }
        assert_eq!(done, [4, 4]);
        let moved = [(room(0.0), 18), (room(5.0), 18)];
        assert_eq!(turns.next(&moved, 4)[0], whole(1), "another room is in its place");
    }

    #[test]
    fn a_room_ends_with_all_its_sides_of_the_last_moment() {
        // It also changes and goes back while it is half done.
        for marks in [vec![2], vec![2, 3], vec![2, 3, 2], vec![2, 3, 4, 5, 6]] {
            let turns = RoomTurns::default();
            turns.next(&[(room(0.0), 1)], 4);
            let (mut sides, mut shown) = ([1; 6], [1; 6]);
            let last = *marks.last().unwrap();
            for mark in marks.iter().copied().chain([last; 9]) {
                for (_, part) in turns.next(&[(room(0.0), mark)], 4) {
                    sides[part.sides].fill(mark);
                    if part.is_last {
                        shown = sides;
                    }
                }
            }
            assert_eq!(shown, [last; 6], "{marks:?}");
            assert_eq!(turns.next(&[(room(0.0), last)], 4), [], "and it is not drawn again");
        }
    }

    #[test]
    fn flames_are_drawn_again_alone_and_after_what_is_behind_them() {
        let turns = RoomTurns::default();
        let rooms = |mark: u64| [(room(0.0), 1), (room(9.0), mark)];
        turns.next(&rooms(1), 4);
        assert_eq!(turns.flames(&[0, 5]), [0, 1], "what each room sees is new");
        assert_eq!(turns.next(&rooms(1), 4), []);
        assert!(turns.flames(&[0, 5]).is_empty());
        assert_eq!(turns.flames(&[0, 6]), [1], "only they changed");
        // While a room is half done nobody sees its new sides, so its flames wait for the last part.
        loop {
            let due = turns.next(&rooms(2), 4);
            let is_last = due.iter().any(|(_, part)| part.is_last);
            assert_eq!(turns.flames(&[0, 6]), if is_last { vec![1] } else { vec![] });
            if is_last {
                break;
            }
        }
    }

    #[test]
    fn the_far_maps_of_the_sun_take_turns() {
        let map =
            |x| ShadowMap { matrix: glam::Mat4::IDENTITY, pixel: 1.0, origin: (x, 0), soft: 0.0 };
        for (spread, most) in [(1, 4), (2, 3), (4, 2)] {
            let turns = SunTurns::default();
            let next = |x, is_kept: bool| turns.next(&[map(x); MAPS], spread, |_| is_kept);
            assert!(next(0, false).iter().all(|(_, is_new)| *is_new));
            let mut drawn = [0; MAPS];
            for x in 1..9 {
                let maps = next(x, true);
                assert_eq!(maps.iter().filter(|(_, is_new)| *is_new).count(), most);
                for (count, (map, is_new)) in drawn.iter_mut().zip(maps) {
                    *count += u32::from(is_new);
                    assert!((x - map.origin.0) < 4 && is_new == (map.origin.0 == x));
                }
            }
            assert!(drawn[0] == 8 && drawn.iter().all(|count| *count >= 2), "{drawn:?}");
            assert!(next(200, true).iter().all(|(_, is_new)| *is_new), "the camera jumped");
        }
    }
}
