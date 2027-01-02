//! The pools: boxes in 2D where substances flow, pile up and push the entities.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use forja_matter::{Form, Kind, Matter, Moving, Place, Point, Turning, Walls};
use forja_schema::{EntityPhysics, Motion, Pool, Scene, Shape, Substance, TileChanges, TileMap};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::{Body, World};

/// Steps of matter in a second. More would not look better, and each one costs.
const STEPS: f32 = 60.0;
/// Most points of a pool; what is poured after that is lost.
const MAX_POINTS: usize = 131_072;

/// What all the pools of the world have.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pools {
    pools: BTreeMap<String, Matter>,
    /// Ticks since matter moved.
    #[serde(default)]
    late: u16,
    /// The speed and the spin that the last step left to each entity that matter moves, with the gravity
    /// of the next. What is missing now was taken by something else, such as the floor.
    #[serde(default)]
    left: BTreeMap<String, (Vec2, f32)>,
    /// Those of the scene. Left out of the hash because nothing changes them.
    #[serde(skip)]
    substances: Arc<BTreeMap<String, Substance>>,
    #[serde(skip)]
    kinds: Arc<(Vec<Kind>, Vec<Turning>)>,
    /// Left out of the hash because it only depends on the maps.
    #[serde(skip)]
    walls: BTreeMap<String, Arc<Shore>>,
    /// The same of the pieces of the maps that fall.
    #[serde(skip)]
    lumps: BTreeMap<String, Lump>,
}

/// A piece of a map as a box that weighs and turns as it does, and the piece it was made of.
#[derive(Clone)]
struct Lump {
    /// Its middle in the entity, before the entity turns.
    middle: Vec2,
    /// The cosine and the sine of how the box is turned in the entity.
    turn: Vec2,
    half: Vec2,
    of: Tiled,
}

/// The walls of a pool, and the maps that they were made of.
struct Shore {
    walls: Walls,
    of: (Place, Vec3, Vec<Tiled>),
}

/// A map that stops what moves.
#[derive(Clone, PartialEq)]
struct Tiled {
    map: String,
    position: Vec3,
    size: Vec3,
    changes: TileChanges,
}

/// What a pool has now, to draw it.
pub struct PoolView<'a> {
    /// The substances of the scene, by name. [`PoolPoint::substance`] is the place of one of them.
    pub substances: &'a Arc<BTreeMap<String, Substance>>,
    /// How many cells it has to the right and up.
    pub cells: [usize; 2],
    points: &'a [Point],
    shore: Option<&'a Shore>,
}

/// A bit of a substance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoolPoint {
    /// Metres from the lower left corner of the pool.
    pub place: Vec2,
    /// Metres per second.
    pub speed: Vec2,
    /// Its place among the substances of the scene, in the order of their names.
    pub substance: u8,
    /// Tells it from the others, and never changes.
    pub mark: u16,
}

impl PoolView<'_> {
    /// Every bit that it has.
    pub fn points(&self) -> impl ExactSizeIterator<Item = PoolPoint> {
        self.points.iter().map(|it| PoolPoint {
            place: it.place,
            speed: it.speed,
            substance: it.kind,
            mark: it.mark,
        })
    }

    /// How many cells each corner of a cell is from the nearest wall, less than 0 inside, row by row
    /// from the bottom, with one more cell on each side. Empty before the first tick.
    pub fn walls(&self) -> &[f32] {
        self.shore.map(|it| it.walls.far()).unwrap_or_default()
    }
}

fn place_of(pool: &Pool, size: Vec3) -> Place {
    let cells = |side: f32| (side / pool.cell).round().max(1.0) as usize;
    Place { size: [cells(size.x), cells(size.y)], cell: pool.cell }
}

/// The lower left corner of an entity.
fn corner_of(body: &Body) -> Vec2 {
    (body.position - body.size / 2.0).truncate()
}

impl Pools {
    pub(crate) fn new(scene: &Scene) -> Self {
        let mut pools = Self::default();
        pools.resume(scene);
        pools
    }

    /// Goes on from a saved game.
    pub(crate) fn resume(&mut self, scene: &Scene) {
        self.substances = Arc::new(scene.substances.clone());
        let number = |name: &str| scene.substances.keys().position(|it| it == name);
        let kinds = scene.substances.values().map(|it| Kind {
            density: it.density,
            friction: it.friction,
            cohesion: it.cohesion,
            viscosity: it.viscosity,
        });
        let turnings = (0_u8..).zip(scene.substances.values()).flat_map(|(from, it)| {
            it.turns_into.iter().filter_map(move |(near, into)| {
                let as_kind = |name| u8::try_from(number(name)?).ok();
                Some(Turning { from, near: as_kind(near)?, into: as_kind(into)? })
            })
        });
        self.kinds = Arc::new((kinds.collect(), turnings.collect()));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pools.is_empty()
    }

    /// Fills the pools that are new, and forgets those that are gone.
    pub(crate) fn start(&mut self, bodies: &BTreeMap<String, Body>) {
        self.pools.retain(|id, _| bodies.get(id).is_some_and(|it| it.pool.is_some()));
        for (id, body) in bodies {
            let Some(pool) = body.pool.as_ref().filter(|_| !self.pools.contains_key(id)) else {
                continue;
            };
            let place = place_of(pool, body.size);
            let mut matter = Matter::default();
            for fill in &pool.fill {
                let Some(kind) = self.number(&fill.substance) else { continue };
                let middle = Vec2::from(fill.position) - corner_of(body);
                let half = Vec2::from(fill.size) / 2.0;
                let is_in = |at: Vec2| (at - middle).abs().cmple(half).all();
                matter.add(&place, (middle - half, middle + half), is_in, (kind, Vec2::ZERO));
            }
            self.pools.insert(id.clone(), matter);
        }
    }

    fn number(&self, name: &str) -> Option<u8> {
        u8::try_from(self.substances.keys().position(|it| it == name)?).ok()
    }

    /// A tick of all of them. They change the speeds of the entities that they push.
    pub(crate) fn advance(
        &mut self,
        seconds: f32,
        gravity: Vec3,
        bodies: &mut BTreeMap<String, Body>,
        maps: &BTreeMap<String, TileMap>,
    ) {
        self.start(bodies);
        if self.pools.is_empty() {
            return;
        }
        // Ticks in a step.
        let ticks = (1.0 / (STEPS * seconds)).round().clamp(1.0, 1000.0) as u16;
        self.late = self.late.saturating_add(1);
        if self.late < ticks {
            return;
        }
        self.late = 0;
        let seconds = seconds * f32::from(ticks);
        let last = std::mem::take(&mut self.left);
        self.find_lumps(bodies, maps);
        for (id, matter) in &mut self.pools {
            let Some(body) = bodies.get(id) else { continue };
            let Some(pool) = &body.pool else { continue };
            let (place, corner) = (place_of(pool, body.size), corner_of(body));
            let is_new = matter.is_new();
            let shore = shore_of(self.walls.get(id), (place, body.position), bodies, maps);
            if self.walls.get(id).is_none_or(|it| !Arc::ptr_eq(it, &shore)) {
                matter.wake();
                self.walls.insert(id.clone(), Arc::clone(&shore));
            }
            if is_new {
                matter.leave(&place, &shore.walls);
            }
            let high = corner + body.size.truncate();
            let mut touched: Vec<(&String, &mut Body, Moving)> = bodies
                .iter_mut()
                .filter_map(|(id, it)| {
                    let mut moving = moving_of(it, self.lumps.get(id), corner)?;
                    if let Some((speed, spin)) = last.get(id) {
                        moving.held = moving.speed - *speed;
                        moving.held_spin = moving.spin - *spin;
                    }
                    let reach = Vec2::splat(it.size.truncate().length() / 2.0);
                    let at = it.position.truncate();
                    let is_near =
                        (at + reach).cmpgt(corner).all() && (at - reach).cmplt(high).all();
                    is_near.then_some((id, it, moving))
                })
                .collect();
            let mut moving: Vec<Moving> = touched.iter().map(|(.., it)| it.clone()).collect();
            let (kinds, turnings) = &*self.kinds;
            let scene = (&place, &shore.walls, kinds.as_slice(), turnings.as_slice());
            matter.step(scene, (seconds, gravity.truncate()), &mut moving);
            for ((id, body, before), after) in touched.iter_mut().zip(moving) {
                /// Smaller pushes would keep awake what rests.
                const LEAST: f32 = 1e-4;
                let push = after.speed - before.speed;
                let twist = after.spin - before.spin;
                if push.length() > LEAST || twist.abs() > LEAST {
                    body.velocity += push.extend(0.0);
                    body.spin.z += twist;
                }
                if after.light > 0.0 {
                    let fall = gravity.truncate() * seconds;
                    self.left.insert(id.clone(), (body.velocity.truncate() + fall, body.spin.z));
                }
            }
        }
    }
}

impl Pools {
    /// Keeps the boxes of the pieces of maps that fall, and makes those of the ones that changed.
    fn find_lumps(&mut self, bodies: &BTreeMap<String, Body>, maps: &BTreeMap<String, TileMap>) {
        let mut before = std::mem::take(&mut self.lumps);
        for (id, body) in bodies {
            let falls = |it: &EntityPhysics| !it.sensor && it.motion == Motion::Dynamic;
            let Some(map) = body.map.as_ref().filter(|_| body.physics.as_ref().is_some_and(falls))
            else {
                continue;
            };
            let is_same = |it: &Lump| {
                let old = &it.of;
                old.map == *map
                    && old.size == body.size
                    && old.changes.window() == body.changed_tiles.window()
                    && old.changes.differences(&body.changed_tiles, map).is_empty()
            };
            let lump = before.remove(id).filter(is_same).or_else(|| Lump::new(body, map, maps));
            if let Some(lump) = lump {
                self.lumps.insert(id.clone(), lump);
            }
        }
    }
}

impl Lump {
    /// Nothing when it has no ground.
    fn new(body: &Body, name: &str, maps: &BTreeMap<String, TileMap>) -> Option<Self> {
        let changes = &body.changed_tiles;
        let map = &*changes.seen(maps.get(name)?);
        let (columns, rows) = map.size();
        let tile = body.size.truncate() / Vec2::new(columns as f32, rows as f32);
        let corner = Vec2::new(-body.size.x, body.size.y) / 2.0;
        let shares: BTreeMap<(usize, usize), f32> = changes
            .shares(name)
            .map(|(row, column, share)| ((usize::from(row), usize::from(column)), share))
            .collect();
        let mut ground = Vec::new();
        for row in 0..rows {
            for column in 0..columns {
                let Some(tile_of) = changes.tile(name, map, column, row) else { continue };
                if map.animation(tile_of).is_none() || map.platforms.contains(tile_of) {
                    continue;
                }
                let share = shares.get(&(row, column)).copied().unwrap_or(1.0);
                let place = Vec2::new(column as f32 + 0.5, -(row as f32 + 0.5));
                ground.push((corner + place * tile, share));
            }
        }
        let count: f32 = ground.iter().map(|(_, share)| share).sum();
        if count <= 0.0 {
            return None;
        }
        let middle = ground.iter().map(|(at, share)| *at * *share).sum::<Vec2>() / count;
        // How far the ground is from the middle, squared, along x, along y and both.
        let mut wide = tile * tile / 12.0;
        let mut across = 0.0;
        for (at, share) in &ground {
            let away = *at - middle;
            wide += away * away * *share / count;
            across += away.x * away.y * *share / count;
        }
        // The box lies along the line in which it is longest.
        let (half_sum, half_less) = ((wide.x + wide.y) / 2.0, (wide.x - wide.y) / 2.0);
        let length = (half_less * half_less + across * across).sqrt();
        let turn = if length > half_sum * 1e-3 {
            // Half of the angle whose cosine is `double`.
            let double = half_less / length;
            let cosine = ((1.0 + double) / 2.0).max(0.0).sqrt();
            let sine = ((1.0 - double) / 2.0).max(0.0).sqrt();
            Vec2::new(cosine, if across < 0.0 { -sine } else { sine })
        } else {
            Vec2::X
        };
        let sides = Vec2::new(half_sum + length, (half_sum - length).max(half_sum * 1e-3));
        let half = Vec2::new((sides.x * 3.0).sqrt(), (sides.y * 3.0).sqrt());
        let area = count * tile.x * tile.y;
        let half = half * (area / (4.0 * half.x * half.y)).sqrt();
        let of = Tiled {
            map: name.to_string(),
            position: body.position,
            size: body.size,
            changes: changes.clone(),
        };
        Some(Self { middle, turn, half, of })
    }
}

/// An entity as a pool sees it; nothing for one that does not stop matter.
fn moving_of(body: &Body, lump: Option<&Lump>, corner: Vec2) -> Option<Moving> {
    let settings: &EntityPhysics = body.physics.as_ref().filter(|it| !it.sensor)?;
    if (body.map.is_some() && lump.is_none()) || body.land.is_some() {
        return None;
    }
    let half = lump.map_or(body.size.truncate() / 2.0, |it| it.half);
    let shape = if lump.is_some() { Shape::Box } else { body.shape };
    let (form, area, gyration) = match shape {
        Shape::Box => (Form::Box(half), 4.0 * half.x * half.y, half.length_squared() / 3.0),
        Shape::Ball => {
            let square = half.x * half.x;
            (Form::Ball(half.x), std::f32::consts::PI * square, square / 2.0)
        }
        Shape::Capsule => {
            let line = (half.y - half.x).max(0.0);
            let area = 4.0 * line * half.x + std::f32::consts::PI * half.x * half.x;
            (Form::Capsule(line, half.x), area, half.length_squared() / 3.0)
        }
    };
    let is_free = settings.motion == Motion::Dynamic;
    let mass = area * settings.density;
    let turn = body.rotation;
    let length = turn.w * turn.w + turn.z * turn.z;
    let turn = if length > 0.0 {
        Vec2::new(turn.w * turn.w - turn.z * turn.z, 2.0 * turn.w * turn.z) / length
    } else {
        Vec2::X
    };
    let is_fixed = settings.motion == Motion::Fixed;
    let turned = |it: Vec2| Vec2::new(turn.x * it.x - turn.y * it.y, turn.y * it.x + turn.x * it.y);
    Some(Moving {
        form,
        // Its speed is the one of its centre of mass.
        place: body.position.truncate() + lump.map_or(Vec2::ZERO, |it| turned(it.middle)) - corner,
        turn: lump.map_or(turn, |it| turned(it.turn)),
        speed: if is_fixed { Vec2::ZERO } else { body.velocity.truncate() },
        spin: if is_fixed { 0.0 } else { body.spin.z },
        held: Vec2::ZERO,
        held_spin: 0.0,
        light: if is_free { 1.0 / mass } else { 0.0 },
        loose: if is_free && settings.turns { 1.0 / (mass * gyration) } else { 0.0 },
    })
}

/// The walls of a pool, made again when a map near it changed. The maps that fall are not walls.
fn shore_of(
    last: Option<&Arc<Shore>>,
    (place, position): (Place, Vec3),
    bodies: &BTreeMap<String, Body>,
    maps: &BTreeMap<String, TileMap>,
) -> Arc<Shore> {
    let is_solid = |it: &&Body| {
        it.physics.as_ref().is_some_and(|it| !it.sensor && it.motion != Motion::Dynamic)
    };
    let tiled = bodies.values().filter(is_solid).filter_map(|it| Some((it, it.map.as_ref()?)));
    let is_same = |last: &Shore| {
        let (before, at, of) = &last.of;
        let mut now = tiled.clone();
        *before == place
            && *at == position
            && of.iter().all(|old| {
                now.next().is_some_and(|(body, map)| {
                    old.map == *map
                        && old.position == body.position
                        && old.size == body.size
                        && old.changes.differences(&body.changed_tiles, map).is_empty()
                })
            })
            && now.next().is_none()
    };
    if let Some(last) = last.filter(|it| is_same(it)) {
        return Arc::clone(last);
    }
    let of: Vec<Tiled> = tiled
        .map(|(body, map)| Tiled {
            map: map.clone(),
            position: body.position,
            size: body.size,
            changes: body.changed_tiles.clone(),
        })
        .collect();
    let corner = position.truncate()
        - Vec2::new(place.size[0] as f32, place.size[1] as f32) * place.cell / 2.0;
    let grids: Vec<_> = of.iter().filter_map(|it| Some((it, Solids::new(it, maps)?))).collect();
    let reach = place.cell * 2.0;
    let walls = Walls::new(&place, |at| {
        let far = grids.iter().map(|(_, it)| it.far(at + corner, reach));
        far.fold(reach, f32::min)
    });
    Arc::new(Shore { walls, of: (place, position, of) })
}

/// Which tiles of a map are solid.
struct Solids<'a> {
    corner: Vec2,
    tile: Vec2,
    size: [i64; 2],
    solid: Vec<bool>,
    /// The map and the tiles of it that are only partly there.
    of: (&'a Tiled, Cow<'a, TileMap>),
    dug: BTreeSet<[i64; 2]>,
}

impl<'a> Solids<'a> {
    fn new(tiled: &'a Tiled, maps: &'a BTreeMap<String, TileMap>) -> Option<Self> {
        let map = tiled.changes.seen(maps.get(&tiled.map)?);
        let (columns, rows) = map.size();
        let mut solid = Vec::new();
        for (row, text) in map.rows.iter().enumerate() {
            for (column, _) in text.chars().enumerate() {
                let tile = tiled.changes.tile(&tiled.map, &map, column, row)?;
                solid.push(map.animation(tile).is_some() && !map.platforms.contains(tile));
            }
        }
        let size = tiled.size.truncate();
        Some(Self {
            corner: tiled.position.truncate() + Vec2::new(-size.x, size.y) / 2.0,
            tile: size / Vec2::new(columns as f32, rows as f32),
            size: [i64::try_from(columns).ok()?, i64::try_from(rows).ok()?],
            solid,
            dug: tiled
                .changes
                .dug(&tiled.map)
                .filter_map(|(x, y)| Some([i64::try_from(x).ok()?, i64::try_from(y).ok()?]))
                .collect(),
            of: (tiled, map),
        })
    }

    /// Nothing out of the map.
    fn get(&self, [column, row]: [i64; 2]) -> Option<bool> {
        let [columns, rows] = self.size;
        if !(0..columns).contains(&column) || !(0..rows).contains(&row) {
            return None;
        }
        let place = row.checked_mul(columns)?.checked_add(column)?;
        self.solid.get(usize::try_from(place).ok()?).copied()
    }

    /// How far a place is from the nearest solid tile, up to `reach`. Inside of one it is less than 0:
    /// how far it is from the nearest that is not.
    fn far(&self, at: Vec2, reach: f32) -> f32 {
        let from = (at - self.corner) * Vec2::new(1.0, -1.0);
        let tile = |at: f32, side: f32| (at / side).floor() as i64;
        let own = [tile(from.x, self.tile.x), tile(from.y, self.tile.y)];
        // The depth of a tile that is partly there: 32 for each sixteenth of it, and 128 where it ends.
        let own_far = self.dug.contains(&own).then(|| {
            let (tiled, map) = &self.of;
            let place = from / self.tile;
            let depth = tiled.changes.depth(&tiled.map, map, place.x, place.y);
            (128.0 - f32::from(depth)) / 32.0 * self.tile.min_element() / 16.0
        });
        let is_inside = own_far.is_none() && self.get(own).unwrap_or(false);
        let wide = |side: f32| (reach / side).ceil() as i64;
        let (across, down) = (wide(self.tile.x), wide(self.tile.y));
        let mut nearest = reach;
        for row in own[1].saturating_sub(down)..=own[1].saturating_add(down) {
            for column in own[0].saturating_sub(across)..=own[0].saturating_add(across) {
                if self.dug.contains(&[column, row]) {
                    continue;
                }
                // Out of the map it goes on as it was inside.
                if self.get([column, row]).unwrap_or(is_inside) != is_inside {
                    let first = Vec2::new(column as f32, row as f32) * self.tile;
                    let away = from - from.clamp(first, first + self.tile);
                    nearest = nearest.min(away.length());
                }
            }
        }
        match own_far {
            Some(far) => far.min(nearest),
            None if is_inside => -nearest,
            None => nearest,
        }
    }
}

/// What the rules do with the pools.
impl<S> World<S> {
    /// Pours a substance in the pool of the entity `id`, in all the free room of a ball at `at`, and
    /// gives it a speed. Called in every tick it is a spring. Gives back the square metres that found room.
    ///
    /// # Panics
    /// When the entity has no pool, or the scene no such substance.
    pub fn pour(&mut self, id: &str, substance: &str, at: Vec3, radius: f32, speed: Vec3) -> f32 {
        self.pools.start(&self.bodies);
        let Some(kind) = self.pools.number(substance) else {
            panic!("the rules pour `{substance}`, which is not in `substances`");
        };
        let body = self.bodies.get(id);
        let pool =
            body.and_then(|it| Some((it, it.pool.as_ref()?))).zip(self.pools.pools.get_mut(id));
        let Some(((body, pool), matter)) = pool else {
            panic!("the rules pour in `{id}`, which has no `pool`");
        };
        let middle = at.truncate() - corner_of(body);
        let half = Vec2::splat(radius);
        let is_in = |at: Vec2| at.distance(middle) <= radius;
        if matter.points.len() >= MAX_POINTS {
            return 0.0;
        }
        let place = place_of(pool, body.size);
        matter.add(&place, (middle - half, middle + half), is_in, (kind, speed.truncate()))
    }

    /// Takes everything out of a ball in the pool of the entity `id`: the square metres of each
    /// substance that was there.
    pub fn scoop(&mut self, id: &str, at: Vec3, radius: f32) -> BTreeMap<String, f32> {
        let mut found = BTreeMap::new();
        let body = self.bodies.get(id).and_then(|it| Some((it, it.pool.as_ref()?)));
        let Some(((body, pool), matter)) = body.zip(self.pools.pools.get_mut(id)) else {
            return found;
        };
        let middle = at.truncate() - corner_of(body);
        let names: Vec<&String> = self.pools.substances.keys().collect();
        let share = pool.cell * pool.cell / forja_matter::POINTS;
        matter.wake();
        matter.points.retain(|it| {
            let stays = it.place.distance(middle) > radius;
            if let Some(name) = names.get(usize::from(it.kind)).filter(|_| !stays) {
                *found.entry((*name).clone()).or_default() += share;
            }
            stays
        });
        found
    }

    /// The square metres of each substance in a ball of the pool of the entity `id`: to know whether
    /// somebody swims, or how full a tank is.
    pub fn substances_at(&self, id: &str, at: Vec3, radius: f32) -> BTreeMap<&str, f32> {
        let mut found = BTreeMap::new();
        let body = self.bodies.get(id).and_then(|it| Some((it, it.pool.as_ref()?)));
        let Some(((body, pool), matter)) = body.zip(self.pools.pools.get(id)) else {
            return found;
        };
        let middle = at.truncate() - corner_of(body);
        let names: Vec<&str> = self.pools.substances.keys().map(String::as_str).collect();
        let share = pool.cell * pool.cell / forja_matter::POINTS;
        for it in matter.points.iter().filter(|it| it.place.distance(middle) <= radius) {
            if let Some(name) = names.get(usize::from(it.kind)) {
                *found.entry(*name).or_default() += share;
            }
        }
        found
    }

    /// What the pool of the entity `id` has, to draw it.
    pub fn pool(&self, id: &str) -> Option<PoolView<'_>> {
        let matter = self.pools.pools.get(id)?;
        let body = self.bodies.get(id)?;
        let Place { size: cells, .. } = place_of(body.pool.as_ref()?, body.size);
        let (points, shore) = (&matter.points, self.pools.walls.get(id).map(Arc::as_ref));
        Some(PoolView { substances: &self.pools.substances, cells, points, shore })
    }
}
