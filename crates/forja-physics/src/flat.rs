//! 2D: x and y, and turns around z. The `z` of a solid is never touched.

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
use parry::shape::{Shape as Solid, TriMesh};
use rapier::{AngVector, ColliderBuilder, ContactManifold, Pose, Rotation, Vector};
use rapier2d::{parry, prelude as rapier};

pub(crate) use engine::Engine;

use crate::Form;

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

/// The way along two walls at once: in 2D there is none.
fn crease(_: Vec3, _: Vec3) -> Vec3 {
    Vec3::ZERO
}

fn collider(shape: Shape, size: Vec3) -> ColliderBuilder {
    let half = size / 2.0;
    match shape {
        Shape::Box => ColliderBuilder::cuboid(half.x, half.y),
        Shape::Ball => ColliderBuilder::ball(half.x),
        Shape::Capsule => ColliderBuilder::capsule_y((half.y - half.x).max(0.0), half.x),
    }
}

/// The shape of a piece, seen along z.
fn hull(cell: &Cell, place: impl Fn(&[Vec3]) -> Vec<Vector>) -> Option<ColliderBuilder> {
    let hull = ColliderBuilder::convex_hull(&place(&cell.points()))?;
    let [low, high] = cell.bounds()?;
    let space = cell.volume() / (high.z - low.z);
    (hull.shape.mass_properties(1.0).mass() * 2.0 > space).then_some(hull)
}

fn weighed(hull: ColliderBuilder, _: &Cell, _: Vec3, density: f32) -> ColliderBuilder {
    hull.density(density)
}

/// A scene in 2D has no meshes.
fn touch_mesh(_: &TriMesh, _: (&Pose, &dyn Solid), _: f32, _: &mut Vec<ContactManifold>) {}

/// A scene in 2D has no forms.
fn form_collider(
    _: &Form,
    _: Vec3,
    _: Option<f32>,
    _: Option<ColliderBuilder>,
) -> Option<ColliderBuilder> {
    None
}
