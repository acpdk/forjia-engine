//! 3D: every direction.

#[path = "engine.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod engine;
#[path = "surroundings.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod surroundings;
#[path = "walker.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod walker;

use forja_pieces::Cell;
use forja_schema::Shape;
use glam::{Quat, Vec3};
use rapier::{AngVector, ColliderBuilder, Rotation, Vector};
use rapier3d::{parry, prelude as rapier};

pub(crate) use engine::Engine;

fn vector(from: Vec3) -> Vector {
    from.to_array().into()
}

fn moved(_: Vec3, vector: Vector) -> Vec3 {
    vector.to_array().into()
}

fn rotation(from: Quat) -> Rotation {
    Rotation::from_array(from.normalize().to_array())
}

fn turned(rotation: Rotation) -> Quat {
    Quat::from_array(rotation.to_array())
}

fn spin(from: Vec3) -> AngVector {
    vector(from)
}

fn spun(spin: AngVector) -> Vec3 {
    spin.to_array().into()
}

/// The way along two walls at once.
fn crease(one: Vec3, other: Vec3) -> Vec3 {
    one.cross(other).normalize_or_zero()
}

fn collider(shape: Shape, size: Vec3) -> ColliderBuilder {
    let half = size / 2.0;
    match shape {
        Shape::Box => ColliderBuilder::cuboid(half.x, half.y, half.z),
        Shape::Ball => ColliderBuilder::ball(half.x),
        Shape::Capsule => ColliderBuilder::capsule_y((half.y - half.x).max(0.0), half.x),
    }
}

/// How much space a piece takes.
fn space_of(cell: &Cell) -> f32 {
    cell.volume()
}
