//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedModel, Renderer};
use forja_schema::{Camera, Colors, Look, Pixels, Projection, Shape, Sun};
use glam::{Quat, Vec3, camera};

const SIDE: u32 = 200;
/// The box over the floor, of a metre.
const THING: Vec3 = Vec3::new(0.0, 1.0, -1.0);
const EYE: Vec3 = Vec3::new(0.3, 1.6, 4.0);

fn floor(roughness: f32) -> Model {
    let corner = |x: f32, z: f32| Vertex {
        position: Vec3::new(x, 0.0, z),
        normal: Vec3::Y,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    };
    let vertices = vec![corner(0.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0), corner(1.0, 0.0)];
    let material = Material { metallic: 1.0, roughness, ..Material::default() };
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [Vec3::ZERO, Vec3::new(1.0, 0.0, 1.0)];
    Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}

fn renderer(pixels: Option<Pixels>) -> Renderer {
    let models = [("polished", 0.0), ("satin", 0.3), ("matt", 1.0)];
    let models = models.map(|(name, rough)| (name.to_string(), floor(rough))).into();
    let mut renderer = Renderer::new().unwrap();
    let looks = vec![Look { bounced_light: true, ..Look::default() }];
    renderer.load(&Art { models, pixels, looks, ..Art::default() }).unwrap();
    renderer
}

fn item(position: Vec3, size: f32, color: [f32; 3]) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 0, shape: Shape::Box, position: position.into(), rotation, size: [size; 3], color }
}

/// A red box over a floor, under a grey sky that gives the only light.
fn frame(floor: &str, mirrors: bool) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 50.0 };
    let camera = Camera { position: EYE.into(), target: [0.0; 3], projection };
    // Vivid colours take away what every surface reflects, so that a mirror has only what it shows.
    let colors = Some(Colors::Vivid);
    let look =
        Look { mirrors, colors, contact_shade: false, smooth_edges: false, ..Look::default() };
    Frame {
        items: vec![item(THING, 1.0, [0.5, 0.0, 0.0])],
        models: vec![PlacedModel {
            model: floor.to_string(),
            coat: None,
            animation: None,
            expression: BTreeMap::new(),
            item: item(Vec3::ZERO, 6.0, [1.0; 3]),
        }],
        sun: Sun { color: [0.0; 3], ambient: [0.5; 3], ..Sun::default() },
        look: Some(look),
        ..Frame::new(camera, [0.5; 3])
    }
}

/// The colour where a point of the scene is seen.
fn seen_at(image: &Image, point: Vec3) -> [u8; 3] {
    let view = camera::rh::view::look_at_mat4(EYE, Vec3::ZERO, Vec3::Y);
    let lens = camera::rh::proj::directx::perspective(50_f32.to_radians(), 1.0, 0.1, 1_000.0);
    let place = lens.mul_mat4(&view).project_point3(point);
    let pixel = |part: f32| ((part * 0.5 + 0.5) * SIDE as f32) as usize;
    let start = (pixel(-place.y) * SIDE as usize + pixel(place.x)) * 4;
    image.rgba[start..start + 3].try_into().unwrap()
}

/// The middle of the front of the box, and the same as far under the floor.
fn front_and_its_reflection(image: &Image) -> [[u8; 3]; 2] {
    let front = THING + Vec3::Z * 0.5;
    [front, front * Vec3::new(1.0, -1.0, 1.0)].map(|point| seen_at(image, point))
}

#[test]
fn a_polished_floor_shows_what_is_over_it_where_it_should() {
    let renderer = renderer(None);
    let room = item(Vec3::ZERO, 12.0, [1.0; 3]);
    for rooms in [Vec::new(), vec![room]] {
        let look = |mirrors| {
            let frame = Frame { rooms: rooms.clone(), ..frame("polished", mirrors) };
            renderer.render(&frame, SIDE, SIDE).unwrap()
        };
        let [front, reflection] = front_and_its_reflection(&look(true));
        let near = front.iter().zip(reflection).all(|(a, b)| a.abs_diff(b) < 12);
        assert!(near, "{front:?} {reflection:?}");
        let [_, without] = front_and_its_reflection(&look(false));
        if rooms.is_empty() {
            assert!(without[1] > 40, "only the picture knows it: {without:?}");
        }
        // Beside the reflection of the box the floor is as it was.
        let beside = Vec3::new(2.0, 0.0, 1.0);
        let [with, without] = [true, false].map(|mirrors| seen_at(&look(mirrors), beside));
        assert_eq!(with, without);
    }
}

#[test]
fn a_polished_floor_shows_what_is_over_it_where_things_leave_out_the_sky() {
    let renderer = renderer(None);
    let mut frame = frame("polished", true);
    // A roof over everything, with the camera under it.
    frame.items.push(item(Vec3::Y * 8.4, 12.0, [0.1; 3]));
    frame.look = frame.look.map(|look| Look { bounced_light: true, exposure: 2.0, ..look });
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    let [front, reflection] = front_and_its_reflection(&image);
    let near = front.iter().zip(reflection).all(|(a, b)| a.abs_diff(b) < 12);
    assert!(near, "{front:?} {reflection:?}");
}

#[test]
fn a_rougher_floor_blurs_what_it_shows_and_a_matt_one_shows_nothing() {
    let renderer = renderer(None);
    let look = |floor, mirrors| renderer.render(&frame(floor, mirrors), SIDE, SIDE).unwrap();
    // How fast the colour changes at the edge of the reflection.
    let sharpest = |floor| {
        let image = look(floor, true);
        let greens = |y: u32| {
            let row = &image.rgba[(y * SIDE * 4) as usize..][..SIDE as usize * 4];
            row.chunks(4).map(|pixel| pixel[1]).collect::<Vec<_>>()
        };
        let step = |row: &[u8]| row.windows(2).map(|it| it[0].abs_diff(it[1])).max().unwrap();
        // Rows of the reflection of the front of the box, far from the box.
        step(&greens(SIDE * 7 / 10))
    };
    let (polished, satin) = (sharpest("polished"), sharpest("satin"));
    assert!(satin > 0 && u32::from(satin) * 2 < u32::from(polished), "{satin} {polished}");
    assert!(look("matt", true) == look("matt", false));
}

#[test]
fn pixel_art_has_no_reflections_of_the_picture() {
    let pixels = Pixels { width: 100, height: 100, palette: Vec::new() };
    let renderer = renderer(Some(pixels));
    let look = |mirrors| renderer.render(&frame("polished", mirrors), SIDE, SIDE).unwrap();
    assert!(look(true) == look(false));
}
