//! Scenes whose light has an exact answer, worked out by hand.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::f32::consts::PI;

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_judge::Judge;
use forja_render::{Art, Frame, Item, PlacedCoat, PlacedLamp, PlacedModel};
use forja_schema::{Camera, Coat, Fog, Lamp, Projection, Shape, Sky, Sun};
use glam::{Quat, Vec3};

type Models = BTreeMap<String, Model>;

fn frame(eye: Vec3, target: Vec3) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 20.0 };
    let camera = Camera { position: eye.into(), target: target.into(), projection };
    let sun = Sun { color: [0.0; 3], ambient: [0.0; 3], shadows: true, ..Sun::default() };
    Frame { sun, ..Frame::new(camera, [0.0; 3]) }
}

fn thing(shape: Shape, position: Vec3, size: Vec3, color: [f32; 3]) -> Item {
    let (position, rotation) = (position.into(), Quat::IDENTITY.to_array());
    Item { id: 0, shape, position, rotation, size: size.into(), color }
}

/// Four corners, counter-clockwise seen from the side that is its front.
fn quad(mesh: &mut Mesh, corners: [Vec3; 4], normals: [Vec3; 4]) {
    let first = mesh.vertices.len() as u32;
    mesh.vertices.extend(corners.into_iter().zip(normals).map(|(position, normal)| Vertex {
        position,
        normal,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [0; 4],
    }));
    mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|it| first + it));
}

/// A model of a mesh, which keeps the size that it has.
fn model(mesh: Mesh) -> (Models, PlacedModel) {
    let places = || mesh.vertices.iter().map(|it| it.position);
    let bounds =
        [places().fold(Vec3::INFINITY, Vec3::min), places().fold(Vec3::NEG_INFINITY, Vec3::max)];
    let item = thing(Shape::Box, (bounds[0] + bounds[1]) / 2.0, bounds[1] - bounds[0], [1.0; 3]);
    let model =
        Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() };
    let placed = PlacedModel {
        model: "it".to_string(),
        animation: None,
        expression: BTreeMap::new(),
        coat: None,
        item,
    };
    ([("it".to_string(), model)].into(), placed)
}

/// A ball of one metre of radius with `count` slices. With `inside` it is seen from its middle.
fn ball(count: u32, inside: bool, material: Material) -> Mesh {
    let mut mesh = Mesh { material, ..Mesh::default() };
    let at = |row: u32, slice: u32| {
        let (up, around) = (
            PI * (row as f32 / count as f32 - 0.5),
            2.0 * PI * (slice % (2 * count)) as f32 / (2 * count) as f32,
        );
        Vec3::new(up.cos() * around.sin(), up.sin(), up.cos() * around.cos())
    };
    for (row, slice) in (0..count).flat_map(|row| (0..2 * count).map(move |it| (row, it))) {
        let mut corners =
            [at(row, slice), at(row, slice + 1), at(row + 1, slice + 1), at(row + 1, slice)];
        if inside {
            corners.reverse();
        }
        quad(&mut mesh, corners, corners.map(|it| if inside { -it } else { it }));
    }
    mesh
}

/// A surface that sends the same to every side, without shine.
fn matt(color: f32, emissive: f32) -> Material {
    // A metal without colour reflects nothing, but its glow stays; colour comes as a shape instead.
    let base_color = [color, color, color, 1.0];
    Material {
        base_color,
        emissive: [emissive; 3],
        metallic: 1.0,
        roughness: 1.0,
        ..Material::default()
    }
}

/// The mean light of a picture, and its noise.
fn mean(frame: &Frame, models: &Models, side: u32, paths: u32) -> Vec3 {
    let picture = Judge::new(frame, models).picture(side, side, paths);
    picture.light.iter().sum::<Vec3>() / picture.light.len() as f32
}

fn near(found: f32, right: f32, part: f32) {
    assert!((found / right - 1.0).abs() < part, "{found} instead of {right}");
}

#[test]
fn a_ball_in_an_even_light_has_its_colour() {
    let mut frame = frame(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO);
    frame.sun.ambient = [2.0; 3];
    frame.items = vec![thing(Shape::Ball, Vec3::ZERO, Vec3::splat(4.0), [0.8, 0.5, 0.1])];
    let light = mean(&frame, &Models::new(), 8, 64);
    for (found, color) in light.to_array().into_iter().zip([0.8, 0.5, 0.1]) {
        // A ball of few flat triangles loses 0.3 % of the light where it turns away from the eye.
        near(found, 2.0 * color, 0.005);
    }
}

#[test]
fn the_sun_and_a_lamp_light_a_floor_by_their_angle_and_distance() {
    let floor = thing(Shape::Box, Vec3::new(0.0, -0.5, 0.0), Vec3::new(99.0, 1.0, 99.0), [0.5; 3]);
    let mut frame = frame(Vec3::new(0.0, 10.0, 0.1), Vec3::ZERO);
    frame.camera.projection = Projection::Perspective { fov_degrees: 1.0 };
    frame.items = vec![floor];
    frame.sun.color = [3.0; 3];
    frame.sun.direction = [3.0, 4.0, 0.0];
    near(mean(&frame, &Models::new(), 4, 4).x, 0.5 * 3.0 * 0.8, 0.001);
    frame.sun.color = [0.0; 3];
    let lamp = Lamp { color: [7.0; 3], reach: 1000.0, shadows: true, ..Lamp::default() };
    let item = thing(Shape::Box, Vec3::new(4.0, 3.0, 0.0), Vec3::splat(0.1), [1.0; 3]);
    frame.lamps = vec![PlacedLamp { lamp, item }];
    near(mean(&frame, &Models::new(), 4, 4).x, 0.5 * 7.0 / 25.0 * 0.6, 0.01);
    // A roof between them.
    frame.items.push(thing(Shape::Box, Vec3::new(2.0, 1.5, 0.0), Vec3::splat(0.4), [0.0; 3]));
    assert_eq!(mean(&frame, &Models::new(), 4, 4).x, 0.0);
}

#[test]
fn a_floor_gets_four_fifths_of_the_top_of_the_sky() {
    // The light from a height h counts as h, and its colour goes with the root of h.
    let mut frame = frame(Vec3::new(0.0, 5.0, 0.1), Vec3::ZERO);
    frame.sky = Some(Sky { top: [1.0, 0.0, 0.0], horizon: [0.0, 1.0, 0.0], ground: [9.0; 3] });
    let floor = Vec3::new(99.0, 1.0, 99.0);
    frame.items = vec![thing(Shape::Box, Vec3::new(0.0, -0.5, 0.0), floor, [1.0; 3])];
    let light = mean(&frame, &Models::new(), 16, 400);
    near(light.x, 0.8, 0.005);
    // The first hundredth of the height mixes it with the ground.
    near(light.y, 0.2, 0.02);
}

#[test]
fn a_shining_square_lights_a_floor_as_its_form_factor_says() {
    // A square of 2 metres, 1 metre above the point under its middle.
    let mut mesh = Mesh { material: matt(0.0, 5.0), ..Mesh::default() };
    let ends = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    quad(&mut mesh, ends.map(|(x, z)| Vec3::new(x, 1.0, z)), [Vec3::NEG_Y; 4]);
    let (models, placed) = model(mesh);
    let mut frame = frame(Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO);
    frame.models = vec![placed];
    let judge = Judge::new(&frame, &models);
    let light = judge.arriving(Vec3::ZERO, Vec3::Y, 400_000, 1).x;
    // Four times that of a corner of a rectangle of 1 x 1 at 1 metre.
    let root = 2.0_f32.sqrt();
    let corner = 2.0 * (1.0 / root) * (1.0 / root).atan() / (2.0 * PI);
    near(light, 5.0 * 4.0 * corner, 0.006);
}

#[test]
fn light_bounces_in_a_closed_ball_as_the_sum_of_all_its_bounces() {
    // Each point of a ball gets the same from all the others, so the light is e / (1 - share).
    for color in [0.3_f32, 0.8] {
        // Not a metal: it also reflects 4 % or more, which here only changes who sends the light.
        let base_color = [color, color, color, 1.0];
        let shiny = Material { base_color, metallic: 0.0, roughness: 1.0, ..Material::default() };
        let (models, placed) = model(ball(64, true, shiny));
        let mut frame = frame(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0));
        frame.models = vec![placed];
        let lamp = Lamp { color: [1.0; 3], reach: 1000.0, shadows: true, ..Lamp::default() };
        let item = thing(Shape::Box, Vec3::ZERO, Vec3::splat(0.1), [1.0; 3]);
        frame.lamps = vec![PlacedLamp { lamp, item }];
        let picture = Judge::new(&frame, &models).picture(8, 8, 3000);
        let mean = |it: &[Vec3]| it.iter().map(|it| it.x).sum::<f32>() / 64.0;
        // What a matt ball would have: the shine adds a little, less than its whole share.
        let (light, direct) = (mean(&picture.light), mean(&picture.direct));
        let least = color / (1.0 - color);
        let most = (color + 0.06) / (1.0 - color - 0.06);
        assert!(light > least && light < most, "{color}: {least} < {light} < {most}");
        assert!(direct > color && direct < color + 0.06, "{direct}");
    }
}

#[test]
fn a_closed_room_of_shapes_has_the_light_of_all_its_bounces() {
    // Six boxes around a cube of 2 metres. All the light that arrives leaves or stays, so the mean of
    // what arrives in all the walls is that of the lamp over 1 - share.
    let share = 0.5;
    let mut frame = frame(Vec3::ZERO, Vec3::Z);
    for normal in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
        let size = Vec3::splat(6.0) - normal.abs() * 4.0;
        frame.items.push(thing(Shape::Box, normal * 2.0, size, [share; 3]));
    }
    let lamp = Lamp { color: [1.0; 3], reach: 1000.0, shadows: true, ..Lamp::default() };
    let item = thing(Shape::Box, Vec3::ZERO, Vec3::splat(0.1), [1.0; 3]);
    frame.lamps = vec![PlacedLamp { lamp, item }];
    let models = Models::new();
    let judge = Judge::new(&frame, &models);
    let count = 24;
    let mut around = 0.0;
    for index in 0..count * count {
        let at = |it: u32| (it as f32 + 0.5) / count as f32 * 2.0 - 1.0;
        let place = Vec3::new(at(index % count), at(index / count), 1.0);
        around += judge.arriving(place, Vec3::NEG_Z, 500, u64::from(index)).x;
    }
    around /= (count * count) as f32;
    // The lamp sends 4 pi to 24 square metres; the engine counts light without the pi of a surface.
    let direct = 4.0 * PI / 24.0;
    near(around, direct * share / (1.0 - share), 0.01);
}

/// The share of an even light that a metal sends to an eye, by adding every direction in small steps.
fn metal_by_steps(roughness: f32, to_eye: f32) -> f32 {
    let a2 = f64::from(roughness).powi(4);
    let to_eye = f64::from(to_eye);
    let eye = [(1.0 - to_eye * to_eye).sqrt(), 0.0, to_eye];
    // Steps over the tiny mirrors, which are fine where they matter.
    let (rows, columns) = (2000, 720);
    let mut sum = 0.0;
    for row in 0..rows {
        // As many of them in each step.
        let part = (f64::from(row) + 0.5) / f64::from(rows);
        let up2 = (1.0 - part) / (1.0 + (a2 - 1.0) * part);
        let (up, flat) = (up2.sqrt(), (1.0 - up2).sqrt());
        for column in 0..columns {
            let angle = (f64::from(column) + 0.5) / f64::from(columns) * std::f64::consts::TAU;
            let half = [flat * angle.cos(), flat * angle.sin(), up];
            let on = eye[0] * half[0] + eye[2] * half[2];
            let to_light = 2.0 * on * up - to_eye;
            if on <= 0.0 || to_light <= 0.0 {
                continue;
            }
            let hidden = to_light * (to_eye * to_eye * (1.0 - a2) + a2).sqrt()
                + to_eye * (to_light * to_light * (1.0 - a2) + a2).sqrt();
            // Visibility times what turns mirrors into directions.
            sum += 0.5 / hidden * to_light * 4.0 * on / up;
        }
    }
    (sum / f64::from(rows * columns)) as f32
}

#[test]
fn a_white_metal_sends_what_adding_every_direction_gives() {
    for (roughness, degrees) in [(0.05, 20.0), (0.3, 70.0), (0.6, 45.0), (1.0, 60.0), (1.0, 5.0)] {
        let material =
            Material { base_color: [1.0; 4], metallic: 1.0, roughness, ..Material::default() };
        let mut mesh = Mesh { material, ..Mesh::default() };
        let ends = [(-9.0, 9.0), (9.0, 9.0), (9.0, -9.0), (-9.0, -9.0)];
        quad(&mut mesh, ends.map(|(x, z)| Vec3::new(x, 0.0, z)), [Vec3::Y; 4]);
        let (models, placed) = model(mesh);
        let angle = f32::to_radians(degrees);
        let mut frame = frame(Vec3::new(angle.sin(), angle.cos(), 0.0) * 5.0, Vec3::ZERO);
        frame.camera.projection = Projection::Perspective { fov_degrees: 1.0 };
        frame.models = vec![placed];
        frame.sun.ambient = [1.0; 3];
        near(mean(&frame, &models, 8, 2000).x, metal_by_steps(roughness, angle.cos()), 0.006);
    }
}

#[test]
fn a_reference_is_the_same_after_a_file_and_only_for_its_frame() {
    let mut frame = frame(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO);
    frame.sun.ambient = [2.0; 3];
    frame.items = vec![thing(Shape::Ball, Vec3::ZERO, Vec3::ONE, [0.8, 0.5, 0.1])];
    let models = Models::new();
    let judge = Judge::new(&frame, &models);
    let picture = judge.picture(6, 4, 8);
    let bytes = judge.to_bytes(&picture);
    let read = judge.from_bytes(&bytes).unwrap();
    assert_eq!((&read.light, &read.direct), (&picture.light, &picture.direct));
    assert_eq!((read.noise, read.points), (picture.noise, picture.points));
    assert!(judge.from_bytes(&bytes[..bytes.len() - 1]).is_none());
    let mut other = frame.clone();
    other.look = Some(forja_schema::Look::default());
    assert!(Judge::new(&other, &models).from_bytes(&bytes).is_some(), "the look is not the light");
    other.items[0].color = [0.1; 3];
    assert!(Judge::new(&other, &models).from_bytes(&bytes).is_none());
}

#[test]
fn light_that_may_not_bounce_is_the_one_straight_from_the_lights() {
    let mut frame = frame(Vec3::new(0.0, 3.0, 5.0), Vec3::ZERO);
    frame.sun.color = [1.0; 3];
    let floor = thing(Shape::Box, Vec3::new(0.0, -0.5, 0.0), Vec3::new(9.0, 1.0, 9.0), [0.5; 3]);
    let block = thing(Shape::Box, Vec3::new(0.0, 0.5, 0.0), Vec3::ONE, [0.5; 3]);
    frame.items = vec![floor, block];
    let models = Models::new();
    let light = |bounces| {
        let picture = Judge::new(&frame, &models).with_bounces(bounces).picture(24, 24, 64);
        [picture.light, picture.direct].map(|it| it.iter().map(|it| it.x).sum::<f32>())
    };
    let [none, one, all] = [0, 1, u32::MAX].map(light);
    assert_eq!(none[0], none[1]);
    assert!(one[0] > none[0] && all[0] > one[0], "{none:?} {one:?} {all:?}");
}

#[test]
fn what_has_a_material_that_is_not_there_is_judged_without_it() {
    let coat = Coat { name: "own".to_string(), numbers: BTreeMap::new() };
    let (_, mut placed) = model(ball(2, false, matt(0.5, 0.0)));
    placed.coat = Some(coat.clone());
    let item = thing(Shape::Box, Vec3::ZERO, Vec3::ONE, [1.0; 3]);
    let mut frame = frame(Vec3::Z * 5.0, Vec3::ZERO);
    frame.coats.push(PlacedCoat { coat, item, grid: None });
    frame.models.push(placed);
    let art = Art::default();
    assert_eq!(Judge::leaves_out(&frame, &art), ["the material own"]);

    let seen = Judge::seen_part(&frame, &art);
    assert_eq!((seen.items.len(), seen.coats.len(), seen.models.len()), (1, 0, 1));
    assert!(Judge::leaves_out(&seen, &art).is_empty());
}

#[test]
fn a_leaf_that_looks_away_from_its_triangles_takes_light_where_it_looks() {
    let corners =
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec3::new(x, y, 0.0));
    let light = |looks: f32, sun: f32| {
        let material = Material { metallic: 0.0, double_sided: true, ..matt(0.5, 0.0) };
        let mut mesh = Mesh { material, ..Mesh::default() };
        quad(&mut mesh, corners, [Vec3::Z * looks; 4]);
        let (models, mut leaf) = model(mesh);
        leaf.item.size[2] = 0.0;
        let mut frame = frame(Vec3::Z * 3.0, Vec3::ZERO);
        frame.models.push(leaf);
        (frame.sun.direction, frame.sun.color) = ([0.0, 0.0, sun], [1.0; 3]);
        mean(&frame, &models, 2, 4).x
    };
    // Its shine is seen only from where it looks.
    assert!(light(1.0, 1.0) > 0.5);
    near(light(-1.0, -1.0), 0.5, 1e-3);
    assert!(light(1.0, -1.0) < 1e-3 && light(-1.0, 1.0) < 1e-3);
}

/// The share of the light that crosses so many metres of a fog with this visibility.
fn crossed(metres: f32, visibility: f32) -> f32 {
    (-3.0 * metres / visibility).exp()
}

#[test]
fn a_fog_without_light_has_its_colour_and_leaves_the_background() {
    let mut frame = frame(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO);
    let fog = Fog { visibility: 10.0, color: Some([0.2; 3]), height: None, lit: false };
    (frame.fog, frame.background) = (Some(fog), [0.7; 3]);
    near(mean(&frame, &Models::new(), 4, 4).x, 0.7, 1e-4);
    // A ball that shines by itself, 4.9 metres from where the camera starts to see.
    let (models, mut lamp) = model(ball(16, false, matt(0.0, 3.0)));
    lamp.item.size = [2.0; 3];
    frame.models = vec![lamp];
    frame.camera.projection = Projection::Perspective { fov_degrees: 0.1 };
    let through = crossed(4.9, 10.0);
    near(mean(&frame, &models, 4, 4).x, 3.0 * through + 0.2 * (1.0 - through), 0.005);
}

#[test]
fn a_fog_with_light_sends_that_of_the_sun_and_of_all_sides_to_the_camera() {
    // It looks at the horizon, where there is nothing.
    let mut frame = frame(Vec3::ZERO, Vec3::NEG_Z);
    frame.camera.projection = Projection::Perspective { fov_degrees: 0.1 };
    let fog = Fog { visibility: 1000.0, color: Some([0.8; 3]), height: None, lit: true };
    (frame.fog, frame.background) = (Some(fog), [0.5; 3]);
    frame.sun.ambient = [0.6; 3];
    let through = crossed(1000.0, 1000.0);
    let around = 0.5 * through + 0.8 * 0.6 * (1.0 - through);
    near(mean(&frame, &Models::new(), 4, 4).x, around, 0.005);
    // The sun is behind the camera, so that its light turns back: 0.75 / 1.5^3 of what is usual.
    (frame.sun.color, frame.sun.direction) = ([2.0; 3], [0.0, 0.0, 1.0]);
    let of_sun = 0.8 * 2.0 * 0.25 * (0.75 / 3.375) * (1.0 - through);
    near(mean(&frame, &Models::new(), 4, 4).x, around + of_sun, 0.005);
    // It turns no more than its bounces, and the first turn is one.
    let models = Models::new();
    let straight = Judge::new(&frame, &models).with_bounces(0).picture(4, 4, 4).light[0].x;
    near(straight, around + of_sun, 0.005);
}

#[test]
fn a_fog_that_sends_on_all_its_light_loses_none() {
    // Inside a ball that shines the same everywhere, there is the same light everywhere.
    let (models, mut whole) = model(ball(16, true, matt(0.0, 1.0)));
    whole.item.size = [20.0; 3];
    let mut frame = frame(Vec3::new(3.0, 1.0, 0.0), Vec3::ZERO);
    frame.models = vec![whole];
    let fog = Fog { visibility: 15.0, color: None, height: Some(4.0), lit: true };
    frame.fog = Some(fog);
    near(mean(&frame, &models, 8, 256).x, 1.0, 0.01);
}

#[test]
fn a_fog_takes_light_from_a_lamp_and_sends_it_beside() {
    let floor = thing(Shape::Box, Vec3::new(0.0, -0.5, 0.0), Vec3::new(99.0, 1.0, 99.0), [0.5; 3]);
    let mut frame = frame(Vec3::new(0.0, 0.2, 0.0), Vec3::new(0.0, 0.0, 0.01));
    frame.camera.projection = Projection::Perspective { fov_degrees: 1.0 };
    frame.items = vec![floor];
    let lamp = Lamp { color: [4.0; 3], reach: 100.0, shadows: true, ..Lamp::default() };
    let bulb = thing(Shape::Box, Vec3::new(0.0, 2.0, 0.0), Vec3::splat(0.1), [1.0; 3]);
    frame.lamps = vec![PlacedLamp { lamp, item: bulb }];
    let models = Models::new();
    let light = |frame: &Frame, bounces: u32| {
        let picture = Judge::new(frame, &models).with_bounces(bounces).picture(8, 8, 64);
        picture.light.iter().sum::<Vec3>().x / 64.0
    };
    near(light(&frame, 0), 0.5, 0.01);
    // A black fog only takes light: on the 2 metres to the floor, and the 0.2 to the camera.
    let fog = |color| Fog { visibility: 6.0, color: Some([color; 3]), height: None, lit: true };
    frame.fog = Some(fog(0.0));
    near(light(&frame, 0), 0.5 * crossed(2.1, 6.0), 0.02);
    frame.fog = Some(fog(1.0));
    let white = light(&frame, 9);
    assert!(white > 0.5 * crossed(2.1, 6.0) * 1.02, "{white}");
}
