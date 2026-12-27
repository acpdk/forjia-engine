//! Fog, exposure and glow.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
#![allow(clippy::disallowed_methods)]

use forja_assets::{Material, Mesh, Model, Texture, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedModel, PlacedSprite, Renderer, SheetArt};
use forja_schema::{Animation, Camera, Fog, Look, Projection, Shape, Sheet, Sprite, Sun};
use glam::{Quat, Vec3};

const SIDE: u32 = 64;
const RED: [f32; 3] = [1.0, 0.0, 0.0];

/// A flat thing that faces the camera at `position`, with sides of `side` metres.
fn wall(position: [f32; 3], side: f32) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { shape: Shape::Box, position, rotation, size: [side, side, 0.001], color: [1.0; 3] }
}

/// From 0, 0, 0 towards -z. Without a sun, what faces the camera has the light `ambient`.
fn ahead(items: Vec<Item>, ambient: [f32; 3]) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    let sun = Sun { color: [0.0; 3], ambient, ..Sun::default() };
    Frame { items, sun, ..Frame::new(camera, [0.0; 3]) }
}

fn fog(visibility: f32, height: Option<f32>) -> Option<Fog> {
    Some(Fog { visibility, color: Some(RED), height })
}

fn draw_with(art: &Art, frame: &Frame, side: u32) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer.render(frame, side, side).unwrap()
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

fn center(frame: &Frame) -> [u8; 3] {
    pixel(&draw_with(&Art::default(), frame, SIDE), SIDE / 2, SIDE / 2)
}

/// The byte of an amount of light.
fn byte(light: f32) -> u8 {
    let srgb =
        if light < 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    (srgb * 255.0).round() as u8
}

fn assert_near(found: [u8; 3], expected: [f32; 3], what: &str) {
    let expected = expected.map(byte);
    let is_near = found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2);
    assert!(is_near, "{what}: {found:?} is not {expected:?}");
}

/// White seen through a red fog of which `clear` is not seen.
fn faded(clear: f32) -> [f32; 3] {
    [1.0, clear, clear]
}

#[test]
fn fog_hides_what_is_far_and_nothing_without_it() {
    let mut frame = ahead(vec![wall([0.0, 0.0, -20.0], 9.0)], [1.0; 3]);
    assert_eq!(center(&frame), [255; 3]);
    for (visibility, clear) in [(20.0, 0.05), (40.0, 0.223), (200.0, 0.741)] {
        frame.fog = fog(visibility, None);
        assert_near(center(&frame), faded(clear), "flat");
        frame.camera.projection = Projection::Perspective { fov_degrees: 40.0 };
        assert_near(center(&frame), faded(clear), "with depth");
        frame.camera.projection = Projection::Orthographic { height: 4.0 };
    }
    // Without a colour it is the one behind everything.
    frame.background = [0.0, 1.0, 0.0];
    frame.fog = Some(Fog { visibility: 20.0, color: None, height: None });
    assert_near(center(&frame), [0.05, 1.0, 0.05], "background");
}

#[test]
fn fog_with_a_height_is_thinner_upwards() {
    // Looks along the ground, from 5 metres high, and from 20 metres straight down.
    let mut frame = ahead(vec![wall([0.0, 0.0, -20.0], 60.0)], [1.0; 3]);
    frame.fog = fog(20.0, Some(5.0));
    assert_near(center(&frame), faded(0.05), "along the ground");
    (frame.camera.position[1], frame.camera.target[1]) = (5.0, 5.0);
    assert_near(center(&frame), faded(0.332), "higher");
    let mut floor = wall([0.0; 3], 60.0);
    floor.rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2).to_array();
    frame.items = vec![floor];
    (frame.camera.position, frame.camera.target) = ([0.0, 20.0, 0.01], [0.0; 3]);
    assert_near(center(&frame), faded(0.479), "from above");
}

#[test]
fn fog_covers_models_and_sprites_too() {
    let mut frame = ahead(Vec::new(), [1.0; 3]);
    frame.fog = fog(20.0, None);
    let item = wall([0.0, 0.0, -20.0], 3.0);

    let corner = |x, y| Vertex {
        position: Vec3::new(x, y, 0.0),
        normal: Vec3::Z,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
    };
    let vertices = vec![corner(0.0, 0.0), corner(2.0, 0.0), corner(2.0, 2.0), corner(0.0, 2.0)];
    let material = Material { unlit: true, ..Material::default() };
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material };
    let bounds = [Vec3::ZERO, Vec3::new(2.0, 2.0, 0.0)];
    let model = Model { meshes: vec![mesh], textures: Vec::new(), bounds, ignored: Vec::new() };

    let animation = Animation { cells: vec![0], ticks: 1, once: false };
    let sheet = Sheet {
        image: "a.png".to_string(),
        relief: None,
        cell: [1, 1],
        animations: [("still".to_string(), animation)].into(),
    };
    let image = Texture { width: 1, height: 1, rgba: vec![255; 4] };
    let art = Art {
        models: [("a".to_string(), model)].into(),
        sheets: [("a".to_string(), SheetArt { sheet, image, relief: None })].into(),
        ..Art::default()
    };
    let sprite =
        Sprite { sheet: "a".to_string(), animation: "still".to_string(), start: 0, flipped: false };

    frame.models = vec![PlacedModel { model: "a".to_string(), item }];
    let middle = SIDE / 2;
    assert_near(pixel(&draw_with(&art, &frame, SIDE), middle, middle), faded(0.05), "model");
    frame.models.clear();
    frame.sprites = vec![PlacedSprite { sprite, item }];
    assert_near(pixel(&draw_with(&art, &frame, SIDE), middle, middle), faded(0.05), "sprite");
}

#[test]
fn a_look_keeps_the_shape_of_what_is_brighter_than_white() {
    let shown = |light: f32, look: Option<Look>| {
        let mut frame = ahead(vec![wall([0.0, 0.0, -2.0], 9.0)], [light, light / 2.0, light / 4.0]);
        frame.look = look;
        center(&frame)
    };
    let look = |exposure| Some(Look { exposure, glow: 0.0 });
    assert_eq!(shown(4.0, None), [255; 3]);
    let (dim, bright) = (shown(1.0, look(1.0)), shown(4.0, look(1.0)));
    assert!(dim[0] < bright[0] && dim[2] < bright[2], "{dim:?} {bright:?}");
    assert!(bright[0] > bright[1] && bright[1] > bright[2], "it keeps its colour: {bright:?}");
    // The exposure is the same as more light.
    assert_eq!(shown(1.0, look(4.0)), bright);
    assert_eq!(shown(1.0, look(0.0)), [0; 3]);
}

#[test]
fn glow_spreads_the_light_evenly_around_bright_things() {
    let mut frame = ahead(vec![wall([0.0, 0.0, -2.0], 0.5)], [20.0; 3]);
    frame.look = Some(Look { exposure: 1.0, glow: 0.0 });
    let middle = SIDE / 2;
    let sides = |image: &Image, far: u32| {
        [(far, 0), (0, far)].map(|(x, y)| {
            let after = pixel(image, middle + x, middle + y)[0];
            [after, pixel(image, middle - x.min(1) - x, middle - y.min(1) - y)[0]]
        })
    };
    let none = draw_with(&Art::default(), &frame, SIDE);
    assert_eq!(sides(&none, 8), [[0; 2]; 2]);
    frame.look = Some(Look { exposure: 1.0, glow: 0.1 });
    let image = draw_with(&Art::default(), &frame, SIDE);
    let (near, far) = (sides(&image, 8), sides(&image, 20));
    let (first, second) = (near[0][0], far[0][0]);
    assert!(first > second && second > 0, "{near:?} {far:?}");
    for (found, expected) in [(near, first), (far, second)] {
        assert!(found.concat().iter().all(|it| it.abs_diff(expected) <= 3), "{found:?}");
    }
    // Pictures too small to be halved.
    for side in [1, 3, 5] {
        assert_eq!(draw_with(&Art::default(), &frame, side).width, side);
    }
}
