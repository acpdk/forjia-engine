//! How a material of the game takes light. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_render::{
    Art, Frame, Image, Item, MaterialArt, PlacedCoat, PlacedLamp, Quality, Renderer,
};
use forja_schema::{Camera, Coat, Lamp, Look, Projection, Shape, Sun};
use glam::Vec3;

const SIDE: u32 = 60;
const REAL: &str = "fn light(at: At, facing: f32, clear: f32) -> vec3f {
    return vec3f(max(facing, 0) * clear);
}";

fn material(light: &str) -> MaterialArt {
    let source =
        format!("fn surface(at: At, plain: Surface) -> Surface {{\n    return plain;\n}}\n{light}");
    MaterialArt {
        source,
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    }
}

fn item(shape: Shape, position: [f32; 3], size: [f32; 3]) -> Item {
    Item { id: 1, shape, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color: [1.0; 3] }
}

/// Two metres of the scene, seen from the front: a ball under a board, both with the material.
fn frame() -> Frame {
    let projection = Projection::Orthographic { height: 2.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let coat = Coat { name: "own".to_string(), numbers: BTreeMap::new() };
    let ball = item(Shape::Ball, [0.0, -0.2, 0.0], [1.4; 3]);
    let board = item(Shape::Box, [-0.4, 0.8, 0.0], [0.5, 0.1, 2.0]);
    let coats = [ball, board].map(|item| PlacedCoat { coat: coat.clone(), item, grid: None });
    let sun = Sun { color: [0.0; 3], ambient: [0.0; 3], shadows: true, ..Sun::default() };
    Frame { sun, coats: coats.into(), ..Frame::new(camera, [0.0; 3]) }
}

fn with_sun() -> Frame {
    let mut frame = frame();
    frame.sun.direction = [0.0, 1.0, 0.2];
    frame.sun.color = [0.8; 3];
    frame
}

fn with_lamp(many_lamps: bool) -> Frame {
    let lamp: Lamp =
        serde_json::from_str(r#"{"color": [4, 4, 4], "reach": 9, "shadows": true}"#).unwrap();
    let look: Look = serde_json::from_str("{}").unwrap();
    let quality = Quality { many_lamps, steady: many_lamps, ..Quality::default() };
    let lamps = vec![PlacedLamp { lamp, item: item(Shape::Box, [0.0, 2.0, 0.4], [0.1; 3]) }];
    Frame { lamps, look: Some(look), quality, ..frame() }
}

fn draw(light: &str, frame: &Frame) -> Image {
    let art = Art {
        materials: [("own".to_string(), material(light))].into(),
        looks: frame.look.iter().cloned().collect(),
        ..Art::default()
    };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, [x, y]: [u32; 2]) -> Vec3 {
    let start = ((y * SIDE + x) * 4) as usize;
    let parts: [u8; 3] = image.rgba[start..start + 3].try_into().unwrap();
    Vec3::from(parts.map(f32::from))
}

#[test]
fn a_material_that_takes_light_as_a_real_surface_looks_the_same() {
    for frame in [with_sun(), with_lamp(false), with_lamp(true)] {
        let [own, real] = [REAL, ""].map(|light| draw(light, &frame));
        let furthest = own.rgba.iter().zip(&real.rgba).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(furthest <= Some(2), "{furthest:?}");
        assert!(pixel(&own, [40, 22]).x > 60.0);
    }
}

#[test]
fn a_material_says_what_light_does_in_the_shadow_and_on_the_other_side() {
    let light = "fn light(at: At, facing: f32, clear: f32) -> vec3f {
        if facing < 0 { return vec3f(0, 0, 0.5); }
        return mix(vec3f(0.5, 0, 0), vec3f(0, 0.5, 0), clear);
    }";
    for frame in [with_sun(), with_lamp(false), with_lamp(true)] {
        let image = draw(light, &frame);
        let [clear, shaded, behind] = [[40, 22], [18, 22], [30, 52]].map(|at| pixel(&image, at));
        assert!(clear.y > 60.0 && clear.x < 40.0, "{clear}");
        assert!(shaded.x > 60.0 && shaded.y < 40.0, "{shaded}");
        assert!(behind.z > 40.0 && behind.x < 10.0 && behind.y < 10.0, "{behind}");
    }
}

#[test]
fn a_mistake_in_the_light_of_a_material_is_said() {
    assert_eq!(material(REAL).check(), Ok(()));
    let wrong = material("fn light(facing: f32) -> f32 {\n    return facing;\n}").check();
    assert!(wrong.is_err(), "{wrong:?}");
    let hidden = material("fn  light() {}").check().unwrap_err();
    assert!(hidden.message.contains("begin its line"), "{hidden:?}");
}
