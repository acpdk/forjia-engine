use forja_schema::{EntityPhysics, MAX_SOLID_SIZE, MIN_SOLID_SIZE, Shape};
use glam::{Quat, Vec3};
use serde::Serialize;

/// One entity that collides, lent by the game for a step.
pub struct Solid<'a> {
    /// Its unique name.
    pub id: &'a str,
    /// How it collides.
    pub settings: &'a EntityPhysics,
    /// What it collides with.
    pub shape: Shape,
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

impl Solid<'_> {
    /// Rapier hides bodies with broken numbers; stopping here says which rule is wrong.
    pub(crate) fn assert_possible(&self) {
        let numbers = [*self.position, *self.velocity, *self.spin];
        let is_finite =
            numbers.iter().all(|vector| vector.is_finite()) && self.rotation.is_finite();
        assert!(
            is_finite && self.rotation.length_squared() > 0.0,
            "the rules gave `{}` a position, rotation, velocity or spin that is not a number",
            self.id
        );
        let sides = MIN_SOLID_SIZE..=MAX_SOLID_SIZE;
        assert!(
            self.size.to_array().iter().all(|side| sides.contains(side)),
            "the rules gave `{}` the size {}, but what collides measures {MIN_SOLID_SIZE} to \
             {MAX_SOLID_SIZE} metres",
            self.id,
            self.size
        );
    }
}
