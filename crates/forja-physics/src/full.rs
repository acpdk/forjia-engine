//! 3D: every direction.

#[path = "engine.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod engine;
#[path = "paths.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod paths;
#[path = "strides.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod strides;
#[path = "surroundings.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod surroundings;
#[path = "walker.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod walker;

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

/// The directions in which something can go: the ones of the space, or only along the ground.
fn axes(up: Option<Vec3>) -> Vec<Vec3> {
    let Some(up) = up else { return Vec3::AXES.to_vec() };
    // Along the axes of the level when it is not turned.
    let side = if up.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
    let ahead = up.cross(side).normalize_or_zero();
    vec![ahead.cross(up), ahead]
}

/// The least width of something, seen from above when there is gravity.
fn width(size: Vec3, up: Option<Vec3>) -> f32 {
    Vec3::AXES
        .into_iter()
        .filter(|side| up.is_none_or(|up| up.dot(*side).abs() < 0.9))
        .map(|side| size.dot(side))
        .fold(f32::MAX, f32::min)
}

fn collider(shape: Shape, size: Vec3) -> ColliderBuilder {
    let half = size / 2.0;
    match shape {
        Shape::Box => ColliderBuilder::cuboid(half.x, half.y, half.z),
        Shape::Ball => ColliderBuilder::ball(half.x),
        Shape::Capsule => ColliderBuilder::capsule_y((half.y - half.x).max(0.0), half.x),
    }
}
