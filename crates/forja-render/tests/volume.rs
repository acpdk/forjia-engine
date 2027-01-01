//! The light in the fog. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, PlacedLamp, Renderer};
use forja_schema::{Camera, Fog, Lamp, Look, Projection, Shape, Sky, Sun};
use glam::Quat;

const SIDE: u32 = 96;
const DEEP: Projection = Projection::Perspective { fov_degrees: 60.0 };
const FLAT: Projection = Projection::Orthographic { height: 10.0 };
const BLACK: [f32; 3] = [0.0; 3];

fn cuboid(position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 0, shape: Shape::Box, position, rotation, size, color: BLACK }
}

/// From 10 metres before the middle, with a fog that the light has to cross.
fn frame(projection: Projection, sun: Sun, items: Vec<Item>) -> Frame {
    let camera = Camera { position: [0.0, 0.0, 10.0], target: [0.0; 3], projection };
    let fog = Some(Fog { visibility: 30.0, color: None, height: None, lit: true });
    Frame { items, sun, fog, ..Frame::new(camera, BLACK) }
}

fn sun(direction: [f32; 3], color: f32, ambient: [f32; 3]) -> Sun {
    Sun { direction, color: [color; 3], ambient, shadows: true, ..Sun::default() }
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

/// The green of a place, from 0 to 1 to the right and down.
fn green(image: &Image, right: f32, down: f32) -> u8 {
    let [x, y] = [right, down].map(|it| (it * SIDE as f32) as u32);
    image.rgba[((y * SIDE + x) * 4 + 1) as usize]
}

#[test]
fn a_fog_with_the_same_light_everywhere_hides_as_much_as_one_without() {
    let ambient = [0.3, 0.5, 0.2];
    let things = vec![cuboid([-2.0, 0.0, 4.0], [1.0; 3]), cuboid([2.0, 1.0, -9.0], [3.0; 3])];
    for (projection, height) in [(DEEP, None), (DEEP, Some(3.0)), (FLAT, None), (FLAT, Some(3.0))] {
        let mut frame = frame(projection, sun([0.0, 1.0, 0.0], 0.0, ambient), things.clone());
        // Behind everything, because a fog without light does not cover the background.
        frame.items.push(cuboid([0.0, 0.0, -30.0], [200.0, 200.0, 0.1]));
        let height_of = |lit| Fog { visibility: 30.0, color: None, height, lit };
        frame.fog = Some(height_of(true));
        let lit = draw(&frame);
        frame.fog = Some(Fog { color: Some(ambient), ..height_of(false) });
        let plain = draw(&frame);
        let most = lit.rgba.iter().zip(&plain.rgba).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(most <= Some(1), "{:?} {height:?}: {most:?}", frame.camera.projection);
    }
}

#[test]
fn shadows_make_rays_in_the_fog() {
    for projection in [DEEP, FLAT] {
        // Farther than the shadows go there is some light. A roof over the left half, with the sun right above.
        let roof = cuboid([-20.0, 6.0, 0.0], [40.0, 0.2, 200.0]);
        let with_roof =
            draw(&frame(projection.clone(), sun([0.0, 1.0, 0.0], 3.0, BLACK), vec![roof]));
        let without = draw(&frame(projection, sun([0.0, 1.0, 0.0], 3.0, BLACK), Vec::new()));
        let row = |image: &Image| [0.2, 0.4, 0.6, 0.8].map(|x| green(image, x, 0.5));
        let ([a, b, c, d], open) = (row(&with_roof), row(&without));
        assert!(a < 30 && b < 30, "{a} {b}");
        assert!(c.abs_diff(open[2]) < 3 && d.abs_diff(open[3]) < 3 && c > 100, "{c} {d} {open:?}");
    }
}

#[test]
fn fog_shines_around_the_sun_and_covers_the_sky() {
    let toward = |x| draw(&frame(DEEP, sun([x, 0.2, -1.0], 1.0, BLACK), Vec::new()));
    let [ahead, beside] = [toward(0.0), toward(3.0)].map(|image| green(&image, 0.5, 0.5));
    assert!(ahead > beside + 40, "{ahead} {beside}");
    // A blue sky seen through a white fog.
    let mut covered = frame(DEEP, sun([0.0, 1.0, 0.0], 0.0, BLACK), Vec::new());
    covered.sky = Some(Sky { top: [0.0, 0.0, 1.0], horizon: [0.0, 0.0, 1.0], ground: BLACK });
    let blue = |frame: &Frame| draw(frame).rgba[(SIDE * 10 * 4 + 2) as usize];
    covered.fog.as_mut().unwrap().color = Some(BLACK);
    assert_eq!(blue(&covered), 0);
    covered.fog.as_mut().unwrap().height = Some(0.5);
    let thin = blue(&covered);
    assert!(thin > 235, "above a low fog the sky is seen: {thin}");
}

#[test]
fn a_lamp_shines_in_the_fog_around_it_but_not_behind_a_wall() {
    let mut frame = frame(DEEP, sun([0.0, 1.0, 0.0], 0.0, BLACK), Vec::new());
    let lamp = Lamp { color: [9.0; 3], reach: 12.0, shadows: true, ..Lamp::default() };
    frame.lamps = vec![PlacedLamp { lamp, item: cuboid([0.0; 3], [0.1; 3]) }];
    let row = |frame: &Frame| {
        let image = draw(frame);
        [0.3, 0.45, 0.55, 0.7].map(|x| green(&image, x, 0.45))
    };
    let [left, near_left, near_right, right] = row(&frame);
    assert!(near_left > left + 20 && left > 20, "{near_left} {left}");
    assert!(near_left.abs_diff(near_right) < 4 && left.abs_diff(right) < 4);
    frame.items = vec![cuboid([0.6, 0.0, 0.0], [0.1, 20.0, 20.0])];
    let [same, _, _, dark] = row(&frame);
    assert!(same.abs_diff(left) < 6 && dark < left / 2, "{same} {left} {dark}");
}

#[test]
fn a_lit_fog_is_smooth_and_always_the_same() {
    let roof = cuboid([-20.0, 6.0, 0.0], [40.0, 0.2, 200.0]);
    let mut frame = frame(DEEP, sun([0.5, 1.0, 0.0], 3.0, BLACK), vec![roof]);
    for steady in [false, true] {
        frame.look = Some(Look::default());
        frame.quality.steady = steady;
        let image = draw(&frame);
        assert!(draw(&frame) == image);
        let row: Vec<_> = (5..90).map(|x| green(&image, x as f32 / 96.0, 0.5)).collect();
        let most = row.windows(2).map(|it| it[0].abs_diff(it[1])).max();
        assert!(most < Some(24), "{most:?} {row:?}");
    }
}
