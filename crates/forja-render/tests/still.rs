//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, PlacedLamp, Renderer};
use forja_schema::{Camera, Lamp, Projection, Shape, Sun};

/// More than what becomes still needs.
const PICTURES: usize = 70;

fn thing(shape: Shape, position: [f32; 3], size: [f32; 3]) -> Item {
    Item { id: 0, shape, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color: [0.8; 3] }
}

/// Posts on a floor under the sun and a lamp, and a ball that flies between them.
fn yard(ball: f32, posts: usize) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let camera = Camera { position: [0.0, 9.0, 9.0], target: [0.0; 3], projection };
    let mut items = vec![
        thing(Shape::Box, [0.0, -0.5, 0.0], [16.0, 1.0, 16.0]),
        thing(Shape::Ball, [ball, 1.5, 0.3], [0.8; 3]),
    ];
    let place = |it: usize| (it % 16) as f32 * 0.8 - 6.0;
    let post = |it| thing(Shape::Box, [place(it), 0.5, place(it / 16)], [0.2, 1.0, 0.2]);
    items.extend((0..posts).map(post));
    let lamp = Lamp { color: [3.0; 3], reach: 12.0, shadows: true, ..Lamp::default() };
    let lamps = vec![PlacedLamp { lamp, item: thing(Shape::Box, [2.0, 3.0, 0.0], [0.1; 3]) }];
    let sun = Sun { direction: [1.0, 2.0, 0.5], color: [0.5; 3], shadows: true, ..Sun::default() };
    Frame { items, lamps, sun, ..Frame::new(camera, [0.0; 3]) }
}

fn draw(renderer: &Renderer, frame: &Frame) -> Image {
    renderer.render(frame, 240, 160).unwrap()
}

#[test]
fn the_shadows_of_what_is_still_are_the_same_as_when_all_are_drawn_again() {
    let (kept, alone) = (Renderer::new().unwrap(), Renderer::new().unwrap());
    let same = |frame: &Frame, what: &str| {
        alone.forget();
        assert!(draw(&kept, frame) == draw(&alone, frame), "{what}");
    };
    let ball = |step: usize| step as f32 * 0.05 - 2.0;
    for step in 0..PICTURES {
        let frame = yard(ball(step), 256);
        if step % 10 == 0 || step > PICTURES - 4 {
            same(&frame, "something moves");
        } else {
            draw(&kept, &frame);
        }
    }
    // A post leaves its place, another goes, and then it comes back.
    let mut moved = yard(1.0, 256);
    moved.items[130].position[1] += 1.0;
    same(&moved, "a post goes up");
    same(&yard(1.1, 200), "some posts go");
    same(&yard(1.2, 256), "they come back");
    for step in 0..PICTURES {
        draw(&kept, &yard(ball(step), 256));
    }
    same(&yard(1.3, 256), "they are still again");
    // Some walk, and rest until they are still, each one at its own moment.
    for step in 0..2 * PICTURES {
        let mut frame = yard(ball(step), 256);
        for (at, post) in frame.items[2..].iter_mut().step_by(40).enumerate() {
            let walked = (step + at * 9).min(50 + at * 9).max(20 + at * 9) as f32;
            post.position[2] += walked * 0.02;
        }
        if step % 7 == 0 || (58..62).contains(&step) || (88..92).contains(&step) {
            same(&frame, "posts that walk and rest");
        } else {
            draw(&kept, &frame);
        }
    }
    let mut turned = yard(1.4, 256);
    turned.sun.direction = [-1.0, 2.0, 0.5];
    turned.lamps[0].item.position[0] = -2.0;
    same(&turned, "the light moves");
    same(&turned, "and stays");
    turned.items[1].position[0] = 0.0;
    same(&turned, "while something moves");
    turned.camera.position = [1.0, 9.0, 9.0];
    same(&turned, "the camera moves");
}

#[test]
fn the_shadows_stay_the_same_while_the_camera_moves() {
    let (kept, alone) = (Renderer::new().unwrap(), Renderer::new().unwrap());
    for step in 0..PICTURES + 40 {
        let mut frame = yard(1.0, 256);
        frame.lamps.clear();
        // Not back to where it was, so that each picture sees something new.
        let by = step as f32 * 0.037;
        frame.camera.position = [by, 5.0 + by * 0.2, 9.0 - by];
        frame.camera.target = [by * 1.4, 0.0, -by * 0.3];
        frame.items[1].position[0] = by - 2.0;
        // One that goes and rests, so that what is still changes too.
        frame.items[140].position[1] += (step / 35 % 2) as f32;
        let image = draw(&kept, &frame);
        if step % 10 == 0 {
            alone.forget();
            let other = draw(&alone, &frame);
            let pairs = image.rgba.iter().zip(&other.rgba);
            // The maps move by whole pixels but for what rounding takes, which some edges show.
            let other_pixels = pairs.filter(|(a, b)| a.abs_diff(**b) > 2).count();
            assert!(other_pixels < 16, "{step}: {other_pixels}");
        }
    }
}
