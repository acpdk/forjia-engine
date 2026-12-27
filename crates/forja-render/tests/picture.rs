//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Box3, Frame, Image, MAX_IMAGE_SIDE, RenderError, Renderer};
use forja_schema::{Camera, Projection};

const RED: [f32; 3] = [1.0, 0.0, 0.0];
const GREEN: [f32; 3] = [0.0, 1.0, 0.0];

fn cube(position: [f32; 3], color: [f32; 3]) -> Box3 {
    Box3 { position, size: [1.0; 3], color }
}

fn frame(camera_position: [f32; 3], boxes: Vec<Box3>) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: camera_position, target: [0.0; 3], projection };
    Frame { background: [0.0, 0.0, 1.0], camera, boxes, models: Vec::new() }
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
    let boxes = vec![cube([0.0, 0.0, 1.0], GREEN), cube([0.0; 3], RED), cube([1.5, 0.0, 0.0], RED)];
    let image = renderer.render(&frame([0.0, 0.0, 5.0], boxes), 100, 100).unwrap();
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
        above.boxes = vec![cube([0.0, 0.0, z], RED)];
        let image = renderer.render(&above, 100, 100).unwrap();
        image.rgba.chunks(4).filter(|pixel| pixel[0] > 100).count()
    };
    assert!(red_pixels(0.0) > 2 * red_pixels(-5.0) && red_pixels(-5.0) > 0);
}
