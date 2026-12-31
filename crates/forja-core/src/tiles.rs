use std::collections::BTreeMap;

use forja_schema::{Dig, TileMap};
use glam::Vec3;

use crate::{Body, World};

/// The tiles of the maps, which the rules may read and change. Columns and rows are counted from 0,
/// from the top left corner of the map as the scene writes it.
impl<S> World<S> {
    /// Changes one tile of the map of the entity `id`, such as a wall that is dug, a bridge or a door:
    /// `tile` is a character of the `legend` of the map, or `.` for an empty one. What is seen and what
    /// collides change in the same tick. Another entity with the same map keeps its own tiles.
    ///
    /// # Panics
    /// When the entity has no map, or the map no such place or character.
    pub fn set_tile(&mut self, id: &str, column: usize, row: usize, tile: char) {
        let maps = self.maps.clone();
        let Some(body) = self.bodies.get_mut(id) else {
            panic!("the rules change a tile of `{id}`, which does not exist");
        };
        let name = body.map.as_deref().unwrap_or_default();
        let Some(map) = maps.get(name) else {
            panic!("the rules change a tile of `{id}`, which has no `map` of the scene");
        };
        if let Err(message) = body.changed_tiles.set((name, map), (column, row), tile) {
            panic!("the rules change a tile of `{id}`: {message}");
        }
    }

    /// The character that a tile has now: `.` or a space when it is empty. Nothing outside the map, or
    /// when the entity `id` has none.
    pub fn tile(&self, id: &str, column: usize, row: usize) -> Option<char> {
        let (body, name, map) = self.map_of(id)?;
        body.changed_tiles.tile(name, map, column, row)
    }

    /// The column and the row of the tile at a point, whether it is empty or not. Nothing outside the
    /// map, whose depth does not count.
    pub fn tile_at(&self, id: &str, point: Vec3) -> Option<(usize, usize)> {
        let (body, _, map) = self.map_of(id)?;
        let tile = Vec3::from(map.tile_size(body.size.to_array()));
        let from_middle = body.rotation.conjugate() * (point - body.position);
        let column = (from_middle.x + body.size.x / 2.0) / tile.x;
        let row = (body.size.y / 2.0 - from_middle.y) / tile.y;
        let (columns, rows) = map.size();
        let is_inside = column >= 0.0 && row >= 0.0;
        let place = (column as usize, row as usize);
        (is_inside && place.0 < columns && place.1 < rows).then_some(place)
    }

    /// The centre of a tile, to put something there. Nothing outside the map.
    pub fn tile_centre(&self, id: &str, column: usize, row: usize) -> Option<Vec3> {
        let (body, _, map) = self.map_of(id)?;
        map.tile(column, row)?;
        let tile = Vec3::from(map.tile_size(body.size.to_array()));
        let from_corner = tile * Vec3::new(column as f32 + 0.5, -(row as f32) - 0.5, 0.0);
        let corner = Vec3::new(-body.size.x, body.size.y, 0.0) / 2.0;
        Some(body.position + body.rotation * (corner + from_corner))
    }

    /// Takes a hole of any shape out of the map of the entity `id`, such as an explosion, a tunnel or
    /// the cut of a beam. `hole` is measured in metres of the level. What is seen, what collides and
    /// what stops the light change in the same tick. Returns the square metres taken of each tile of the
    /// `legend`, to give the player what was dug.
    ///
    /// # Panics
    /// When the entity has no map.
    pub fn dig(&mut self, id: &str, hole: &Dig) -> BTreeMap<char, f32> {
        self.carve(id, hole, None)
    }

    /// Puts ground of a character of the `legend` where there is none, in any shape.
    ///
    /// # Panics
    /// When the entity has no map, or the `legend` no such character.
    pub fn fill(&mut self, id: &str, heap: &Dig, tile: char) -> BTreeMap<char, f32> {
        self.carve(id, heap, Some(tile))
    }

    fn carve(&mut self, id: &str, shape: &Dig, tile: Option<char>) -> BTreeMap<char, f32> {
        let maps = self.maps.clone();
        let Some(body) = self.bodies.get_mut(id) else {
            panic!("the rules dig in `{id}`, which does not exist");
        };
        let name = body.map.clone().unwrap_or_default();
        let Some(map) = maps.get(&name) else {
            panic!("the rules dig in `{id}`, which has no `map` of the scene");
        };
        let shape = inside(body, shape);
        let size = body.size;
        let [width, height, _] = map.tile_size(size.to_array());
        let changes = &mut body.changed_tiles;
        let Some(tile) = tile else { return changes.dig((&name, map), [width, height], &shape) };
        assert!(
            map.animation(tile).is_some(),
            "the rules fill `{id}` with `{tile}`, which the `legend` of `{name}` does not have"
        );
        changes.fill((&name, map), [width, height], &shape, tile)
    }

    /// Whether a point is inside the ground of the map of the entity `id`, as it is now. Its depth, and
    /// thin platforms, do not count.
    pub fn is_solid_at(&self, id: &str, point: Vec3) -> bool {
        let Some((body, name, map)) = self.map_of(id) else { return false };
        let at = body.rotation.conjugate() * (point - body.position);
        let [width, height, _] = map.tile_size(body.size.to_array());
        let (x, y) = (at.x + body.size.x / 2.0, body.size.y / 2.0 - at.y);
        body.changed_tiles.is_solid(name, map, x / width, y / height)
    }

    fn map_of(&self, id: &str) -> Option<(&Body, &str, &TileMap)> {
        let body = self.bodies.get(id)?;
        let name = body.map.as_deref()?;
        Some((body, name, self.maps.get(name)?))
    }
}

/// A hole in metres of the level, measured from the top left corner of the map of a body.
fn inside(body: &Body, hole: &Dig) -> Dig {
    let place = |[x, y]: [f32; 2]| {
        let at = Vec3::new(x, y, body.position.z) - body.position;
        let at = body.rotation.conjugate() * at;
        [at.x + body.size.x / 2.0, body.size.y / 2.0 - at.y]
    };
    match hole {
        Dig::Ball { middle, radius } => Dig::Ball { middle: place(*middle), radius: *radius },
        Dig::Line { from, to, radius } => {
            Dig::Line { from: place(*from), to: place(*to), radius: *radius }
        }
        Dig::Shape(corners) => Dig::Shape(corners.iter().map(|it| place(*it)).collect()),
    }
}
