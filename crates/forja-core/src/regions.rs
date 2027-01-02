//! The parts of a map that are only in the game while the player is near.
//!
//! What a region had when it went away is kept as the difference from its file, so a map may be
//! huge and a saved game stays small.

use std::collections::{BTreeMap, BTreeSet};

use forja_schema::{Camera, Cell, Grid, Motion, Projection, Regions, unique_names};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::Body;

/// Between the name of a region and the id that its file gives to an entity. No other id has it.
const SEPARATOR: char = '.';
/// How far a thing may fall into place, which nobody sees from where its region goes away.
const SETTLED_METRES: f32 = 0.05;
/// The cosine of half the angle that it may turn meanwhile, about 5 degrees.
const SETTLED_TURN: f32 = 0.999;
/// Metres and radians per second of what does not move.
const STILL: f32 = 0.1;

/// Which regions are there, and how the others were left.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegionState {
    /// The tick from which the times of the files count.
    start: u64,
    here: BTreeSet<Cell>,
    away: BTreeMap<Cell, Left>,
}

/// How a region that is not there differs from its file.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Left {
    /// Ids of its file that are not in it any more: removed, or gone to another region.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    gone: BTreeSet<String>,
    /// Entities that changed, or came from another region.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    bodies: BTreeMap<String, Body>,
}

impl RegionState {
    pub(crate) fn starting_at(start: u64) -> Self {
        Self { start, ..Self::default() }
    }

    /// A game without regions has the hash that it had before there were any.
    pub(crate) fn is_empty(&self) -> bool {
        self.start == 0 && self.here.is_empty() && self.away.is_empty()
    }

    pub(crate) fn here(&self) -> impl Iterator<Item = String> {
        self.here.iter().map(Cell::to_string)
    }

    /// An entity that changed before its region went away.
    pub(crate) fn body_away(&self, id: &str) -> Option<&Body> {
        self.away.values().find_map(|left| left.bodies.get(id))
    }

    /// Puts away the regions that are far from the player and brings the near ones. Those that are
    /// very near come at once, and of the others one in each tick, unless `all` have to come now.
    pub(crate) fn follow(
        &mut self,
        regions: &Regions,
        camera: &Camera,
        bodies: &mut BTreeMap<String, Body>,
        all: bool,
    ) {
        let followed = regions.around.as_ref().and_then(|id| bodies.get(id));
        let place = followed.map_or_else(|| place_of(camera), |body| body.position.to_array());
        let grid = regions.grid();
        let cells = |distance: f32| {
            let near = grid.near(place, distance);
            near.into_iter().flat_map(|(columns, rows)| {
                rows.flat_map(move |row| columns.clone().map(move |column| Cell { column, row }))
            })
        };
        let kept = grid.near(place, regions.distance_away());
        let is_far = |cell: &&Cell| {
            !kept.as_ref().is_some_and(|(columns, rows)| {
                columns.contains(&cell.column) && rows.contains(&cell.row)
            })
        };
        let far: Vec<Cell> = self.here.iter().filter(is_far).copied().collect();
        for cell in far {
            self.here.remove(&cell);
            self.put_away(regions, cell, bodies);
        }
        self.put_away_strays(&grid, bodies);

        let mut missing: Vec<Cell> =
            cells(regions.distance).filter(|cell| !self.here.contains(cell)).collect();
        if missing.is_empty() {
            return;
        }
        let urgent: BTreeSet<Cell> = cells(regions.distance * 0.5).collect();
        let own = grid.cell_at(place);
        let steps = |cell: &Cell| {
            let columns = cell.column.abs_diff(own.column);
            u32::from(columns).saturating_add(cell.row.abs_diff(own.row).into())
        };
        missing.sort_by_key(steps);
        let mut brought = false;
        for cell in missing {
            let has_nothing = regions.file_of(cell).is_none() && !self.away.contains_key(&cell);
            if !(all || has_nothing || urgent.contains(&cell))
                && std::mem::replace(&mut brought, true)
            {
                continue;
            }
            self.here.insert(cell);
            self.bring(regions, cell, bodies);
        }
    }

    /// The entities that the file of a region puts in it.
    fn in_file<'a>(
        &self,
        regions: &'a Regions,
        cell: Cell,
    ) -> impl Iterator<Item = (String, Body)> + use<'a> {
        let (middle, start) = (Vec3::from(regions.grid().middle_of(cell)), self.start);
        regions.entities_of(cell).iter().map(move |entity| {
            let mut body = Body::from(entity);
            body.position += middle;
            body.start_at(start);
            if let Some(worn) = &mut body.worn {
                worn.by = format!("{cell}{SEPARATOR}{}", worn.by);
            }
            (format!("{cell}{SEPARATOR}{}", entity.id), body)
        })
    }

    fn bring(&mut self, regions: &Regions, cell: Cell, bodies: &mut BTreeMap<String, Body>) {
        let mut left = self.away.remove(&cell).unwrap_or_default();
        for (id, body) in self.in_file(regions, cell) {
            if !left.gone.contains(&id) && !left.bodies.contains_key(&id) {
                bodies.entry(id).or_insert(body);
            }
        }
        for (id, body) in std::mem::take(&mut left.bodies) {
            bodies.entry(id).or_insert(body);
        }
    }

    fn put_away(&mut self, regions: &Regions, cell: Cell, bodies: &mut BTreeMap<String, Body>) {
        let (grid, mut left) = (regions.grid(), Left::default());
        for (id, original) in self.in_file(regions, cell) {
            let is_here = |body: &Body| grid.is_in(body.position.to_array(), cell);
            match bodies.get(&id) {
                Some(body) if is_here(body) => {
                    if let Some(body) = bodies.remove(&id).filter(|body| !is_as(body, &original)) {
                        left.bodies.insert(id, body);
                    }
                }
                _ => drop(left.gone.insert(id)),
            }
        }
        if !(left.gone.is_empty() && left.bodies.is_empty()) {
            self.away.insert(cell, left);
        }
    }

    /// Entities of regions that are where no region is there now, wherever they came from.
    fn put_away_strays(&mut self, grid: &Grid, bodies: &mut BTreeMap<String, Body>) {
        // The bodies of a region follow one another, and most of them are in it.
        let mut last = None;
        let is_stray = |(id, body): (&String, &Body)| {
            let place = body.position.to_array();
            let cell = grid.cell_at(place);
            if last == Some(cell) {
                return None;
            }
            let home = home_of(id)?;
            if self.here.contains(&cell) {
                last = Some(cell);
                return None;
            }
            let owner = if grid.is_in(place, home) { home } else { cell };
            (!self.here.contains(&owner)).then(|| (id.clone(), owner))
        };
        let strays: Vec<(String, Cell)> = bodies.iter().filter_map(is_stray).collect();
        for (id, cell) in strays {
            if let Some(body) = bodies.remove(&id) {
                self.away.entry(cell).or_default().bodies.insert(id, body);
            }
        }
    }
}

/// The region that the id of an entity says.
fn home_of(id: &str) -> Option<Cell> {
    id.split_once(SEPARATOR)?.0.parse().ok()
}

/// Whether a body is as its file says. What only fell into place counts as such: otherwise every pile
/// of boxes that somebody passes would be kept and saved.
fn is_as(body: &Body, original: &Body) -> bool {
    let is_loose = body.physics.as_ref().is_some_and(|it| it.motion == Motion::Dynamic);
    let is_still = body.velocity.length().max(body.spin.length()) < STILL;
    let is_in_place = body.position.distance(original.position) < SETTLED_METRES
        && body.rotation.dot(original.rotation).abs() > SETTLED_TURN;
    if !(is_loose && is_still && is_in_place) {
        return body == original;
    }
    let Body { position, rotation, velocity, spin, .. } = *original;
    Body { position, rotation, velocity, spin, ..body.clone() } == *original
}

/// What the camera looks at when it is orthographic, because then it may be anywhere behind.
fn place_of(camera: &Camera) -> [f32; 3] {
    match camera.projection {
        Projection::Perspective { .. } => camera.position,
        Projection::Orthographic { .. } => camera.target,
    }
}
