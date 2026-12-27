//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, MAX_IMAGE_SIDE, RenderError, Renderer};
use forja_schema::{Camera, Projection, Shape};

const UPRIGHT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const RED: [f32; 3] = [1.0, 0.0, 0.0];
const GREEN: [f32; 3] = [0.0, 1.0, 0.0];

fn cube(position: [f32; 3], color: [f32; 3]) -> Item {
    Item { shape: Shape::Box, position, rotation: UPRIGHT, size: [1.0; 3], color }
}

fn frame(camera_position: [f32; 3], items: Vec<Item>) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: camera_position, target: [0.0; 3], projection };
    Frame { background: [0.0, 0.0, 1.0], camera, items, models: Vec::new() }
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn draws_every_side_of_a_box_over_the_background() {
    let renderer = Renderer::new().unwrap();
    for camera in [
        [0.0, 0.0, 5.0],
        [0.0, 0.0, -5.0],
        [5.0, 0.0, 0.0],
        [-5.0, 0.0, 0.0],
        [0.0, 5.0, 0.01],
        [0.0, -5.0, 0.01],
    ] {
        let image = renderer.render(&frame(camera, vec![cube([0.0; 3], RED)]), 101, 101).unwrap();
        let [r, g, b] = pixel(&image, 50, 50);
        assert!(r > 100 && g == 0 && b == 0, "from {camera:?}: {r} {g} {b}");
        assert_eq!(pixel(&image, 0, 0), [0, 0, 255], "from {camera:?}");
    }
}

#[test]
fn the_nearest_box_hides_the_others_and_right_is_right() {
    let renderer = Renderer::new().unwrap();
    let items = vec![cube([0.0, 0.0, 1.0], GREEN), cube([0.0; 3], RED), cube([1.5, 0.0, 0.0], RED)];
    let image = renderer.render(&frame([0.0, 0.0, 5.0], items), 100, 100).unwrap();
    assert!(pixel(&image, 50, 50)[1] > 100);
    assert!(pixel(&image, 87, 50)[0] > 100);
    assert_eq!(pixel(&image, 13, 50), [0, 0, 255]);
}

#[test]
fn the_same_frame_gives_the_same_picture() {
    let renderer = Renderer::new().unwrap();
    let frame = frame([3.0, 4.0, 5.0], vec![cube([0.0; 3], RED)]);
    let first = renderer.render(&frame, 64, 48).unwrap();
    assert_eq!(first.rgba.len(), 64 * 48 * 4);
    assert_eq!(first, renderer.render(&frame, 64, 48).unwrap());
}

#[test]
fn refuses_sizes_outside_the_limit() {
    let renderer = Renderer::new().unwrap();
    let empty = frame([0.0, 0.0, 5.0], Vec::new());
    for (width, height) in [(0, 1), (1, 0), (MAX_IMAGE_SIDE + 1, 1), (1, u32::MAX)] {
        let result = renderer.render(&empty, width, height);
        assert!(matches!(result, Err(RenderError::BadSize(..))), "{width}x{height}");
    }
    assert!(renderer.render(&empty, MAX_IMAGE_SIDE, 1).is_ok());
}

#[test]
fn up_is_up_and_far_boxes_look_smaller_in_perspective() {
    let renderer = Renderer::new().unwrap();
    let mut above = frame([0.0, 0.0, 5.0], vec![cube([0.0, 1.5, 0.0], RED)]);
    let image = renderer.render(&above, 100, 100).unwrap();
    assert!(pixel(&image, 50, 13)[0] > 100);
    assert_eq!(pixel(&image, 50, 87), [0, 0, 255]);

    let mut red_pixels = |z| {
        above.camera.projection = Projection::Perspective { fov_degrees: 60.0 };
        above.items = vec![cube([0.0, 0.0, z], RED)];
        let image = renderer.render(&above, 100, 100).unwrap();
        image.rgba.chunks(4).filter(|pixel| pixel[0] > 100).count()
    };
    assert!(red_pixels(0.0) > 2 * red_pixels(-5.0) && red_pixels(-5.0) > 0);
}

/// Red pixels of a 101 x 101 picture that shows 4 metres, seen from +z.
fn red_seen(renderer: &Renderer, item: Item) -> impl Fn(f32, f32) -> bool {
    let image = renderer.render(&frame([0.0, 0.0, 5.0], vec![item]), 101, 101).unwrap();
    move |x, y| {
        let pixel_at = |metres: f32| (50.0 + metres * 101.0 / 4.0) as u32;
        pixel(&image, pixel_at(x), pixel_at(-y))[0] > 100
    }
}

#[test]
fn turns_items_counter_clockwise() {
    let renderer = Renderer::new().unwrap();
    let rotation = [0.0, 0.0, 0.382_683_43, 0.923_879_5]; // 45 degrees around z
    let bar = Item { size: [3.0, 0.4, 0.4], rotation, ..cube([0.0; 3], RED) };
    let red = red_seen(&renderer, bar);
    assert!(red(0.9, 0.9) && red(-0.9, -0.9));
    assert!(!red(0.9, -0.9) && !red(1.3, 0.0));
}

#[test]
fn balls_and_capsules_are_round() {
    let renderer = Renderer::new().unwrap();
    let ball = Item { shape: Shape::Ball, size: [3.0; 3], ..cube([0.0; 3], RED) };
    let red = red_seen(&renderer, ball);
    assert!(red(0.0, 0.0) && red(1.4, 0.0) && red(0.0, 1.4) && red(1.0, 1.0) && red(-1.0, -1.0));
    assert!(!red(1.2, 1.2) && !red(-1.2, 1.2) && !red(1.6, 0.0));

    let capsule = Item { shape: Shape::Capsule, size: [1.0, 3.0, 1.0], ..ball };
    let red = red_seen(&renderer, capsule);
    assert!(
        red(0.0, 1.4) && red(0.0, -1.4) && red(0.45, 0.9) && red(-0.45, -0.9) && red(0.45, 0.0)
    );
    assert!(!red(0.45, 1.4) && !red(-0.45, -1.4) && !red(0.6, 0.0));
}

#[test]
fn a_ball_shows_its_front_from_above_and_below() {
    let renderer = Renderer::new().unwrap();
    let ball = Item { shape: Shape::Ball, ..cube([0.0; 3], RED) };
    let brightness =
        |camera| pixel(&renderer.render(&frame(camera, vec![ball]), 101, 101).unwrap(), 50, 50)[0];
    let (above, below) = (brightness([0.0, 5.0, 0.01]), brightness([0.0, -5.0, 0.01]));
    assert!(above > below && below > 100, "{above} {below}");
}

#[test]
fn a_squashed_ball_keeps_its_size() {
    let renderer = Renderer::new().unwrap();
    let ball = Item { shape: Shape::Ball, size: [3.0, 1.0, 1.0], ..cube([0.0; 3], RED) };
    let red = red_seen(&renderer, ball);
    assert!(red(0.0, 0.0) && red(1.4, 0.0) && red(0.0, 0.45));
    assert!(!red(0.0, 0.6) && !red(0.0, -0.6) && !red(1.4, 0.3));
}

#[test]
fn light_follows_a_turned_box() {
    let renderer = Renderer::new().unwrap();
    let brightness = |rotation| {
        let item = Item { rotation, ..cube([0.0; 3], RED) };
        let image = renderer.render(&frame([0.0, 5.0, 0.01], vec![item]), 101, 101).unwrap();
        pixel(&image, 50, 50)[0]
    };
    let quarter_turn_around_x =
        [std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2];
    assert!(brightness(UPRIGHT).abs_diff(brightness(quarter_turn_around_x)) <= 1);
}

#[test]
fn boxes_and_balls_share_a_picture() {
    let renderer = Renderer::new().unwrap();
    let ball = Item { shape: Shape::Ball, ..cube([-1.0, 0.0, 0.0], RED) };
    let items = vec![ball, cube([1.0, 0.0, 0.0], GREEN)];
    let image = renderer.render(&frame([0.0, 0.0, 5.0], items), 101, 101).unwrap();
    assert!(pixel(&image, 25, 50)[0] > 100 && pixel(&image, 75, 50)[1] > 100);
    assert_eq!(pixel(&image, 14, 39), [0, 0, 255]); // The corner a box would fill.
    assert!(pixel(&image, 64, 39)[1] > 100);
}
