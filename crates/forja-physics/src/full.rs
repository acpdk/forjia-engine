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

use crate::Form;
use forja_pieces::Cell;
use forja_schema::Shape;
use glam::{Quat, Vec3};
use parry::bounding_volume::BoundingVolume;
use parry::query::{DefaultQueryDispatcher, PersistentQueryDispatcher};
use parry::shape::{Shape as Solid, TriMesh};
use rapier::{
    AngVector, ColliderBuilder, ContactManifold, MassProperties, Pose, Rotation, SharedShape,
    Vector,
};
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

/// The shape of a piece. Rapier could find it from the corners alone, but with sines of the system,
/// which are different on Windows and macOS.
fn hull(cell: &Cell, place: impl Fn(&[Vec3]) -> Vec<Vector>) -> Option<ColliderBuilder> {
    let join =
        |points: Vec<Vec3>| ColliderBuilder::convex_mesh(place(&points), &cell.mesh(&points));
    // To join corners that are almost in the same place may close it badly, in 1 of 1,000.
    join(cell.points()).or_else(|| join(cell.exact_points()))
}

/// Adds to `found` what a solid touches of `mesh`, which is at `between` from it, up to `reach` away.
/// Parry would turn some normals towards those of the triangles, and then their planes are not between
/// the two. It also looks at those that face away or are too far under the feet, which are most.
fn touch_mesh(
    mesh: &TriMesh,
    (between, solid): (&Pose, &dyn Solid),
    reach: f32,
    found: &mut Vec<ContactManifold>,
) {
    let Some(support) = solid.as_support_map() else { return };
    let from_mesh = between.inverse();
    let space = solid.compute_aabb(&from_mesh).loosened(reach);
    for number in mesh.bvh().intersect_aabb(&space) {
        let triangle = mesh.triangle(number);
        let Some(normal) = triangle.normal() else { continue };
        let normal = moved(Vec3::ZERO, normal);
        let end = |way: Vec3| {
            let point = support.support_point(&from_mesh, vector(way));
            normal.dot(moved(Vec3::ZERO, point) - moved(Vec3::ZERO, triangle.a))
        };
        if end(-normal) > reach || end(normal) < 0.0 {
            continue;
        }
        let mut manifold = ContactManifold::with_data(0, number, Default::default());
        let known = DefaultQueryDispatcher.contact_manifold_convex_convex(
            between,
            solid,
            &triangle,
            None,
            None,
            reach,
            &mut manifold,
        );
        if known.is_ok() {
            found.push(manifold);
        }
    }
}

/// What `form` collides with in an entity of `size`: solids with this `density`, or without one its
/// surface. `same` already has the shape. Nothing when it is too thin.
fn form_collider(
    form: &Form,
    size: Vec3,
    density: Option<f32>,
    same: Option<ColliderBuilder>,
) -> Option<ColliderBuilder> {
    let scale = form.scale_in(size);
    let Some(density) = density else {
        let surface = || {
            Some(ColliderBuilder::new(SharedShape::new(
                form.mesh()?.clone().scaled(Vector::splat(scale)),
            )))
        };
        return same.or_else(surface);
    };
    let place = |points: &[Vec3]| points.iter().map(|it| vector(it * scale)).collect::<Vec<_>>();
    let shape = |cell: &Cell| Some((Pose::IDENTITY, hull(cell, place)?.shape));
    let shapes = || {
        Some(form.parts().iter().filter_map(shape).collect::<Vec<_>>()).filter(|it| !it.is_empty())
    };
    let collider = same.or_else(|| shapes().map(ColliderBuilder::compound))?;
    let volumes = form.parts().iter().map(|it| (it, it.volume()));
    let volume: f32 = volumes.clone().map(|(_, volume)| volume).sum();
    let middle = |(cell, volume): (&Cell, f32)| cell.middle().unwrap_or_default() * volume;
    let middle = volumes.clone().map(middle).sum::<Vec3>() / volume;
    let spread = volumes.map(|(cell, volume)| cell.spread(middle) * volume).sum::<Vec3>();
    let mass = density * scale * scale * scale;
    let spread = spread * scale * scale * mass;
    let turns = Vec3::splat(spread.element_sum()) - spread;
    let turns = MassProperties::new(vector(middle * scale), volume * mass, vector(turns));
    Some(collider.mass_properties(turns))
}

/// With the mass of a piece, for the same reason. It turns as if its mass were the same on both
/// sides of each axis.
fn weighed(hull: ColliderBuilder, cell: &Cell, middle: Vec3, density: f32) -> ColliderBuilder {
    let mass = cell.volume() * density;
    let spread = cell.spread(middle) * mass;
    let turns = Vec3::splat(spread.element_sum()) - spread;
    hull.mass_properties(MassProperties::new(Vector::ZERO, mass, vector(turns)))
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
