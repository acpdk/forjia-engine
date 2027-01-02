//! 3D: every direction.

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
use glam::{Quat, Vec3};
use rapier::{AngVector, ColliderBuilder, MassProperties, Rotation, Vector};
use rapier3d::{parry, prelude as rapier};

pub(crate) use engine::Engine;

/// Measured with 4 cores: with fewer, one thread is faster.
#[cfg(not(target_arch = "wasm32"))]
const MANY: usize = 400;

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

/// The ground, which only has a top.
fn land_collider(land: &Heights, size: Vec3) -> ColliderBuilder {
    let (rows, columns) = (land.rows(), land.columns);
    // Rapier wants one column after another.
    let heights = (0..columns).flat_map(|column| (0..rows).map(move |row| land.at(row, column)));
    let heights = parry::utils::Array2::new(rows, columns, heights.collect());
    ColliderBuilder::heightfield_with_flags(
        heights,
        vector(size),
        parry::shape::HeightFieldFlags::FIX_INTERNAL_EDGES,
    )
}

/// One of the triangles of the ground.
fn face_of(land: &dyn parry::shape::Shape, number: u32) -> Option<parry::shape::Triangle> {
    land.as_heightfield()?.triangle_at_id(number)
}

/// The shape of a piece. Rapier could find it from the corners alone, but with sines of the system,
/// which are different on Windows and macOS.
fn hull(cell: &Cell, place: impl Fn(&[Vec3]) -> Vec<Vector>) -> Option<ColliderBuilder> {
    let join =
        |points: Vec<Vec3>| ColliderBuilder::convex_mesh(place(&points), &cell.mesh(&points));
    // To join corners that are almost in the same place may close it badly, in 1 of 1,000.
    join(cell.points()).or_else(|| join(cell.exact_points()))
}

/// With the mass of a piece, for the same reason. It turns as if its mass were the same on both
/// sides of each axis.
fn weighed(hull: ColliderBuilder, cell: &Cell, middle: Vec3, density: f32) -> ColliderBuilder {
    let mass = cell.volume() * density;
    let spread = cell.spread(middle) * mass;
    let turns = Vec3::splat(spread.element_sum()) - spread;
    hull.mass_properties(MassProperties::new(Vector::ZERO, mass, vector(turns)))
}

/// A convex piece of ground, as deep as its map.
fn slab(corners: &[glam::Vec2], depth: f32) -> rapier::SharedShape {
    let ends = [-depth / 2.0, depth / 2.0];
    let points: Vec<_> =
        ends.iter().flat_map(|z| corners.iter().map(|it| vector(it.extend(*z)))).collect();
    rapier::SharedShape::convex_hull(&points).unwrap_or_else(|| rapier::SharedShape::ball(1e-3))
}

#[cfg(test)]
mod tests {
    use forja_pieces::Cut;

    use super::*;

    #[test]
    fn every_piece_collides_with_its_own_shape() {
        for (shape, size) in [
            (Shape::Box, [1.0, 1.0, 1.0]),
            (Shape::Box, [900.0, 3.0, 0.01]),
            (Shape::Ball, [2.0, 2.0, 2.0]),
            (Shape::Capsule, [1.0, 3.0, 1.0]),
        ] {
            for seed in 0..20 {
                let hit = Some(Vec3::from(size) / 2.0);
                let cut = Cut { shape, size: size.into(), is_flat: false, pieces: 64, seed, hit };
                for cell in cut.cells().into_iter().flatten() {
                    let middle = cell.middle().unwrap_or_default();
                    let place =
                        |points: &[Vec3]| points.iter().map(|it| vector(*it - middle)).collect();
                    let hull = hull(&cell, place);
                    let space = hull.map_or(0.0, |it| it.shape.mass_properties(1.0).mass());
                    assert!((space / cell.volume() - 1.0).abs() < 0.03, "{cut:?}: {space}");
                }
            }
        }
    }

    #[test]
    fn a_piece_turns_as_a_box_of_its_size() {
        let (size, density) = (Vec3::new(1.0, 2.0, 3.0), 5.0);
        let cut = Cut { shape: Shape::Box, size, is_flat: false, pieces: 1, seed: 1, hit: None };
        for cell in cut.cells().into_iter().flatten() {
            let shape = collider(Shape::Box, size);
            let piece = weighed(shape.clone(), &cell, Vec3::ZERO, density).build();
            let whole = shape.density(density).build();
            let [piece, whole] = [piece, whole].map(|it| it.mass_properties());
            assert!((piece.inv_mass / whole.inv_mass - 1.0).abs() < 1e-3);
            let turns = [piece, whole].map(|it| spun(it.inv_principal_inertia));
            assert!((turns[0] / turns[1] - Vec3::ONE).abs().max_element() < 1e-3, "{turns:?}");
        }
    }
}
