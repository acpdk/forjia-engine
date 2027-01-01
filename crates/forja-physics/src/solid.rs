use forja_pieces::Piece;
use forja_schema::{EntityPhysics, Heights, Shape, TileChanges, TileMap};
use glam::{Quat, Vec3};
use serde::Serialize;

/// One entity that collides, lent by the game for a step.
pub struct Solid<'a> {
    /// Its unique name.
    pub id: &'a str,
    /// How it collides.
    pub settings: &'a EntityPhysics,
    /// What it collides with, unless it has a map.
    pub shape: Shape,
    /// The piece that it is, with the shape that it collides with instead.
    pub piece: Option<&'a Piece>,
    /// Name of the tile map it collides with instead.
    pub map: Option<&'a str>,
    /// The ground it collides with instead.
    pub land: Option<&'a std::sync::Arc<Heights>>,
    /// The tiles of it that are not the ones of the scene.
    pub tiles: &'a TileChanges,
    /// Full width, height and depth, in metres.
    pub size: Vec3,
    /// Centre, in metres.
    pub position: &'a mut Vec3,
    /// How it is turned.
    pub rotation: &'a mut Quat,
    /// Metres per second.
    pub velocity: &'a mut Vec3,
    /// Radians per second around each axis.
    pub spin: &'a mut Vec3,
}

/// Where a solid is and how it moves, in bits: 0 and -0 are not the same game.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    rotation: [u32; 4],
    others: [[u32; 3]; 3],
}

impl Place {
    /// Where it is and how it is turned.
    pub(crate) fn of_solid(&self) -> (Vec3, Quat) {
        let position = self.others[0].map(f32::from_bits);
        (position.into(), Quat::from_array(self.rotation.map(f32::from_bits)))
    }

    pub(crate) fn of(solid: &Solid) -> Self {
        let others = [*solid.position, *solid.velocity, *solid.spin];
        Self {
            rotation: solid.rotation.to_array().map(f32::to_bits),
            others: others.map(|it| it.to_array().map(f32::to_bits)),
        }
    }
}

/// A straight line to look along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// Where it starts.
    pub from: Vec3,
    /// Where it goes; its length does not matter.
    pub direction: Vec3,
    /// How far it goes, in metres.
    pub length: f32,
}

/// What a [`Ray`] found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RayHit {
    /// The entity it hit.
    pub entity: String,
    /// Metres from the start of the ray; 0 when it starts inside the entity.
    pub distance: f32,
    /// Direction the surface faces where it was hit; zero when the ray starts inside.
    pub normal: Vec3,
}

/// How a solid was hit during a step.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The solid that hit it.
    pub by: String,
    /// Where, in metres; z is 0 in 2D.
    pub point: Vec3,
    /// How much it changed the velocity of the solid, or would have if nothing held it, in metres
    /// per second.
    pub push: Vec3,
    /// How long `push` is, without what only holds the weight of the solid.
    pub strength: f32,
    /// How fast both came to each other, in metres per second. Something light between two others
    /// gets a push that is much larger.
    pub speed: f32,
}

/// What an entity stands on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ground {
    /// The entity under its feet.
    pub entity: String,
    /// Direction the ground faces: straight up when it is flat.
    pub normal: Vec3,
}

/// Largest number an entity may have, far beyond any level and small enough to be squared.
const MAX_NUMBER: f32 = 1e9;

impl Solid<'_> {
    /// Rapier hides bodies with broken numbers; stopping here says which rule is wrong.
    pub(crate) fn assert_moves(&self) {
        let numbers = [*self.position, *self.velocity, *self.spin];
        let is_sane = numbers.iter().all(|it| it.abs().cmple(Vec3::splat(MAX_NUMBER)).all());
        assert!(
            is_sane,
            "`{}` has a position, velocity or spin above {MAX_NUMBER} or not a number: a rule gave it, \
             or something huge and heavy starts inside something tiny",
            self.id
        );
        let length = self.rotation.length_squared();
        assert!(
            (0.5..2.0).contains(&length),
            "the rules gave `{}` a rotation that is not a unit quaternion: {}",
            self.id,
            self.rotation
        );
    }

    /// The limits of a scene, for what the rules change during the game.
    pub(crate) fn assert_collides(&self, map: Option<&TileMap>) {
        if let (Some(name), None) = (self.map, map) {
            panic!("the rules broke {}.map: the scene has no map `{name}`", self.id);
        }
        // A piece has any shape in its box.
        let shape = if self.piece.is_some() { Shape::Box } else { self.shape };
        let mut found = self.settings.mistakes(self.id, shape, self.size.to_array(), map);
        // Only a whole map, which the scene has, is too large to fall.
        found.retain(|it| it.code != "map_is_dynamic" || self.tiles.window().is_none());
        if let Some(first) = found.first() {
            assert!(found.is_empty(), "the rules broke {}: {}", first.path, first.message);
        }
    }
}
