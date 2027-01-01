//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Art, Frame, Image, Item, Quality, Renderer};
use forja_schema::{Camera, Look, Pixels, Projection, Shape, Sun};

const SIDE: u32 = 200;

fn cube(position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 0, shape: Shape::Box, position, rotation, size, color: [1.0; 3] }
}

/// A floor and a wall that meet at 0, in even light and from 45 degrees above.
fn corner(contact_shade: bool) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 5.0, 5.0], target: [0.0; 3], projection };
    let sun = Sun { color: [0.0; 3], ambient: [0.5; 3], ..Sun::default() };
    let items =
        vec![cube([0.0, -0.5, 0.0], [20.0, 1.0, 20.0]), cube([0.0, 5.0, -0.5], [20.0, 10.0, 1.0])];
    let look = Some(Look { smooth_edges: false, contact_shade, ..Look::default() });
    Frame { items, sun, look, ..Frame::new(camera, [0.0; 3]) }
}

fn draw(frame: &Frame, pixels: Option<Pixels>) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { pixels, ..Art::default() }).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn bytes(image: &Image, row: u32) -> Vec<u8> {
    (0..SIDE).map(|x| image.rgba[((row * SIDE + x) * 4) as usize]).collect()
}

/// The mean of a row. The corner is in row 100, and a metre of the floor or the wall is 35 rows.
fn row(image: &Image, row: u32) -> f32 {
    bytes(image, row).iter().map(|it| f32::from(*it)).sum::<f32>() / SIDE as f32
}

#[test]
fn a_corner_is_darker_than_what_is_open() {
    let plain = row(&draw(&corner(false), None), 100);
    // A clean picture measures it in its samples, and the other one draws everything again for it.
    let images = [false, true].map(|clean| {
        let quality = Quality { clean, ..Quality::default() };
        draw(&Frame { quality, ..corner(true) }, None)
    });
    for image in &images {
        for (near, middle, far) in [(102, 107, 160), (97, 92, 40)] {
            let [near, middle, far] = [near, middle, far].map(|it| row(image, it));
            assert!(near < middle - 5.0 && middle < far - 4.0, "{near} {middle} {far}");
            assert!((far - plain).abs() < 3.0, "{far} {plain}");
        }
        // Neither the pattern of the measure nor the edge of the picture is seen.
        let line = bytes(image, 106);
        let (low, high) = (line.iter().min().unwrap(), line.iter().max().unwrap());
        assert!(high - low <= 12, "{low} {high}");
    }
    for at in [40, 92, 97, 102, 107, 160] {
        let [plain, clean] = [0, 1].map(|it| row(&images[it], at));
        assert!((plain - clean).abs() < 2.0, "{at}: {plain} {clean}");
    }
}

#[test]
fn what_is_far_behind_is_not_shaded() {
    let mut frame = corner(true);
    // A small box high above the floor, in front of it for the camera.
    frame.items =
        vec![cube([0.0, -0.5, 0.0], [20.0, 1.0, 20.0]), cube([0.0, 3.0, 3.0], [1.0, 0.1, 1.0])];
    let image = draw(&frame, None);
    let open = bytes(&image, 20)[100];
    for x in [70, 72, 128, 130] {
        assert!(bytes(&image, 100)[x].abs_diff(open) <= 3, "{x}: {:?}", bytes(&image, 100));
    }
}

#[test]
fn the_sun_and_pixel_art_do_not_have_contact_shade() {
    let mut frame = corner(true);
    let pixels = Pixels { width: SIDE, height: SIDE, palette: Vec::new() };
    let small = draw(&frame, Some(pixels));
    assert_eq!(row(&small, 103), row(&small, 160));
    frame.sun = Sun {
        color: [0.5; 3],
        ambient: [0.0; 3],
        direction: [0.0, 1.0, 0.0],
        shadows: false,
        ..Sun::default()
    };
    let lit = draw(&frame, None);
    // Less than half a byte: each pixel rounds its colour in its own place.
    assert!((row(&lit, 103) - row(&lit, 160)).abs() < 0.5);
}

/// A floor seen from above whose maps of the sun have coarse pixels, because it is long, and
/// something thin in the middle. The sun comes from the left.
fn thin(thing: Item, shadows: bool) -> Image {
    let projection = Projection::Orthographic { height: 1.0 };
    let camera = Camera { position: [0.0, 5.0, 3.0], target: [0.0; 3], projection };
    let sun = Sun {
        color: [0.8; 3],
        ambient: [0.1; 3],
        direction: [-1.0, 1.0, 0.0],
        shadows,
        ..Sun::default()
    };
    let items = vec![cube([0.0, -0.5, 0.0], [300.0, 1.0, 300.0]), thing];
    let look = Some(Look { smooth_edges: false, ..Look::default() });
    draw(&Frame { items, sun, look, ..Frame::new(camera, [0.0; 3]) }, None)
}

fn post(shadows: bool) -> Image {
    thin(cube([0.0, 0.1, 0.0], [0.02, 0.2, 0.2]), shadows)
}

#[test]
fn what_is_thinner_than_a_pixel_of_the_maps_has_a_shadow_of_the_sun() {
    let image = post(true);
    // A metre is 200 pixels. The shadow goes 20 centimetres to the right, and only there.
    let line = bytes(&image, 100);
    let open = f32::from(line[20]);
    let mean = |from: usize, to: usize| {
        line[from..to].iter().map(|it| f32::from(*it)).sum::<f32>() / (to - from) as f32
    };
    assert!(mean(106, 124) < open * 0.75, "{line:?}");
    assert!(mean(60, 94) > open * 0.97 && mean(150, 190) > open * 0.97, "{line:?}");
    // The floor does not shade itself, and a sun that has no shadows has none of these.
    assert!(bytes(&image, 20).iter().all(|it| f32::from(*it) > open * 0.97));
    assert!(bytes(&post(false), 100)[106..124].iter().all(|it| f32::from(*it) > open * 0.9));
}

#[test]
fn the_fine_shadow_of_the_sun_has_no_pattern_of_pixels() {
    // A bar in the air, so narrow that some of the steps towards the sun go past it.
    let image = thin(cube([0.0, 0.12, 0.0], [0.02, 0.02, 0.8]), true);
    let rows: Vec<_> = (92..108).map(|row| bytes(&image, row)).collect();
    // Nothing changes along the bar, so the shadow does not change from one row to the next.
    for x in 104..180 {
        let column = rows.iter().map(|it| it[x]);
        let (low, high) = (column.clone().min().unwrap(), column.max().unwrap());
        assert!(high - low <= 12, "column {x}: {low} {high}");
    }
}

#[test]
fn the_shade_of_thin_twigs_does_not_flicker_when_the_camera_moves() {
    let twigs = (0..40).map(|at| {
        let place = at as f32;
        cube([(place * 0.37) % 4.0 - 2.0, 0.1, (place * 0.61) % 3.0 - 1.0], [0.01, 0.2, 0.01])
    });
    let floor = cube([0.0, -0.5, 0.0], [20.0, 1.0, 20.0]);
    let mut frame = corner(true);
    frame.items = [floor].into_iter().chain(twigs).collect();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art::default()).unwrap();
    let pictures: Vec<_> = (0..8)
        .map(|_| {
            // A pixel of the picture to the right each time.
            frame.camera.position[0] += 4.0 / SIDE as f32;
            frame.camera.target[0] += 4.0 / SIDE as f32;
            renderer.render(&frame, SIDE, SIDE).unwrap()
        })
        .collect();
    let mut changes = Vec::new();
    for two in pictures.windows(2) {
        for y in 0..SIDE {
            let (before, now) = (bytes(&two[0], y), bytes(&two[1], y));
            changes.extend(before[1..].iter().zip(&now).map(|(a, b)| a.abs_diff(*b)));
        }
    }
    changes.sort_unstable();
    // The one in a hundred that changes most.
    let most = changes[changes.len() * 99 / 100];
    assert!(most <= 9, "{most}");
}
