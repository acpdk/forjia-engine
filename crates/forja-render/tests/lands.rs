//! Ground made of heights. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use forja_assets::Model;
use forja_render::{Art, Frame, Image, Item, MaterialArt, PlacedModel, Renderer};
use forja_schema::{Camera, Coat, Heights, Projection, Shape};
use glam::Vec2;

const SIDE: u32 = 128;
const SIZE: [f32; 3] = [8.0, 2.0, 8.0];

/// A square of heights from 0 to 1, by the column and the row.
fn heights(side: u16, height: impl Fn(f32, f32) -> f32) -> Heights {
    let places = (0..side).flat_map(|row| (0..side).map(move |column| (column, row)));
    let value = |(x, z)| (height(f32::from(x), f32::from(z)) * 65_535.0) as u16;
    Heights { columns: side.into(), values: places.map(value).collect() }
}

/// The ground with a material whose surface is `body`.
fn draw(heights: Heights, body: &str, camera: Camera) -> Image {
    let source = format!("fn surface(at: At, plain: Surface) -> Surface {{\n{body}\n}}\n");
    let material = MaterialArt {
        source,
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    };
    material.check().unwrap();
    let names = ("ground".to_string(), "own".to_string());
    let art = Art {
        models: [(names.0.clone(), Model::of_land(None, SIZE.into()))].into(),
        lands: [(names.0.clone(), Arc::new(heights))].into(),
        coated_models: [names.clone()].into(),
        materials: [(names.1.clone(), material)].into(),
        ..Art::default()
    };
    let ground = PlacedModel {
        model: names.0,
        animation: None,
        expression: BTreeMap::new(),
        coat: Some(Coat { name: names.1, numbers: BTreeMap::new() }),
        item: Item {
            id: 1,
            shape: Shape::Box,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: SIZE,
            color: [1.0; 3],
        },
    };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    let frame = Frame { models: vec![ground], ..Frame::new(camera, [1.0, 0.0, 0.0]) };
    renderer.render(&frame, SIDE, SIDE).unwrap()
}

fn from_above() -> Camera {
    let projection = Projection::Orthographic { height: 6.0 };
    Camera { position: [0.0, 10.0, 0.01], target: [0.0; 3], projection }
}

fn pixel(image: &Image, [x, y]: [u32; 2]) -> [u8; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn the_ground_is_as_high_and_looks_where_its_heights_say() {
    // It goes up 2 metres in 8 along x.
    let ramp = || heights(65, |x, _| x / 64.0);
    let high = "var out = plain; out.is_unlit = true; \
        out.color = vec3f(0, step(0.5, at.world.y), step(-0.5, at.world.y)); return out;";
    let image = draw(ramp(), high, from_above());
    // 6 metres are 128 pixels, so the ground is 0.5 metres high 2 metres to the right: pixel 106.
    for (x, expected) in
        [(15, [0, 0, 0]), (30, [0, 0, 255]), (100, [0, 0, 255]), (112, [0, 255, 255])]
    {
        assert_eq!(pixel(&image, [x, 64]), expected, "{x}");
    }
    let slope = "var out = plain; out.is_unlit = true; \
        out.color = vec3f(0, step(0.002, abs(at.normal.x + 0.242536)), 1); return out;";
    assert_eq!(pixel(&draw(ramp(), slope, from_above()), [64, 64]), [0, 0, 255]);
}

#[test]
fn no_hole_opens_in_the_ground_where_its_detail_changes() {
    let bumps =
        |x: f32, z: f32| Vec2::from_angle(x * 0.9).y * Vec2::from_angle(z * 1.1).x * 0.2 + 0.5;
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    // Low over one side of it, so that several levels of detail are seen at once.
    let camera = Camera { position: [0.0, 1.2, 3.0], target: [0.0, -1.0, 0.0], projection };
    let black = "var out = plain; out.is_unlit = true; out.color = vec3f(0); return out;";
    let image = draw(heights(1_025, bumps), black, camera);
    let holes = (SIDE / 2..SIDE).flat_map(|y| (0..SIDE).map(move |x| [x, y]));
    let holes: Vec<_> = holes.filter(|at| pixel(&image, *at) != [0; 3]).collect();
    assert!(holes.is_empty(), "{holes:?}");
}
