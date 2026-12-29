//! Surfaces made by a program, whose look is kept in tiles.
#![allow(clippy::unwrap_used, missing_docs)]

use std::collections::BTreeMap;

use forja_made::Made;
use forja_render::{Art, Frame, Image, Item, PlacedModel, Renderer};
use forja_schema::{Camera, Projection, Shape, Sun};

const BALL: &str = "
fn shape(p: vec3f) -> f32 { return ball(p, 0.5) + 0.02 * fbm(p * 6.0, 4); }
fn skin(p: vec3f, n: vec3f, open: f32) -> Skin {
    return Skin(mix(rgb(0x303030), rgb(0xe0e0e0), step(0.0, noise(p * 40.0))), 0.9);
}";

fn renderer() -> Renderer {
    let model = Made::read(BALL, 0.0).unwrap().model(20_000).unwrap();
    let mut art = Art { models: [("ball".to_owned(), model)].into(), ..Art::default() };
    art.prepare();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer
}

fn from(far: f32) -> Frame {
    let camera = Camera {
        position: [far * 0.6, 0.0, far * 0.8],
        target: [0.0; 3],
        projection: Projection::Perspective { fov_degrees: 45.0 },
    };
    let item = Item {
        id: 0,
        shape: Shape::Box,
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: [1.0; 3],
        color: [1.0; 3],
    };
    let model =
        PlacedModel { model: "ball".into(), animation: None, expression: BTreeMap::new(), item };
    let sun = Sun { ambient: [0.8; 3], ..Sun::default() };
    Frame { models: vec![model], sun, ..Frame::new(camera, [0.0; 3]) }
}

fn difference(a: &Image, b: &Image) -> f32 {
    let sum: f32 = a.rgba.iter().zip(&b.rgba).map(|(a, b)| f32::from(a.abs_diff(*b))).sum();
    sum / a.rgba.len() as f32
}

#[test]
fn a_picture_alone_does_not_depend_on_what_was_kept_before() {
    let renderer = renderer();
    let first = renderer.render(&from(1.0), 160, 90).unwrap();
    renderer.render(&from(0.7), 160, 90).unwrap();
    renderer.render_next(&from(3.0), 160, 90).unwrap();
    assert!(first.rgba == renderer.render(&from(1.0), 160, 90).unwrap().rgba);
    // The spots of the program are seen, and not one colour for each corner.
    let is = |wanted: fn(u8) -> bool| first.rgba.chunks(4).filter(|it| wanted(it[0])).count();
    assert!(is(|it| it > 150) > 1000 && is(|it| (1..90).contains(&it)) > 1000);
}

#[test]
fn after_a_sudden_move_the_picture_soon_has_everything() {
    let renderer = renderer();
    let end = renderer.render(&from(0.8), 160, 90).unwrap();
    let renderer = self::renderer();
    renderer.render_next(&from(9.0), 160, 90).unwrap();
    let mut last = f32::INFINITY;
    let mut first = 0.0;
    for picture in 0..60 {
        last = difference(&renderer.render_next(&from(0.8), 160, 90).unwrap(), &end);
        if picture == 0 {
            first = last;
        }
    }
    assert!(last < 0.3 && last < first, "{first} {last}");
}
