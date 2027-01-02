//! 2D: x and y, and turns around z. The `z` of a solid is never touched.

#[path = "calm.rs"]
#[allow(clippy::duplicate_mod, reason = "one source for the two libraries keeps them equal")]
mod calm;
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

use forja_pieces::Cell;
use forja_schema::{Heights, Shape};
use glam::{Quat, Vec2, Vec3};
use rapier::{AngVector, ColliderBuilder, Rotation, SharedShape, Vector};
use rapier2d::{parry, prelude as rapier};

pub(crate) use engine::Engine;

/// Measured with 4 cores: with fewer, one thread is faster.
#[cfg(not(target_arch = "wasm32"))]
const MANY: usize = 2_500;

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

/// The directions in which something can go: the ones of the plane, or only along the ground.
fn axes(up: Option<Vec3>) -> Vec<Vec3> {
    match up {
        Some(up) => vec![Vec3::new(up.y, -up.x, 0.0)],
        None => vec![Vec3::X, Vec3::Y],
    }
}

/// The least width of something, seen from above when there is gravity.
fn width(size: Vec3, up: Option<Vec3>) -> f32 {
    [Vec3::X, Vec3::Y]
        .into_iter()
        .filter(|side| up.is_none_or(|up| up.dot(*side).abs() < 0.9))
        .map(|side| size.dot(side))
        .fold(f32::MAX, f32::min)
}

/// Without depth there is no ground of heights, only its box.
fn land_collider(_: &Heights, size: Vec3) -> ColliderBuilder {
    collider(Shape::Box, size)
}

fn face_of(_: &dyn parry::shape::Shape, _: u32) -> Option<parry::shape::Segment> {
    None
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

/// A convex piece of ground, whose corners go clockwise.
fn slab(corners: &[Vec2], _: f32) -> SharedShape {
    let points = corners.iter().rev().map(|it| Vector::new(it.x, it.y)).collect();
    // Two corners may be so near that it has no normal between them.
    SharedShape::convex_polyline(points).unwrap_or_else(|| SharedShape::ball(1e-3))
}
