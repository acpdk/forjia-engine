//! 2D: x and y, and turns around z. The `z` of a solid is never touched.

#[path = "engine.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod engine;

use forja_pieces::Piece;
use forja_schema::Shape;
use glam::{Quat, Vec3};
use rapier::{AngVector, ColliderBuilder, Rotation, Vector};
use rapier2d::prelude as rapier;

pub(crate) use engine::Engine;

fn vector(from: Vec3) -> Vector {
    Vector::new(from.x, from.y)
}

/// `vector` with the depth of `old`.
fn moved(old: Vec3, vector: Vector) -> Vec3 {
    Vec3::new(vector.x, vector.y, old.z)
}

/// Only the part of the turn that is around z.
fn rotation(from: Quat) -> Rotation {
    let length = from.w * from.w + from.z * from.z;
    if length > 0.0 {
        let cosine = (from.w * from.w - from.z * from.z) / length;
        Rotation::from_cos_sin_unchecked(cosine, 2.0 * from.w * from.z / length)
    } else {
        Rotation::IDENTITY
    }
}

fn turned(rotation: Rotation) -> Quat {
    // The half angle, without sines: it is between -90 and 90 degrees, so `w` is not negative.
    let w = ((1.0 + rotation.re) / 2.0).max(0.0).sqrt();
    let z = ((1.0 - rotation.re) / 2.0).max(0.0).sqrt().copysign(rotation.im);
    Quat::from_xyzw(0.0, 0.0, z, w).normalize()
}

fn spin(from: Vec3) -> AngVector {
    from.z
}

fn spun(spin: AngVector) -> Vec3 {
    Vec3::new(0.0, 0.0, spin)
}

fn collider(shape: Shape, size: Vec3) -> ColliderBuilder {
    let half = size / 2.0;
    match shape {
        Shape::Box => ColliderBuilder::cuboid(half.x, half.y),
        Shape::Ball => ColliderBuilder::ball(half.x),
        Shape::Capsule => ColliderBuilder::capsule_y((half.y - half.x).max(0.0), half.x),
    }
}

/// Around the corners of a piece, measured from its centre.
fn piece_collider(piece: &Piece) -> Option<ColliderBuilder> {
    let cell = piece.cell()?;
    let middle = cell.middle()?;
    let points: Vec<Vector> = cell.points().iter().map(|it| vector(*it - middle)).collect();
    ColliderBuilder::convex_hull(&points)
}
