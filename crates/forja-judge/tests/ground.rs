//! Ground made of heights and models in many places give the same light as their triangles one by one.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::disallowed_methods)]
#![allow(clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::sync::Arc;

use forja_assets::{Alpha, Material, Mesh, Model, Texture, TextureUse, Vertex, Wrap};
use forja_judge::{Judge, Reference};
use forja_render::{Art, Frame, Item, PlacedGroup, PlacedModel};
use forja_schema::{Camera, Heights, Projection, Shape, Sun};
use glam::{Quat, Vec3};

const COUNT: [usize; 2] = [38, 27];
const SIZE: Vec3 = Vec3::new(20.0, 6.0, 14.0);

fn frame() -> Frame {
    let camera = Camera {
        position: [3.0, 7.0, 13.0],
        target: [1.0, 1.0, 0.0],
        projection: Projection::Perspective { fov_degrees: 60.0 },
    };
    Frame {
        sun: Sun { direction: [0.6, 0.5, 0.3], ..Sun::default() },
        ..Frame::new(camera, [0.2; 3])
    }
}

fn placed(name: &str, position: Vec3, size: Vec3, turn: Quat) -> PlacedModel {
    let item = Item {
        id: 7,
        shape: Shape::Box,
        position: position.into(),
        rotation: turn.to_array(),
        size: size.into(),
        color: [0.9, 0.7, 0.8],
    };
    let expression = BTreeMap::new();
    PlacedModel { model: name.into(), animation: None, expression, coat: None, item }
}

fn vertex(position: Vec3, normal: Vec3, uv: [f32; 2]) -> Vertex {
    Vertex { position, normal, uv, color: [u16::MAX; 4], bones: [0; 4], weights: [0; 4] }
}

fn picture(frame: &Frame, art: &Art) -> Reference {
    Judge::of_art(frame, art).picture(48, 36, 16)
}

/// No pixel is far from the other: a ray may end on the other side of an edge, but few do.
fn assert_same(a: &Reference, b: &Reference) {
    let is_far = |(a, b): &(&Vec3, &Vec3)| (*a - *b).abs().max_element() > 0.02;
    let far = a.light.iter().zip(&b.light).filter(is_far).count();
    assert!(far <= a.light.len() / 100, "{far} of {} pixels are not the same", a.light.len());
}

fn hills() -> Heights {
    let height = |row: usize, column: usize| {
        let (x, z) = (column as f32 * 0.4, row as f32 * 0.5);
        ((x.sin() * z.cos() * 0.4 + 0.5) * 65535.0) as u16
    };
    let values = (0..COUNT[1]).flat_map(|row| (0..COUNT[0]).map(move |it| height(row, it)));
    Heights { columns: COUNT[0], values: values.collect() }
}

fn image() -> Texture {
    let pixels = (0..64_u32).flat_map(|it| [(it * 4) as u8, 200, 255 - (it * 3) as u8, 255]);
    Texture { rgba: pixels.collect(), width: 8, height: 8 }
}

/// The ground as a model with all its triangles.
fn as_triangles(heights: &Heights, ground: &Model) -> Model {
    let [columns, rows] = COUNT;
    let at = |column: usize, row: usize| {
        let share = [column as f32 / (columns - 1) as f32, row as f32 / (rows - 1) as f32];
        let height = f32::from(heights.values[row * columns + column]) / 65535.0;
        Vec3::new(share[0] - 0.5, height - 0.5, share[1] - 0.5) * SIZE
    };
    let mut mesh = Mesh { material: ground.meshes[0].material.clone(), ..Mesh::default() };
    for (row, column) in (0..rows).flat_map(|row| (0..columns).map(move |it| (row, it))) {
        let place = at(column, row);
        let east = at((column + 1).min(columns - 1), row) - at(column.max(1) - 1, row);
        let south = at(column, (row + 1).min(rows - 1)) - at(column, row.max(1) - 1);
        let uv = [place.x / SIZE.x + 0.5, place.z / SIZE.z + 0.5];
        mesh.vertices.push(vertex(place, south.cross(east).normalize(), uv));
        if row + 1 < rows && column + 1 < columns {
            let first = (row * columns + column) as u32;
            let below = first + columns as u32;
            mesh.indices.extend([first, below, first + 1, below + 1, first + 1, below]);
        }
    }
    Model { meshes: vec![mesh], ..ground.clone() }
}

#[test]
fn a_ground_of_heights_is_lit_as_its_triangles() {
    let heights = hills();
    let ground = Model::of_land(Some(image()), SIZE);
    let mut frame = frame();
    let ball =
        Item { shape: Shape::Ball, ..placed("", Vec3::Y * 4.0, Vec3::ONE, Quat::IDENTITY).item };
    frame.items.push(ball);
    frame.models.push(placed("land/hills", Vec3::new(0.5, 1.0, -1.0), SIZE, Quat::IDENTITY));
    let name = || "land/hills".to_string();
    let whole = as_triangles(&heights, &ground);
    let triangles = Art { models: [(name(), whole)].into(), ..Art::default() };
    let heights = Art {
        models: [(name(), ground)].into(),
        lands: [(name(), Arc::new(heights))].into(),
        ..Art::default()
    };
    let count = |art: &Art| Judge::of_art(&frame, art).triangles();
    assert_eq!(count(&heights), count(&triangles));
    assert_same(&picture(&frame, &heights), &picture(&frame, &triangles));
}

/// Two leaves with holes.
fn plant() -> Model {
    let color =
        TextureUse { index: 0, wrap_u: Wrap::Repeat, wrap_v: Wrap::Repeat, is_pixelated: true };
    let mut leaves = image();
    leaves.rgba.iter_mut().skip(3).step_by(12).for_each(|it| *it = 0);
    let material = Material {
        base_texture: Some(color),
        alpha: Alpha::Mask(0.5),
        double_sided: true,
        ..Material::default()
    };
    let mut mesh = Mesh { material, ..Mesh::default() };
    for (first, side) in [(0, Vec3::X), (4, Vec3::Z)] {
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let normal = side.cross(Vec3::Y);
            mesh.vertices.push(vertex(
                side * x + Vec3::Y * y,
                normal,
                [x / 2.0 + 0.5, 0.5 - y / 2.0],
            ));
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|it| first + it));
    }
    Model {
        meshes: vec![mesh],
        textures: vec![Arc::new(leaves)],
        rig: None,
        bounds: [Vec3::NEG_ONE, Vec3::ONE],
        ignored: Vec::new(),
    }
}

#[test]
fn a_model_in_many_places_is_lit_as_many_models() {
    let art = Art { models: [("plant".to_string(), plant())].into(), ..Art::default() };
    let mut frame = frame();
    let floor = placed("", Vec3::NEG_Y * 0.5, Vec3::new(30.0, 1.0, 30.0), Quat::IDENTITY).item;
    frame.items.push(floor);
    let (middle, turn, size) =
        (Vec3::new(1.0, 0.2, 0.0), Quat::from_rotation_y(0.4), Vec3::splat(1.5));
    let copies: Vec<[f32; 5]> = (0..60_u8)
        .map(f32::from)
        .map(|it| [it % 10.0 - 5.0, 0.0, it / 8.0 - 4.0, it * 37.0, 0.5 + it / 60.0])
        .collect();
    let mut alone = frame.clone();
    alone.models.extend(copies.iter().map(|[x, y, z, degrees, scale]| {
        let place = middle + turn * Vec3::new(*x, *y + size.y * scale / 2.0, *z);
        let turn = turn * Quat::from_rotation_y(degrees.to_radians());
        placed("plant", place, size * *scale, turn)
    }));
    frame
        .groups
        .push(PlacedGroup { model: placed("plant", middle, size, turn), copies: Arc::new(copies) });
    let count = |frame: &Frame| Judge::of_art(frame, &art).triangles();
    assert_eq!(count(&frame), count(&alone));
    assert_same(&picture(&frame, &art), &picture(&alone, &art));
}
