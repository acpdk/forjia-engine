//! What the rain wets. Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Item, PlacedModel, Renderer};
use forja_schema::{Camera, Look, Projection, Rain, Shape, Sun};
use glam::Vec3;

const SIDE: u32 = 200;
/// Metres that the picture shows, and the pixels of one.
const SEEN: f32 = 10.0;
const METRE: f32 = SIDE as f32 / SEEN;

/// A grey floor of 40 metres, as matt as stone.
fn floor() -> Model {
    let corner = |x: f32, z: f32| Vertex {
        position: Vec3::new(x, 0.0, z),
        normal: Vec3::Y,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    };
    let vertices =
        vec![corner(-20.0, -20.0), corner(-20.0, 20.0), corner(20.0, 20.0), corner(20.0, -20.0)];
    let material = Material { metallic: 0.0, roughness: 0.9, ..Material::default() };
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [Vec3::new(-20.0, 0.0, -20.0), Vec3::new(20.0, 0.0, 20.0)];
    Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}

fn item(position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 0, shape: Shape::Box, position, rotation, size, color: [0.5; 3] }
}

/// The floor in even light, seen from the side at 45 degrees, under a roof of 4 metres that is 3 metres high.
fn scene(rain: Option<Rain>, seconds: f32) -> Frame {
    let projection = Projection::Orthographic { height: SEEN };
    let camera = Camera { position: [0.0, 14.0, 14.0], target: [0.0; 3], projection };
    // A low sun, whose shadow of the roof is far from what is under it.
    let sun =
        Sun { direction: [1.0, 0.3, 0.0], color: [0.0; 3], ambient: [0.6; 3], ..Sun::default() };
    let models = vec![PlacedModel {
        model: "floor".to_string(),
        animation: None,
        expression: [].into(),
        coat: None,
        item: item([0.0; 3], [40.0; 3]),
    }];
    let items = vec![item([-3.0, 3.0, 0.0], [4.0, 0.1, 4.0])];
    let look = Some(Look { rain, contact_shade: false, smooth_edges: false, ..Look::default() });
    let empty = Frame::new(camera, [0.0; 3]);
    Frame { items, models, sun, look, tick: 60, tick_seconds: seconds / 60.0, ..empty }
}

/// The light of each pixel.
fn light(frame: &Frame) -> Vec<f32> {
    let mut renderer = Renderer::new().unwrap();
    let models = [("floor".to_string(), floor())].into();
    let looks = frame.look.iter().cloned().collect();
    renderer.load(&Art { models, looks, ..Art::default() }).unwrap();
    renderer.light(frame, SIDE, SIDE).unwrap().into_iter().map(|it| it[1]).collect()
}

/// The mean around a place of the floor, half a metre to each side.
fn around(light: &[f32], x: f32, z: f32) -> f32 {
    let half = SIDE as f32 / 2.0;
    let (across, down) = (x * METRE + half, z * METRE * 0.5_f32.sqrt() + half);
    let near = |middle: f32, by: f32| (middle - by) as usize..(middle + by) as usize;
    let rows =
        near(down, METRE * 0.35).flat_map(|y| near(across, METRE / 2.0).map(move |x| (x, y)));
    let all: Vec<f32> = rows.map(|(x, y)| light[y * SIDE as usize + x]).collect();
    all.iter().sum::<f32>() / all.len() as f32
}

const SOAKED: Rain = Rain { wet: 1.0, falling: 0.0 };

#[test]
fn rain_darkens_stone_under_the_open_sky_and_not_under_a_roof() {
    // With the same shade in both, only the rain changes.
    let dry = light(&scene(Some(Rain { wet: 0.001, falling: 0.0 }), 0.0));
    let wet = light(&scene(Some(SOAKED), 0.0));
    let change = |x, z| around(&wet, x, z) / around(&dry, x, z);
    for (x, z) in [(3.0, 0.0), (1.5, 3.0), (4.0, -3.0)] {
        assert!(change(x, z) < 0.75, "{x} {z}: {}", change(x, z));
    }
    // The picture shows the floor under the roof in front of it.
    for (x, z) in [(-3.0, 1.0), (-2.0, 1.2), (-4.0, 0.8)] {
        assert!((change(x, z) - 1.0).abs() < 0.02, "{x} {z}: {}", change(x, z));
    }
}

#[test]
fn without_water_the_picture_is_the_one_without_rain() {
    let shaded = |rain| {
        let mut frame = scene(rain, 0.0);
        frame.look.as_mut().unwrap().contact_shade = true;
        light(&frame)
    };
    let none = shaded(None);
    let dry = shaded(Some(Rain { wet: 0.0, falling: 1.0 }));
    assert!(none == dry);
}

#[test]
fn drops_move_the_water_only_while_they_fall() {
    let at = |falling, seconds| {
        let mut frame = scene(Some(Rain { wet: 1.0, falling }), seconds);
        frame.sun.color = [1.0; 3];
        light(&frame)
    };
    assert!(at(0.0, 1.0) == at(0.0, 1.4));
    let (before, after) = (at(1.0, 1.0), at(1.0, 1.4));
    assert!(before == at(1.0, 1.0), "the same time gives the same drops");
    assert!(before != after);
}

#[test]
fn water_stays_at_the_foot_of_a_kerb() {
    // A sun whose reflection the camera sees on all the ground: still water shines much more than a wet stone.
    let shine = |height: f32, x: f32| {
        let mut frame = scene(Some(SOAKED), 0.0);
        frame.sun = Sun { direction: [0.0, 1.0, -1.0], color: [1.0; 3], ..frame.sun };
        frame.items = vec![item([5.0, height / 2.0, 0.0], [6.0, height, 30.0])];
        let light = light(&frame);
        (-4_i8..5).map(|z| around(&light, x, f32::from(z))).sum::<f32>()
    };
    // Beside a pavement of 12 centimetres, and beside one that is as high as the road.
    let water = |x| shine(0.12, x) / shine(0.004, x);
    let (near, far) = (water(1.5), water(-1.0));
    assert!(near > 1.5, "{near}");
    assert!((far - 1.0).abs() < 0.01, "{far}");
}
