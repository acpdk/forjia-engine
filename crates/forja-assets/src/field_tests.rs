#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use super::*;
use crate::Vertex;

/// A box around the centre, open to `-Z` when it `is_open`, whose sides look outwards.
fn cuboid(size: Vec3, is_open: bool) -> Mesh {
    let mut mesh = Mesh::default();
    for (axis, sign) in [0, 1, 2].into_iter().flat_map(|axis| [(axis, 1.0), (axis, -1.0)]) {
        if is_open && axis == 2 && sign < 0.0 {
            continue;
        }
        let mut normal = Vec3::ZERO;
        normal[axis] = sign;
        let across = normal.any_orthonormal_vector();
        let up = normal.cross(across);
        let first = mesh.vertices.len() as u32;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            mesh.vertices.push(Vertex {
                position: (normal + across * x + up * y) * size / 2.0,
                normal,
                uv: [x / 2.0 + 0.5, y / 2.0 + 0.5],
                color: [u16::MAX; 4],
                bones: [0; 4],
                weights: [0; 4],
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|it| first + it));
    }
    mesh
}

fn model(mesh: Mesh, size: Vec3) -> Model {
    let bounds = [-size / 2.0, size / 2.0];
    Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}

/// The middle of each cell, with what it knows.
fn cells(field: &Field) -> Vec<(Vec3, FieldCell)> {
    let UVec3 { x, y, z } = field.size;
    let places = (0..z).flat_map(|z| (0..y).flat_map(move |y| (0..x).map(move |x| (x, y, z))));
    let middle =
        |at: (u32, u32, u32)| field.corner + (UVec3::from(at).as_vec3() + 0.5) * field.cell;
    places.map(middle).zip(field.cells.iter().copied()).collect()
}

#[test]
fn each_cell_knows_how_far_the_surface_is_and_whether_it_is_inside() {
    let size = Vec3::new(4.0, 2.0, 8.0);
    let field = model(cuboid(size, false), size).field().unwrap();
    assert_eq!(field.cells.len() as u32, field.size.element_product());
    for (place, cell) in cells(&field) {
        let away = place.abs() - size / 2.0;
        let real = away.max(Vec3::ZERO).length() + away.max_element().min(0.0);
        assert!(
            (cell.distance - real).abs() < field.cell * 0.4,
            "{place} {} {real}",
            cell.distance
        );
    }
}

#[test]
fn a_model_that_air_enters_is_hollow_and_a_thin_one_has_no_inside() {
    let size = Vec3::splat(4.0);
    let open = model(cuboid(size, true), size).field().unwrap();
    assert!(cells(&open).iter().all(|(_, cell)| cell.distance >= 0.0));
    let flat = Vec3::new(4.0, 0.0, 4.0);
    let mut mesh = cuboid(flat, false);
    mesh.indices.truncate(24);
    let field = model(mesh, flat).field().unwrap();
    assert_eq!(field.size.y, 3);
    assert!(cells(&field).iter().all(|(_, cell)| cell.distance >= 0.0));
}

#[test]
fn a_cell_has_the_mean_colour_and_light_of_the_surface_and_not_of_its_holes() {
    let size = Vec3::splat(2.0);
    let mut mesh = cuboid(size, false);
    let wrap_u = Wrap::Repeat;
    let texture = TextureUse { index: 0, wrap_u, wrap_v: wrap_u, is_pixelated: false };
    mesh.material = Material {
        base_color: [0.5, 1.0, 1.0, 1.0],
        base_texture: Some(texture),
        emissive: [0.0, 3.0, 0.0],
        alpha: Alpha::Mask(0.5),
        ..Material::default()
    };
    let mut model = model(mesh, size);
    // Its left half is white, and its right half is a hole.
    let rgba = vec![255, 255, 255, 255, 255, 0, 0, 0];
    model.textures.push(std::sync::Arc::new(Texture { width: 2, height: 1, rgba }));
    let field = model.field().unwrap();
    for (_, cell) in cells(&field) {
        assert!(cell.color.abs_diff_eq(Vec3::new(0.5, 1.0, 1.0), 0.001), "{}", cell.color);
        assert!(cell.emissive.abs_diff_eq(Vec3::new(0.0, 3.0, 0.0), 0.001), "{}", cell.emissive);
    }
    let [first, _] = [0, 1].map(|it| cells(&field)[it]);
    assert!(first.1.distance > 0.0);
    model.meshes[0].material.alpha = Alpha::Blend;
    assert_eq!(model.field(), None);
}

#[test]
fn a_model_of_any_size_has_few_cells() {
    for side in [0.001, 0.3, 5.0, 60.0, 9000.0] {
        let size = Vec3::splat(side);
        let field = model(cuboid(size, false), size).field().unwrap();
        assert!((26..=98).contains(&field.size.x), "{side}: {}", field.size);
        assert!(field.size.x as f32 * field.cell >= side);
    }
    assert_eq!(model(Mesh::default(), Vec3::ZERO).field(), None);
}

#[test]
fn a_wide_ground_has_small_cells_and_no_more_of_them_than_the_largest_cube() {
    let most = 98 * 98 * 98;
    // The size, and the largest cell that it may have.
    for (size, cell) in [
        (Vec3::new(30.0, 1.0, 30.0), 0.25),
        (Vec3::new(380.0, 13.7, 260.0), 1.3),
        (Vec3::new(9000.0, 0.0, 9000.0), 17.0),
        (Vec3::new(9000.0, 2.0, 2.0), 0.5),
    ] {
        let field = model(cuboid(size, false), size).field().unwrap();
        assert!(field.cell <= cell && field.cell >= CELL_METRES, "{size}: {}", field.cell);
        assert!(field.cells.len() <= most, "{size}: {}", field.size);
        assert!((field.size.as_vec3() * field.cell).cmpge(size).all());
    }
}
