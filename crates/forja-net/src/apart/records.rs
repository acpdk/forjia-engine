use std::collections::BTreeMap;
use std::sync::OnceLock;

use forja_core::{Body, Vec3};
use forja_schema::Scene;
use miniz_oxide::deflate::compress_to_vec;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::apart::messages::{Number, SURROUNDINGS, Told};
use crate::apart::motion::Motion;
use crate::apart::{LEAVES_AT, is_scenery};
use crate::messages::write;

/// Little is gained by looking longer for what repeats.
const EFFORT: u8 = 4;

/// What the server knows of one entity.
pub(super) struct Record {
    pub(super) number: Number,
    id: String,
    /// As it was last; the one of the scene is still told when the rules removed it.
    body: Body,
    pub(super) is_gone: bool,
    /// Whether it is as in the scene, where nothing moves it.
    pub(super) is_scenery: bool,
    /// Whether who comes near would take it from the scene, if nothing were said.
    pub(super) was_scenery: bool,
    /// Counts what it has been, apart from how it moves.
    pub(super) version: u32,
    pub(super) motion: Motion,
    /// Whether it moved since it was looked at before.
    pub(super) has_moved: bool,
    /// What is told of it, once somebody needs it.
    bytes: OnceLock<Vec<u8>>,
}

/// Every entity by a number, and where each is.
#[derive(Default)]
pub(super) struct Records {
    /// By their numbers.
    of: Vec<Record>,
    /// Where each is in `of`.
    places: BTreeMap<String, usize>,
    /// As in the scene.
    start: BTreeMap<String, Body>,
    last: Number,
    /// Where those that may be told are in `of`.
    cells: Cells<usize>,
}

impl Records {
    pub(super) fn new(scene: &Scene, sight: f32) -> Self {
        let start = scene.entities.iter().map(|entity| (entity.id.clone(), Body::from(entity)));
        let cells = Cells::new(sight * LEAVES_AT);
        Self { start: start.collect(), last: SURROUNDINGS, cells, ..Self::default() }
    }

    /// Notes how every entity is now.
    pub(super) fn look(&mut self, bodies: &BTreeMap<String, Body>) {
        for (id, body) in bodies {
            let known = self.places.get(id).and_then(|place| self.of.get_mut(*place));
            match known {
                Some(record) => record.look(body),
                None => {
                    self.last = self.last.saturating_add(1);
                    let was_scenery = self.start.get(id).is_some_and(is_scenery);
                    let is_scenery = was_scenery && self.start.get(id) == Some(body);
                    self.places.insert(id.clone(), self.of.len());
                    self.of.push(Record {
                        number: self.last,
                        id: id.clone(),
                        body: body.clone(),
                        is_gone: false,
                        is_scenery,
                        was_scenery,
                        version: 1,
                        motion: Motion::of(body),
                        has_moved: true,
                        bytes: OnceLock::new(),
                    });
                }
            }
        }
        if self.of.iter().filter(|record| !record.is_gone).count() > bodies.len() {
            self.of.retain_mut(|record| {
                if !record.is_gone && !bodies.contains_key(&record.id) {
                    record.end();
                }
                !record.is_gone || record.was_scenery
            });
            let places = self.of.iter().enumerate();
            self.places = places.map(|(place, record)| (record.id.clone(), place)).collect();
        }
        let places = self.of.iter().enumerate().filter(|(_, record)| !record.is_scenery);
        self.cells.fill(
            places.map(|(place, record)| {
                (place, record.body.position, record.body.size.length() / 2.0)
            }),
        );
    }

    /// What who is at `place` may have, and how far it is.
    pub(super) fn near(&self, place: Vec3) -> impl Iterator<Item = (&Record, f32)> {
        let near = self.cells.around(place);
        near.filter_map(|(place, far)| Some((self.of.get(place)?, far)))
    }

    /// What an entity is, for who has the scene.
    pub(super) fn told<'a>(&self, record: &'a Record) -> &'a [u8] {
        record.bytes.get_or_init(|| {
            let base = self.start.get(&record.id).cloned().unwrap_or_default();
            let changes = (!record.is_gone).then(|| changes(&base, &record.body));
            let told = Told { id: record.id.clone(), changes };
            pack(&told)
        })
    }
}

impl Record {
    fn look(&mut self, body: &Body) {
        let motion = Motion::of(body);
        self.has_moved = motion != self.motion;
        self.motion = motion;
        self.is_scenery &= !self.has_moved;
        self.body.position = body.position;
        self.body.rotation = body.rotation;
        self.body.velocity = body.velocity;
        self.body.spin = body.spin;
        if self.is_gone || self.body != *body {
            self.body = body.clone();
            self.is_gone = false;
            self.change();
        }
    }

    fn end(&mut self) {
        self.is_gone = true;
        self.has_moved = false;
        self.change();
    }

    fn change(&mut self) {
        self.is_scenery = false;
        self.version = self.version.saturating_add(1);
        self.bytes = OnceLock::new();
    }
}

pub(super) fn pack(message: &impl Serialize) -> Vec<u8> {
    compress_to_vec(&write(message), EFFORT)
}

/// The fields of `now` that are not as in `base`, without how it moves, as JSON.
fn changes(base: &Body, now: &Body) -> String {
    let mut base = base.clone();
    (base.position, base.rotation) = (now.position, now.rotation);
    (base.velocity, base.spin) = (now.velocity, now.spin);
    only_changes(&base, now).to_string()
}

/// The fields of `now` that `base` does not have equal. What is missing in `now` is null.
pub(super) fn only_changes(base: &impl Serialize, now: &impl Serialize) -> Value {
    let fields = |it: Result<Value, _>| match it {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    let (base, mut now) = (fields(serde_json::to_value(base)), fields(serde_json::to_value(now)));
    for (name, value) in base {
        match now.get(&name) {
            Some(same) if *same == value => drop(now.remove(&name)),
            Some(_) => {}
            None => drop(now.insert(name, Value::Null)),
        }
    }
    Value::Object(now)
}

/// Things by where they are, to find those near a place without looking at all of them.
#[derive(Default)]
pub(super) struct Cells<T> {
    /// How near they are looked for.
    within: f32,
    /// In order.
    of: Vec<([i32; 3], Spot<T>)>,
    /// Too large to be in one cell.
    large: Vec<Spot<T>>,
}

struct Spot<T> {
    thing: T,
    place: Vec3,
    reach: f32,
}

impl<T: Copy + Ord> Cells<T> {
    /// To find what is nearer than `within`.
    pub(super) fn new(within: f32) -> Self {
        Self { within, of: Vec::new(), large: Vec::new() }
    }

    /// Takes each thing with its place and how far it reaches from there.
    pub(super) fn fill(&mut self, things: impl Iterator<Item = (T, Vec3, f32)>) {
        self.of.clear();
        self.large.clear();
        for (thing, place, reach) in things {
            let spot = Spot { thing, place, reach };
            if reach <= self.within / 4.0 {
                self.of.push((self.cell(place), spot));
            } else {
                self.large.push(spot);
            }
        }
        self.of.sort_unstable_by_key(|(cell, spot)| (*cell, spot.thing));
    }

    /// A cell is as large as what is looked for and what reaches from the next one.
    fn cell(&self, place: Vec3) -> [i32; 3] {
        place.to_array().map(|it| (it / (self.within * 1.25)).floor() as i32)
    }

    /// Everything near `place`, and how far it is.
    pub(super) fn around(&self, place: Vec3) -> impl Iterator<Item = (T, f32)> {
        let [x, y, z] = self.cell(place);
        let near = |it: i32| it.saturating_sub(1)..=it.saturating_add(1);
        let rows = near(x).flat_map(move |x| near(y).map(move |y| (x, y)));
        let found = rows.flat_map(move |(x, y)| {
            let (first, last) = ([x, y, z.saturating_sub(1)], [x, y, z.saturating_add(1)]);
            let from = self.of.partition_point(|(cell, _)| *cell < first);
            let rest = self.of.get(from..).unwrap_or_default();
            rest.iter().take_while(move |(cell, _)| *cell <= last).map(|(_, spot)| spot)
        });
        found.chain(&self.large).filter_map(move |spot| {
            let far = (spot.place.distance(place) - spot.reach).max(0.0);
            (far <= self.within).then_some((spot.thing, far))
        })
    }
}
