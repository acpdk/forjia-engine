#![allow(
    clippy::arithmetic_side_effects,
    reason = "a light has at most 4,096 cubes, which `PreparedLight::from_bytes` checks"
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use forja_schema::Shape;
use glam::{IVec3, Quat, UVec3, Vec3};

use crate::frame::to_bytes;
use crate::summed::{Adder, create, words};
use crate::{Frame, Item, PreparedLight, PreparedThing};

/// Places that each picture computes, so that what moves always takes about as long.
const PLACES_IN_A_PICTURE: usize = 8192;
/// Most things that change the light. Those that are nearest to the camera go first.
const MOST: usize = 128;
/// Metres of the longest side of a thing whose change nobody would see.
const SMALL: f32 = 0.1;
/// Metres so near to where a thing was that it is still there, and the cosine of half of the angle.
const SAME_PLACE: f32 = 0.02;
const SAME_TURN: f32 = 0.9999;
/// What models and materials send back of the light, as most surfaces do, because their own colours are
/// in images.
const USUAL_COLOR: f32 = 0.4;
/// A side without any place near it, as in `arrived.wgsl`.
const NOWHERE: u32 = u32::MAX;
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

/// What was not there when the light was computed, and what it changes in the places near it.
pub(crate) struct Arrivals {
    /// Where things were.
    known: BTreeMap<u64, PreparedThing>,
    /// What the light follows as it moves, such as doors.
    followed: BTreeSet<u64>,
    places: Vec<Vec3>,
    /// For each place, a bit for each direction of the sun that arrives there.
    sunny: Vec<u32>,
    /// Whether each place is inside of something.
    is_buried: Vec<bool>,
    cubes: Vec<Cube>,
    /// The cubes that have each place.
    cubes_of: Vec<Vec<u32>>,
    spots: wgpu::Buffer,
    pub(crate) changes: wgpu::Buffer,
    state: RefCell<State>,
}

struct Cube {
    low: Vec3,
    side: f32,
    places: [u32; 125],
}

#[derive(Default)]
struct State {
    things: Vec<Arrived>,
    /// The places that something reaches, or did when they were last computed.
    changed: Vec<bool>,
    /// Those that are not computed yet.
    due: Vec<u32>,
    turn: u32,
}

/// One of those things.
#[derive(Clone, Copy, PartialEq)]
struct Arrived {
    middle: Vec3,
    turn: Quat,
    half: Vec3,
    is_round: bool,
    color: Vec3,
}

impl Arrivals {
    pub(crate) fn new(device: &wgpu::Device, light: &PreparedLight) -> Self {
        let count = light.places as usize;
        let mut places = vec![Vec3::ZERO; count];
        let mut cubes_of = vec![Vec::new(); count];
        let mut cubes = Vec::new();
        for (level, all) in light.levels.iter().enumerate() {
            let cell = light.coarsest / (1_u32 << level) as f32;
            for (at, number) in all {
                let Some(its) = light.cubes.get(*number as usize) else { continue };
                let low = IVec3::from(*at).as_vec3() * 4.0 * cell;
                for (index, place) in (0_i32..).zip(its) {
                    let inside = IVec3::new(index % 5, index / 5 % 5, index / 25);
                    let place = *place as usize;
                    if let Some(it) = places.get_mut(place) {
                        *it = low + inside.as_vec3() * cell;
                    }
                    if let Some(it) = cubes_of.get_mut(place) {
                        it.push(*number);
                    }
                }
                cubes.push(Cube { low, side: cell * 4.0, places: *its });
            }
        }
        let spots = places.iter().zip(&light.below);
        let mut spots: Vec<f32> = spots.flat_map(|(it, far)| it.extend(*far).to_array()).collect();
        // An empty buffer cannot be bound.
        spots.resize(spots.len().max(4), 0.0);
        let storage = wgpu::BufferUsages::STORAGE;
        Self {
            known: light.things.iter().map(|it| (it.id, *it)).collect(),
            followed: light.poses.iter().map(|it| it.id).collect(),
            spots: create(device, &to_bytes(&spots), storage),
            // They are zeros.
            changes: create(device, &vec![0; count.max(1) * 48], storage),
            state: RefCell::new(State { changed: vec![false; count], ..State::default() }),
            places,
            sunny: light.sunny.clone(),
            is_buried: light.below.iter().map(|it| *it <= 0.0).collect(),
            cubes,
            cubes_of,
        }
    }

    /// Looks at what is there now, and says whether something is due. `is_lit_again` when the light itself
    /// changed.
    pub(crate) fn look(&self, frame: &Frame, is_lit_again: bool) -> bool {
        let things = self.arrived(frame);
        let state = &mut *self.state.borrow_mut();
        let sun = sun_of(frame);
        if state.things != things || (is_lit_again && state.changed.contains(&true)) {
            let mut due = state.changed.clone();
            self.add_reached(&things, sun, &mut due);
            state.due = (0..).zip(due).filter(|it| it.1).map(|it| it.0).collect();
            state.things = things;
        }
        !state.due.is_empty()
    }

    /// Computes some of what is due, or all of it in a picture alone, and gives the cubes that have it.
    pub(crate) fn change(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::ComputePass<'_>,
        adder: &Adder,
        sums: &wgpu::Buffer,
        suns: &[f32],
        (frame, is_alone): (&Frame, bool),
    ) -> Vec<u32> {
        let state = &mut *self.state.borrow_mut();
        let sun = sun_of(frame);
        if state.due.is_empty() {
            return Vec::new();
        }
        // The turns are spread, so that no part of the picture waits more than the rest.
        let turns = if is_alone { 1 } else { state.due.len().div_ceil(PLACES_IN_A_PICTURE) as u32 };
        state.turn = state.turn.wrapping_add(1);
        let turn = state.turn;
        let (now, later) =
            state.due.iter().partition(|it| it.wrapping_add(turn).is_multiple_of(turns));
        let now: Vec<u32> = now;
        state.due = later;
        let mut cubes = Vec::new();
        for place in &now {
            let index = *place as usize;
            let at = self.places.get(index).copied().unwrap_or_default();
            if let Some(it) = state.changed.get_mut(index) {
                *it = state.things.iter().any(|it| it.reaches(at, 0.0, sun));
            }
            cubes.extend(self.cubes_of.get(index).into_iter().flatten().copied());
        }
        if now.is_empty() {
            return cubes;
        }
        let mut numbers = to_bytes(&sun.to_array());
        numbers.extend((state.things.len() as u32).to_le_bytes());
        numbers.extend(to_bytes(&frame.sun.color));
        numbers.extend((now.len() as u32).to_le_bytes());
        let numbers = create(device, &numbers, wgpu::BufferUsages::UNIFORM);
        let mut all: Vec<u8> = state.things.iter().flat_map(|it| self.bytes_of(it, suns)).collect();
        all.resize(all.len().max(BYTES), 0);
        let [all, now_] =
            [&all, &words(&now)].map(|it| create(device, it, wgpu::BufferUsages::STORAGE));
        let resources = [&numbers, &self.spots, sums, &all, &now_, &self.changes];
        let resources: Vec<_> =
            (0..).zip(resources).map(|(index, it)| (index, it.as_entire_binding())).collect();
        let groups = (now.len() as u32).div_ceil(64);
        Adder::run(device, pass, &adder.change, &resources, groups);
        cubes.sort_unstable();
        cubes.dedup();
        cubes
    }

    /// Those of a picture.
    fn arrived(&self, frame: &Frame) -> Vec<Arrived> {
        let groups = frame.groups.iter().map(|it| &it.model);
        let models = frame.models.iter().chain(groups).map(|it| (&it.item, false));
        let coats = frame.coats.iter().map(|it| (&it.item, it.item.shape == Shape::Box));
        let shapes = frame.items.iter().map(|it| (it, it.shape == Shape::Box));
        let eye = Vec3::from(frame.camera.position);
        let mut all: Vec<Arrived> = shapes
            .map(|(it, is_box)| Arrived::new(it, is_box, 1.0))
            .zip(frame.items.iter())
            .chain(
                models.chain(coats).map(|(it, is_box)| (Arrived::new(it, is_box, USUAL_COLOR), it)),
            )
            .filter(|(it, item)| it.half.max_element() * 2.0 > SMALL && !self.is_known(item))
            .map(|(it, _)| it)
            .collect();
        if all.len() > MOST {
            let away = |it: &Arrived| it.middle.distance(eye) - it.half.length();
            all.sort_by(|a, b| away(a).total_cmp(&away(b)));
            all.truncate(MOST);
        }
        all
    }

    /// Whether the light already counts with it there.
    fn is_known(&self, item: &Item) -> bool {
        let is_same = |known: &PreparedThing| {
            let turned = Quat::from_array(known.rotation).dot(Quat::from_array(item.rotation));
            let near = |a: [f32; 3], b: [f32; 3]| Vec3::from(a).distance(b.into()) < SAME_PLACE;
            near(known.position, item.position)
                && near(known.size, item.size)
                && turned.abs() > SAME_TURN
        };
        self.followed.contains(&item.id) || self.known.get(&item.id).is_some_and(is_same)
    }

    /// Adds the places where some of `things` may change the light.
    fn add_reached(&self, things: &[Arrived], sun: Vec3, reached: &mut [bool]) {
        for cube in &self.cubes {
            let half = cube.side / 2.0;
            let (middle, around) = (cube.low + half, half * 3.0_f32.sqrt());
            for thing in things.iter().filter(|it| it.reaches(middle, around, sun)) {
                for place in cube.places.map(|it| it as usize) {
                    let at = self.places.get(place).copied().unwrap_or_default();
                    if let Some(it) = reached.get_mut(place) {
                        *it = *it || thing.reaches(at, 0.0, sun);
                    }
                }
            }
        }
    }

    /// The place that is nearest to a point, in the cell of the smallest cube that has it. One inside of a
    /// wall would have the light of its other side, so the rest go first.
    fn nearest(&self, point: Vec3) -> u32 {
        let has_it = |it: &&Cube| {
            let inside = point - it.low;
            inside.cmpge(Vec3::ZERO).all() && inside.cmple(Vec3::splat(it.side)).all()
        };
        let cube = self.cubes.iter().filter(has_it).min_by(|a, b| a.side.total_cmp(&b.side));
        let Some(cube) = cube else { return NOWHERE };
        let inside = (point - cube.low) / cube.side * 4.0;
        let first = inside.floor().min(Vec3::splat(3.0));
        let corners = (0_u32..8).filter_map(|it| {
            let at = first.as_uvec3() + UVec3::new(it & 1, it >> 1 & 1, it >> 2);
            let place = *cube.places.get((at.x + (at.y + at.z * 5) * 5) as usize)?;
            let is_buried = self.is_buried.get(place as usize).copied().unwrap_or_default();
            Some((is_buried, at.as_vec3().distance_squared(inside), place))
        });
        let best = corners.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        best.map_or(NOWHERE, |it| it.2)
    }

    /// How much of the sun arrives at a place, when each of its directions counts this.
    fn sun_at(&self, place: u32, suns: &[f32]) -> f32 {
        // What is out of the light is under the sky.
        let Some(bits) = self.sunny.get(place as usize) else { return 1.0 };
        (0..).zip(suns).filter(|(index, _)| bits >> index & 1 == 1).map(|it| it.1).sum()
    }

    /// One of them as the shader reads it.
    fn bytes_of(&self, thing: &Arrived, suns: &[f32]) -> Vec<u8> {
        let Arrived { middle, turn, half, is_round, color } = *thing;
        let to_own = turn.conjugate();
        let round = f32::from(u8::from(is_round));
        let numbers =
            [middle.extend(half.length()), to_own.into(), half.extend(round), color.extend(0.0)];
        let mut bytes = to_bytes(&numbers.map(|it| it.to_array()).concat());
        let axes = AXES.into_iter().zip(half.to_array());
        let sides = axes.flat_map(|(axis, half)| [half, -half].map(|way| turn * axis * way));
        let near: Vec<u32> = sides.map(|it| self.nearest(middle + it)).collect();
        bytes.extend(words(&near));
        bytes.resize(BYTES - 32, 0);
        bytes.extend(to_bytes(&near.iter().map(|it| self.sun_at(*it, suns)).collect::<Vec<_>>()));
        bytes.resize(BYTES, 0);
        bytes
    }
}

fn sun_of(frame: &Frame) -> Vec3 {
    Vec3::from(frame.sun.direction).normalize_or(Vec3::Y)
}

/// Of each thing in the shader.
const BYTES: usize = 128;

impl Arrived {
    fn new(item: &Item, is_box: bool, color: f32) -> Self {
        Self {
            middle: item.position.into(),
            turn: Quat::from_array(item.rotation),
            half: Vec3::from(item.size).abs().max(Vec3::splat(0.001)) / 2.0,
            is_round: !is_box,
            color: Vec3::from(item.color).min(Vec3::ONE) * color,
        }
    }

    /// Whether it may change the light of something in a ball: it is seen large from there, or its
    /// shadow is near. As in `arrived.wgsl`.
    fn reaches(&self, middle: Vec3, around: f32, sun: Vec3) -> bool {
        let size = self.half.length();
        let away = middle - self.middle;
        let along = (-away.dot(sun)).clamp(0.0, size * 6.0);
        away.length() < size * 2.5 + around || (away + sun * along).length() < size * 1.5 + around
    }
}
