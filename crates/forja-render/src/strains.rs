//! How the shapes of a model, such as a smile, stretch and press its surface.

use std::collections::BTreeMap;

use forja_assets::Mesh;
use glam::Vec3;

/// For each shift of `mesh`, how much it stretches the surface around its corner when all of its shape is seen:
/// along each axis of the model, and along x and y, x and z, and y and z. What it presses is below 0.
pub(crate) fn of(mesh: &Mesh) -> Vec<[f32; 6]> {
    let mut by_shape: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    for (index, shift) in mesh.shifts.iter().enumerate() {
        by_shape.entry(shift.shape).or_default().push(index);
    }
    // Corners at one place, which differ in their image, are one here, so that no seam is seen.
    let mut first_at = BTreeMap::new();
    let places = mesh.vertices.iter().map(|it| it.position.to_array().map(f32::to_bits));
    let places: Vec<usize> =
        places.enumerate().map(|(index, it)| *first_at.entry(it).or_insert(index)).collect();
    let mut strains = vec![[0.0; 6]; mesh.shifts.len()];
    for shifts in by_shape.values() {
        let shifts = || shifts.iter().filter_map(|it| Some((*it, mesh.shifts.get(*it)?)));
        let mut steps = vec![Vec3::ZERO; mesh.vertices.len()];
        for (_, shift) in shifts() {
            if let Some(step) = steps.get_mut(shift.corner as usize) {
                *step = shift.position;
            }
        }
        let around = around_places(mesh, &places, &steps);
        for (index, shift) in shifts() {
            let place = places.get(shift.corner as usize).and_then(|it| around.get(*it));
            if let Some((strain, place)) = strains.get_mut(index).zip(place) {
                *strain = *place;
            }
        }
    }
    strains
}

/// The mean of the triangles around each place, when each corner goes one of `steps`.
fn around_places(mesh: &Mesh, places: &[usize], steps: &[Vec3]) -> Vec<[f32; 6]> {
    let mut sums = vec![([0.0_f32; 6], 0.0_f32); mesh.vertices.len()];
    let (triangles, _) = mesh.indices.as_chunks::<3>();
    for triangle in triangles {
        let corners = triangle.map(|it| it as usize);
        let steps = corners.map(|it| steps.get(it).copied().unwrap_or_default());
        if steps == [Vec3::ZERO; 3] {
            continue;
        }
        let ends =
            corners.map(|it| mesh.vertices.get(it).map(|it| it.position).unwrap_or_default());
        let Some((strain, area)) = of_triangle(ends, steps) else { continue };
        for place in corners.iter().filter_map(|it| places.get(*it)) {
            let Some((sum, whole)) = sums.get_mut(*place) else { continue };
            sum.iter_mut().zip(strain).for_each(|(sum, it)| *sum += it * area);
            *whole += area;
        }
    }
    let mean =
        |(sum, whole): ([f32; 6], f32)| sum.map(|it| if whole > 0.0 { it / whole } else { 0.0 });
    sums.into_iter().map(mean).collect()
}

/// How a triangle is stretched when its corners go these steps, and twice its area.
fn of_triangle([a, b, c]: [Vec3; 3], steps: [Vec3; 3]) -> Option<([f32; 6], f32)> {
    let normal = (b - a).cross(c - a);
    let square = normal.length_squared();
    if square <= 0.0 {
        return None;
    }
    // How a step changes along x, y and z: each corner adds its own along its slope.
    let slopes = [c - b, a - c, b - a].map(|side| normal.cross(side) / square);
    let along = |axis: Vec3| {
        let each = slopes.iter().zip(steps).map(|(slope, step)| step * slope.dot(axis));
        each.sum::<Vec3>()
    };
    let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(along);
    let both = |a: f32, b: f32| (a + b) / 2.0;
    let strain = [x.x, y.y, z.z, both(x.y, y.x), both(x.z, z.x), both(y.z, z.y)];
    Some((strain, square.sqrt()))
}

#[cfg(test)]
mod tests {
    use forja_assets::{Material, Shift, Vertex};

    use super::*;

    /// A square whose diagonal has two corners in each place, and what its only shape does to each corner.
    fn square(step: impl Fn(Vec3) -> Vec3) -> Mesh {
        let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let vertices = corners.map(|[x, y]| Vertex {
            position: Vec3::new(x, y, 0.0),
            normal: Vec3::Z,
            uv: [0.0; 2],
            color: [u16::MAX; 4],
            bones: [0; 4],
            weights: [u16::MAX, 0, 0, 0],
        });
        let shift = |(corner, it): (u32, &Vertex)| Shift {
            corner,
            shape: 0,
            position: step(it.position),
            normal: Vec3::ZERO,
        };
        let shifts = (0..).zip(&vertices).map(shift).collect();
        let material = Material::default();
        Mesh { shifts, vertices: vertices.to_vec(), indices: (0..6).collect(), material }
    }

    #[test]
    fn a_shape_presses_the_surface_along_the_way_that_it_goes() {
        let all = |mesh: Mesh, expected: [f32; 6]| {
            for strain in of(&mesh) {
                assert!(
                    strain.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5),
                    "{strain:?}"
                );
            }
        };
        all(square(|it| Vec3::X * it.x * -0.25), [-0.25, 0.0, 0.0, 0.0, 0.0, 0.0]);
        all(square(|it| Vec3::Y * it.x * 0.5), [0.0, 0.0, 0.0, 0.25, 0.0, 0.0]);
        all(square(|_| Vec3::ONE), [0.0; 6]);
    }

    #[test]
    fn what_goes_elsewhere_at_a_seam_is_the_same_at_both_sides() {
        // Only one of the triangles is pressed.
        let strains = of(&square(|it| Vec3::X * (it.x - it.y).max(0.0) * -1.0));
        assert_eq!(strains[0], strains[3]);
        assert_eq!(strains[2], strains[4]);
        assert!(strains[0][0] < -0.4 && strains[5] == [0.0; 6], "{strains:?}");
    }
}
