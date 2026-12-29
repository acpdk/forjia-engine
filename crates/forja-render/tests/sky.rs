//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedModel, Renderer};
use forja_schema::{Camera, Fog, Projection, Shape, Sky, Sun};
use glam::{Quat, Vec3};

const SIDE: u32 = 64;
const RED: [f32; 3] = [1.0, 0.0, 0.0];
const GREEN: [f32; 3] = [0.0, 1.0, 0.0];
const BLUE: [f32; 3] = [0.0, 0.0, 1.0];

/// Looks at -z from the centre, under a blue sky with a green horizon and a red ground.
fn frame() -> Frame {
    let projection = Projection::Perspective { fov_degrees: 90.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    let sun = Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() };
    let sky = Some(Sky { top: BLUE, horizon: GREEN, ground: RED });
    Frame { sun, sky, ..Frame::new(camera, [1.0; 3]) }
}

fn draw(material: Material, frame: &Frame) -> Image {
    let corner = |x, y| Vertex {
        position: Vec3::new(x, y, 0.0),
        normal: Vec3::Z,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [0; 4],
    };
    let vertices = vec![corner(0.0, 0.0), corner(2.0, 0.0), corner(2.0, 2.0), corner(0.0, 2.0)];
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [Vec3::ZERO, Vec3::new(2.0, 2.0, 0.0)];
    let model =
        Model { meshes: vec![mesh], textures: Vec::new(), bounds, rig: None, ignored: Vec::new() };
    let mut renderer = Renderer::new().unwrap();
    let models = [("sheet".to_string(), model)].into();
    renderer.load(&Art { models, ..Art::default() }).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

/// The middle of the picture with a sheet of `material` that leans back or forth `degrees`.
fn sheet(material: Material, degrees: f32) -> [u8; 3] {
    let mut frame = frame();
    let rotation = Quat::from_rotation_x(-degrees.to_radians()).to_array();
    let item = Item {
        id: 0,
        shape: Shape::Box,
        position: [0.0, 0.0, -3.0],
        rotation,
        size: [2.0; 3],
        color: [1.0; 3],
    };
    frame.models = vec![PlacedModel {
        model: "sheet".to_string(),
        item,
        animation: None,
        expression: BTreeMap::new(),
    }];
    pixel(&draw(material, &frame), SIDE / 2, SIDE / 2)
}

#[test]
fn the_sky_goes_from_the_ground_to_the_top_around_the_camera() {
    let mut frame = frame();
    let image = draw(Material::default(), &frame);
    let [high, middle, low] = [2, 31, 60].map(|row| pixel(&image, 32, row));
    assert!(high[2] > high[1] && high[0] == 0, "{high:?}");
    assert!(middle[1] > 200 && middle[1] > middle[2], "{middle:?}");
    assert_eq!(low, [255, 0, 0]);
    // It stays in its place when the camera turns.
    frame.camera.target = [1.0, 1.0, 0.0];
    let up = pixel(&draw(Material::default(), &frame), 32, 32);
    assert!(up.iter().zip(high).all(|(a, b)| a.abs_diff(b) <= 4), "{up:?} {high:?}");
    // Without perspective every pixel looks the same way.
    frame.camera.projection = Projection::Orthographic { height: 4.0 };
    let flat = draw(Material::default(), &frame);
    assert_eq!(pixel(&flat, 3, 3), pixel(&flat, 60, 60));
}

#[test]
fn the_sun_is_seen_in_the_sky_but_not_under_the_horizon() {
    let mut frame = frame();
    frame.sun.color = [1.0; 3];
    frame.sun.direction = [0.0, 0.02, -1.0];
    let count = |frame: &Frame| {
        let image = draw(Material::default(), frame);
        image.rgba.chunks(4).filter(|it| it[..3] == [255; 3]).count()
    };
    frame.camera.projection = Projection::Perspective { fov_degrees: 5.0 };
    let seen = count(&frame);
    assert!((130..340).contains(&seen), "{seen}");
    frame.sun.direction = [0.0, -0.02, -1.0];
    assert_eq!(count(&frame), 0);
}

#[test]
fn metal_reflects_the_sky_where_it_looks() {
    let metal = |roughness| Material { metallic: 1.0, roughness, ..Material::default() };
    let up = sheet(metal(0.1), 40.0);
    assert!(up[2] > 200 && up[0] < 30, "the top: {up:?}");
    let down = sheet(metal(0.1), -40.0);
    assert!(down[0] > 200 && down[2] < 30, "the ground: {down:?}");
    // A rough one mixes everything around, so it has more green for its blue. It sends back about a third
    // of the light, so it is darker too.
    let rough = sheet(metal(1.0), 40.0);
    let green = |it: [u8; 3]| f32::from(it[1]) / f32::from(it[2]);
    assert!(rough[2] < up[2] && green(rough) > green(up) + 0.15, "{rough:?} {up:?}");
}

#[test]
fn the_sky_lights_each_side_with_its_colour() {
    let plain = Material { metallic: 0.0, roughness: 1.0, ..Material::default() };
    let (up, down) = (sheet(plain.clone(), 60.0), sheet(plain, -60.0));
    assert!(up[2] > down[2] + 80 && down[0] > up[0] + 80, "{up:?} {down:?}");
}

#[test]
fn fog_takes_the_colour_of_the_horizon() {
    let mut frame = frame();
    let item = Item {
        id: 0,
        shape: Shape::Box,
        position: [0.0, 0.0, -50.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: [90.0, 90.0, 1.0],
        color: [0.0; 3],
    };
    frame.items = vec![item];
    frame.fog = Some(Fog { visibility: 5.0, color: None, height: None, lit: false });
    assert_eq!(pixel(&draw(Material::default(), &frame), 32, 32), [0, 255, 0]);
}
