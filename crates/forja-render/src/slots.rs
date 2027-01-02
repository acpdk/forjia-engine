//! Which lamps have shadow maps, and of what size, when many lamps ask for them.

use std::cell::RefCell;
use std::collections::BTreeMap;

use glam::Vec3;

use crate::lamp_shadows::LampShadow;
use crate::{Item, PlacedLamp};

/// Places for lamps with maps of the same size, in the texture of all of them.
struct Tier {
    /// The first place, counting as if all the texture had maps of this size.
    first: usize,
    count: usize,
    /// Pixels of a side of each map.
    side: u32,
}

/// The finest first. They fill the texture without touching each other.
const TIERS: [Tier; 3] = [
    Tier { first: 0, count: 4, side: 256 },
    Tier { first: 16, count: 20, side: 128 },
    Tier { first: 150, count: 104, side: 64 },
];
/// Most lamps that get other maps in one picture, besides the first one.
const MAX_MOVES: usize = 4;
/// Lamps of the tiers after the first one that are looked at in each picture: those that got other maps, and
/// the rest in turns. So a picture in which the camera jumps takes no longer.
const TURNS: usize = 8;
/// A lamp keeps its maps until another is this much nearer, for each tier.
const STAYS: f32 = 0.9;

/// The same lamp in every picture: the number of its entity, or its place when it has none.
type Key = (u64, usize);
/// A tier, and a place in it.
type Slot = (usize, usize);

/// The lamps that have maps, from one picture to the next.
#[derive(Default)]
pub(crate) struct Slots(RefCell<State>);

#[derive(Default)]
struct State {
    held: BTreeMap<Key, Held>,
    /// Pictures so far.
    picture: u32,
}

struct Held {
    slot: Slot,
    /// The lamp as it was when its maps were last looked at.
    shown: PlacedLamp,
    /// The picture when that was, or nothing if they are not drawn yet.
    drawn: Option<u32>,
}

/// The lamps of a picture, with those shadows that they have.
pub(crate) struct KeptLamps {
    /// One with maps is where it was when they were looked at, so that both agree.
    pub(crate) lamps: Vec<PlacedLamp>,
    pub(crate) shadows: Vec<Option<LampShadow>>,
    /// Those whose maps must be looked at in this picture.
    pub(crate) due: Vec<LampShadow>,
    /// Whether nothing of before is in the texture.
    pub(crate) is_first: bool,
}

/// A lamp that asks for shadows.
struct Asked<'a> {
    key: Key,
    placed: &'a PlacedLamp,
    distance: f32,
}

impl Slots {
    /// Every lamp gets its maps again in the next picture.
    pub(crate) fn forget(&self) {
        self.0.take();
    }

    /// Shares the maps out, the finest to the lamps that are nearest to `eye` for their reach. The
    /// first picture looks at all of them, and the next ones at some, whatever the scene has.
    pub(crate) fn update(&self, lamps: &[PlacedLamp], eye: Vec3) -> KeptLamps {
        let state = &mut *self.0.borrow_mut();
        state.picture = state.picture.saturating_add(1);
        let keys: Vec<Key> = (0..).zip(lamps).map(|(place, it)| key_of(&it.item, place)).collect();
        let asked = keys.iter().zip(lamps).filter(|(_, it)| it.lamp.shadows);
        let asked = asked.map(|(key, placed)| {
            let tier = state.held.get(key).map_or(TIERS.len(), |held| held.slot.0);
            let stays = (tier..TIERS.len()).fold(1.0, |share, _| share * STAYS);
            let distance = Vec3::from(placed.item.position).distance(eye) / placed.lamp.reach;
            Asked { key: *key, placed, distance: distance * stays }
        });
        let mut asked: Vec<Asked<'_>> = asked.collect();
        asked.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        let ranks: BTreeMap<Key, usize> =
            (0..).zip(&asked).map(|(rank, it)| (it.key, rank)).collect();
        state.held.retain(|key, _| ranks.contains_key(key));
        let is_first = state.held.is_empty();
        state.share_out(&asked, &ranks, is_first);
        let due = state.take_turns(&asked, is_first);
        let kept = keys.iter().zip(lamps).map(|(key, placed)| state.kept(key, placed));
        let (lamps, shadows) = kept.unzip();
        KeptLamps { lamps, shadows, due, is_first }
    }
}

impl State {
    /// Gives a place to those that have none, and a finer one to those that came near.
    fn share_out(&mut self, asked: &[Asked<'_>], ranks: &BTreeMap<Key, usize>, is_first: bool) {
        let mut moves = if is_first { usize::MAX } else { MAX_MOVES };
        for (rank, Asked { key, placed, .. }) in asked.iter().enumerate() {
            let Some(wanted) = tier_of(rank) else { break };
            if moves == 0 {
                break;
            }
            let own = self.held.get(key).map(|held| held.slot);
            let end = own.map_or(TIERS.len(), |(tier, _)| tier);
            if wanted >= end {
                continue;
            }
            let (slot, other) = if let Some(slot) = self.free_slot(wanted, end) {
                (slot, None)
            } else {
                let rank_of = |key: &Key| ranks.get(key).copied().unwrap_or(usize::MAX);
                let there = self.held.iter().filter(|(_, it)| (wanted..end).contains(&it.slot.0));
                let last = there.max_by_key(|(key, _)| rank_of(key));
                let Some((other, held)) = last.filter(|(key, _)| rank_of(key) > rank) else {
                    continue;
                };
                (held.slot, Some(*other))
            };
            if let Some(mut held) = other.and_then(|other| self.held.remove(&other)) {
                // The other one takes the place that this one leaves.
                if let (Some(own), Some(other)) = (own, other) {
                    held.slot = own;
                    held.drawn = None;
                    self.held.insert(other, held);
                    moves = moves.saturating_sub(1);
                }
            }
            self.held.insert(*key, Held { slot, shown: (*placed).clone(), drawn: None });
            moves = moves.saturating_sub(1);
        }
    }

    /// The finest place that nobody has, from one tier to before another.
    fn free_slot(&self, start: usize, end: usize) -> Option<Slot> {
        let tiers = TIERS.iter().enumerate().take(end).skip(start);
        let mut slots = tiers.flat_map(|(tier, it)| (0..it.count).map(move |place| (tier, place)));
        slots.find(|slot| self.held.values().all(|held| held.slot != *slot))
    }

    /// The maps to look at: the new ones, the finest, and some of the others. Those whose lamp
    /// moved go before those that waited longer.
    fn take_turns(&mut self, asked: &[Asked<'_>], is_first: bool) -> Vec<LampShadow> {
        let picture = self.picture;
        let mut turns = TURNS;
        let mut waiting = Vec::new();
        let mut due = Vec::new();
        for Asked { key, placed, .. } in asked {
            let Some(held) = self.held.get(key) else { continue };
            let tier = held.slot.0;
            match held.drawn {
                Some(drawn) if tier > 0 && !is_first => {
                    let waited = picture.saturating_sub(drawn);
                    let weight = if tier == 1 { 4 } else { 1 };
                    let has_moved = !is_same(&held.shown, placed);
                    waiting.push(((has_moved, waited.saturating_mul(weight)), *key, *placed));
                }
                _ => {
                    turns = turns.saturating_sub(usize::from(tier > 0));
                    due.push((*key, *placed));
                }
            }
        }
        waiting.sort_by_key(|(waited, ..)| std::cmp::Reverse(*waited));
        due.extend(waiting.into_iter().take(turns).map(|(_, key, placed)| (key, placed)));
        let mut shadows = Vec::new();
        for (key, placed) in due {
            if let Some(held) = self.held.get_mut(&key) {
                held.shown = placed.clone();
                held.drawn = Some(picture);
                shadows.extend(shadow_of(held));
            }
        }
        shadows
    }

    /// A lamp as its maps show it, with the colour that it has now.
    fn kept(&self, key: &Key, placed: &PlacedLamp) -> (PlacedLamp, Option<LampShadow>) {
        let Some(held) = self.held.get(key) else { return (placed.clone(), None) };
        let mut shown = held.shown.clone();
        shown.lamp.color = placed.lamp.color;
        (shown, shadow_of(held))
    }
}

fn shadow_of(Held { slot: (tier, place), shown, .. }: &Held) -> Option<LampShadow> {
    let tier = TIERS.get(*tier)?;
    Some(LampShadow::new(shown, tier.first.saturating_add(*place), tier.side))
}

fn key_of(item: &Item, place: usize) -> Key {
    if item.id == 0 { (0, place) } else { (item.id, 0) }
}

/// The tier for a lamp that has this many before it.
fn tier_of(rank: usize) -> Option<usize> {
    let ends = TIERS.iter().scan(0_usize, |sum, tier| {
        *sum = sum.saturating_add(tier.count);
        Some(*sum)
    });
    ends.into_iter().position(|end| rank < end)
}

/// Whether the maps of two lamps show the same place. Their colours do not matter.
fn is_same(a: &PlacedLamp, b: &PlacedLamp) -> bool {
    let numbers =
        |it: &PlacedLamp| (it.item.position, it.item.rotation, it.item.size, it.lamp.reach);
    numbers(a) == numbers(b)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use forja_schema::{Lamp, Shape};

    use super::*;
    use crate::lamp_shadows::SIZE;

    fn lamp(id: u64, x: f32) -> PlacedLamp {
        let (rotation, size, color) = ([0.0, 0.0, 0.0, 1.0], [0.0; 3], [1.0; 3]);
        let item = Item { id, shape: Shape::Box, position: [x, 0.0, 0.0], rotation, size, color };
        PlacedLamp { lamp: Lamp { color, reach: 5.0, shadows: true, ..Lamp::default() }, item }
    }

    /// One each metre, from 1.
    fn row(count: u8) -> Vec<PlacedLamp> {
        (1..=count).map(|it| lamp(it.into(), it.into())).collect()
    }

    fn sides(kept: &KeptLamps) -> Vec<u32> {
        kept.shadows.iter().map(|it| it.as_ref().map_or(0, |it| it.side)).collect()
    }

    #[test]
    fn the_nearest_lamps_have_the_finest_maps_and_none_shares_its_pixels() {
        let kept = Slots::default().update(&row(200), Vec3::ZERO);
        let expected: Vec<u32> = [(4, 256), (20, 128), (104, 64), (72, 0)]
            .iter()
            .flat_map(|(n, it)| vec![*it; *n])
            .collect();
        assert_eq!(sides(&kept), expected);
        assert_eq!(kept.due.len(), 128);
        // Squares of 64 pixels.
        let mut taken = BTreeSet::new();
        for shadow in kept.shadows.iter().flatten() {
            for (left, top) in shadow.maps.iter().map(|it| it.corner) {
                assert!(left + shadow.side <= SIZE.0 && top + shadow.side <= SIZE.1);
                for x in (left..left + shadow.side).step_by(64) {
                    let squares = (top..top + shadow.side).step_by(64).map(|y| (x, y));
                    squares.for_each(|it| assert!(taken.insert(it), "{it:?}"));
                }
            }
        }
    }

    #[test]
    fn a_picture_looks_at_a_few_maps_and_in_the_end_at_all() {
        let slots = Slots::default();
        let mut lamps = row(200);
        slots.update(&lamps, Vec3::ZERO);
        // The camera goes to the other end, and every lamp moves.
        let mut pictures = 0;
        let far = Vec3::X * 200.0;
        loop {
            lamps.iter_mut().for_each(|it| it.item.position[1] += 0.001);
            let kept = slots.update(&lamps, far);
            assert!(kept.due.len() <= 4 + TURNS, "{}", kept.due.len());
            let sides = sides(&kept);
            if sides[196..] == [256; 4] && sides[72..].iter().all(|it| *it > 0) {
                break;
            }
            pictures += 1;
            assert!(pictures < 100, "{sides:?}");
        }
        // When nothing moves, nobody waits for ever.
        let mut looked = BTreeSet::new();
        for _ in 0..30 {
            let due = slots.update(&lamps, far).due;
            looked.extend(due.iter().map(|it| it.maps[0].corner));
        }
        assert_eq!(looked.len(), 128);
    }

    #[test]
    fn a_lamp_keeps_its_maps_while_the_camera_moves_a_little() {
        let slots = Slots::default();
        let lamps = row(40);
        let first = sides(&slots.update(&lamps, Vec3::ZERO));
        for step in 0..20_u8 {
            let eye = Vec3::X * f32::from(step % 2) * 0.3;
            assert_eq!(sides(&slots.update(&lamps, eye)), first);
        }
    }

    #[test]
    fn a_lamp_that_waits_is_where_its_maps_were_drawn_with_the_colour_of_now() {
        let slots = Slots::default();
        let mut lamps = row(128);
        slots.update(&lamps, Vec3::ZERO);
        for it in &mut lamps {
            it.item.position[1] = 0.5;
            it.lamp.color = [0.2; 3];
        }
        let kept = slots.update(&lamps, Vec3::ZERO);
        let moved = kept.lamps.iter().filter(|it| it.item.position[1] == 0.5).count();
        assert_eq!(moved, 4 + TURNS);
        assert!(kept.lamps.iter().all(|it| it.lamp.color == [0.2; 3]));
    }
}
