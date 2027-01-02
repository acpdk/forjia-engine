//! Materials of the game that move the corners of things. Needs a graphics driver, such as Mesa's
//! software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod ball;

use std::collections::BTreeMap;

use ball::ball;
use forja_render::{
    Art, Frame, Image, Item, MaterialArt, PlacedCoat, PlacedModel, Quality, Renderer,
};
use forja_schema::{Camera, Coat, Look, MaterialCorners, Projection, Shape, Sun};

const SIDE: u32 = 80;
const PLAIN: &str = "return plain;";
const FLAT: &str = "var out = plain; out.is_unlit = true; out.color = vec3f(1); return out;";

fn art(corner: &str, surface: &str, reach: f32) -> Art {
    let source = format!(
        "fn corner(at: At) -> vec3f {{ {corner} }}
        fn surface(at: At, plain: Surface) -> Surface {{ {surface} }}"
    );
    let corners = Some(MaterialCorners { cells: 16, reach, near_camera: false });
    let own = MaterialArt {
        source,
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    };
    own.check().unwrap();
    Art {
        models: [("ball".to_string(), ball(24))].into(),
        coated_models: [("ball".to_string(), "own".to_string())].into(),
        materials: [("own".to_string(), own)].into(),
        ..Art::default()
    }
}

fn load(art: &Art) -> Renderer {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer
}

/// Four metres of the scene, seen from the front, with 20 pixels for each.
fn frame() -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    Frame { tick_seconds: 0.1, ..Frame::new(camera, [0.0; 3]) }
}

fn item(shape: Shape) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 1, shape, position: [0.0; 3], rotation, size: [1.0; 3], color: [0.8; 3] }
}

fn own() -> Coat {
    Coat { name: "own".to_string(), numbers: BTreeMap::new() }
}

fn with_shape(item: Item) -> Frame {
    Frame { coats: vec![PlacedCoat { coat: own(), item, grid: None }], ..frame() }
}

fn with_model() -> Frame {
    let (model, item) = ("ball".to_string(), item(Shape::Box));
    let expression = BTreeMap::new();
    let one = PlacedModel { model, animation: None, expression, coat: Some(own()), item };
    Frame { models: vec![one], ..frame() }
}

fn draw(art: &Art, frame: &Frame) -> Image {
    load(art).render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, [x, y]: [u32; 2]) -> [u8; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn a_shape_that_does_not_bend_yet_looks_like_one_that_cannot() {
    let sun = Sun { direction: [0.4, 1.0, 0.6], shadows: true, ..Sun::default() };
    let turned = [0.3, 0.4, 0.1, (1.0_f32 - 0.26).sqrt()];
    let still = art("return at.own;", PLAIN, 1.0);
    let mut plain = still.clone();
    plain.materials.get_mut("own").unwrap().corners = None;
    // The corners of round shapes are more, so only those of a box are the same.
    let boxes = Item { rotation: turned, size: [2.0, 0.7, 1.3], ..item(Shape::Box) };
    let ball = Item { rotation: turned, ..item(Shape::Ball) };
    let capsule = Item { size: [0.8, 2.0, 0.8], rotation: turned, ..item(Shape::Capsule) };
    for (item, most) in [(boxes, 0), (ball, 60), (capsule, 80)] {
        let scene = Frame { sun: sun.clone(), ..with_shape(item) };
        let [still, plain] = [&still, &plain].map(|art| draw(art, &scene));
        let pairs = still.rgba.chunks(4).zip(plain.rgba.chunks(4));
        let differ = pairs.filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 6));
        let differ = differ.count();
        assert!(differ <= most, "{:?}: {differ} pixels", item.shape);
        assert!(plain.rgba.chunks(4).filter(|it| it[0] > 0).count() > 300);
    }
}

#[test]
fn a_material_moves_corners_of_shapes_and_models_as_far_as_it_says() {
    // The upper half goes to the right, much further than what it says.
    let art = art("return at.own + select(vec3f(0), vec3f(9, 0, 0), at.own.y > 0.1);", FLAT, 1.0);
    for scene in [with_shape(item(Shape::Box)), with_shape(item(Shape::Ball)), with_model()] {
        let image = draw(&art, &scene);
        let is_seen = [[40, 45], [40, 33], [60, 33], [60, 45], [75, 33]]
            .map(|at| pixel(&image, at) == [255; 3]);
        assert_eq!(is_seen, [true, false, true, false, false]);
    }
}

#[test]
fn a_bent_surface_looks_where_it_leans() {
    // Its front leans up as much as down its image, so it looks up and to the front.
    let lean = "return at.own + vec3f(0, 0, -at.own.y);";
    let lean_by_uv = "return at.own + vec3f(0, 0, (at.uv.y - 0.5) * at.size.y);";
    let show =
        "var out = plain; out.is_unlit = true; out.color = max(at.normal, vec3f(0)); return out;";
    for (corner, scene) in [
        (lean, with_shape(item(Shape::Box))),
        (lean_by_uv, with_shape(item(Shape::Box))),
        (lean, with_model()),
    ] {
        let [x, y, z] = pixel(&draw(&art(corner, show, 1.0), &scene), [40, 40]);
        // The square root of a half, as a colour.
        assert!(x < 70 && y.abs_diff(218) < 8 && z.abs_diff(218) < 8, "{x} {y} {z}");
    }
}

#[test]
fn the_shadow_of_what_bends_with_the_time_goes_with_it() {
    let art = art("return at.own + vec3f(2 * step(1, at.seconds), 0, 0);", PLAIN, 2.0);
    let wall = Item { position: [0.0, 0.0, -1.0], size: [4.0, 4.0, 0.1], ..item(Shape::Box) };
    let sun = Sun {
        direction: [0.0, 1.0, 1.0],
        color: [1.0; 3],
        ambient: [0.0; 3],
        shadows: true,
        ..Sun::default()
    };
    for scene in [with_shape(item(Shape::Box)), with_model()] {
        let mut scene = Frame { sun: sun.clone(), items: vec![wall], ..scene };
        let renderer = load(&art);
        let [before, after] = [5, 15].map(|tick| {
            scene.tick = tick;
            pixel(&renderer.render(&scene, SIDE, SIDE).unwrap(), [40, 58])[0]
        });
        assert!(before < 40 && after > 100, "{before} {after}");
    }
}

#[test]
fn what_bends_leaves_no_trail_in_joined_pictures() {
    let look: Look = serde_json::from_str("{}").unwrap();
    let quality = Quality { steady: true, ..Quality::default() };
    let show = "var out = plain; out.color = vec3f(step(0, sin(at.uv.x * 40))); return out;";
    // The same way, taken by the thing or by its corners.
    let art = art("return at.own + vec3f(at.seconds, 0, 0);", show, 2.0);
    let mut plain = art.clone();
    plain.materials.get_mut("own").unwrap().corners = None;
    let render = |art: &Art, has_corners: bool| {
        let renderer = load(art);
        let mut last = None;
        for tick in 0..8_u8 {
            let mut item = item(Shape::Box);
            if !has_corners {
                item.position[0] = f32::from(tick) * 0.1;
            }
            let scene =
                Frame { tick: tick.into(), look: Some(look.clone()), quality, ..with_shape(item) };
            last = Some(renderer.render(&scene, SIDE, SIDE).unwrap());
        }
        last.unwrap()
    };
    let [bent, moved] = [render(&art, true), render(&plain, false)];
    let worst = bent.rgba.iter().zip(&moved.rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 6, "{worst}");
}

#[test]
fn the_corners_of_something_large_are_close_together_only_near_the_camera() {
    // A narrow ridge in front of the camera, on a ground whose even corners are 6 metres apart.
    let ridge = "let away = abs(at.own.z - 48);
        return at.own + vec3f(0, select(0.0, 1.5, away < 1.2 && at.apart < 2.5), 0);";
    let mut near = art(ridge, FLAT, 2.0);
    near.materials.get_mut("own").unwrap().corners.as_mut().unwrap().near_camera = true;
    let ground = Item { size: [100.0, 0.2, 100.0], ..item(Shape::Box) };
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let camera = Camera { position: [0.0, 1.0, 51.0], target: [0.0, 1.0, 0.0], projection };
    let mut scene = Frame { camera, ..with_shape(ground) };
    // Above and below the horizon.
    let seen = |art: &Art, scene: &Frame| {
        let image = draw(art, scene);
        [36, 60].map(|y| pixel(&image, [40, y]) == [255; 3])
    };
    assert_eq!(seen(&near, &scene), [true, true]);
    assert_eq!(seen(&art(ridge, FLAT, 2.0), &scene), [false, true]);
    // It ends where it did, also seen from far away and from its other side.
    near.materials.get_mut("own").unwrap().source =
        art("return at.own;", FLAT, 2.0).materials["own"].source.clone();
    for position in [[30.0, 20.0, 80.0], [-70.0, 5.0, -20.0]] {
        scene.camera.position = position;
        let even = art("return at.own;", FLAT, 2.0);
        assert!(draw(&near, &scene) == draw(&even, &scene), "{position:?}");
    }
}
