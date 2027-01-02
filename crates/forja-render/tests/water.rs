//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, PlacedRipple, PlacedWater, Renderer};
use forja_schema::{Camera, Fog, Projection, Shape, Sky, Sun, Water};

const SIDE: u32 = 100;

fn item(position: [f32; 3], size: [f32; 3], color: [f32; 3]) -> Item {
    Item { id: 0, shape: Shape::Box, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color }
}

/// Two metres of green water, with its top at 0.
fn water(waves: f32, foam: f32) -> PlacedWater {
    let water = Water { waves, clarity: 2.0, foam, direction: [1.0, 0.0], flow: [0.0; 2] };
    PlacedWater { water, item: item([0.0, -1.0, 0.0], [20.0, 2.0, 20.0], [0.0, 0.2, 0.0]) }
}

/// A white floor under the water, half a metre deep at the left and two at the right.
fn frame(eye: [f32; 3], target: [f32; 3]) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 50.0 };
    let camera = Camera { position: eye, target, projection };
    let white = [0.8; 3];
    Frame {
        items: vec![
            item([-10.0, -1.0, 0.0], [20.0, 1.0, 40.0], white),
            item([10.0, -2.5, 0.0], [20.0, 1.0, 40.0], white),
        ],
        sun: Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() },
        ..Frame::new(camera, [0.5; 3])
    }
}

fn from_above() -> Frame {
    frame([0.0, 6.0, 0.1], [0.0; 3])
}

fn pixel(image: &Image, [x, y]: [u32; 2]) -> [u8; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

#[test]
fn deeper_water_hides_more_and_takes_its_own_colour() {
    let dry = from_above();
    let wet = Frame { waters: vec![water(0.0, 0.0)], ..from_above() };
    let [dry, wet] = [dry, wet].map(|it| draw(&it));
    let [shallow, deep] = [[25, 50], [75, 50]].map(|at| pixel(&wet, at));
    assert!(
        pixel(&dry, [25, 50])[0] > shallow[0] && shallow[0] > deep[0] + 30,
        "{shallow:?} {deep:?}"
    );
    assert!(deep[1] > deep[0] + 30, "green lasts longer: {deep:?}");
}

#[test]
fn water_reflects_what_is_over_it() {
    let mut scene = frame([0.0, 1.0, 8.0], [0.0; 3]);
    scene.items.push(item([0.0, 1.5, -4.0], [2.0, 3.0, 1.0], [0.9, 0.0, 0.0]));
    let dry = draw(&scene);
    scene.waters = vec![water(0.0, 0.0)];
    let wet = draw(&scene);
    // Under the red box, and beside it.
    let redness = |image: &Image, at| {
        let [red, _, blue] = pixel(image, at).map(i32::from);
        red - blue
    };
    let [under, beside] = [[50, 53], [90, 53]].map(|at| redness(&wet, at) - redness(&dry, at));
    assert!(under > beside + 25, "{under} {beside}");
}

#[test]
fn what_is_thin_is_reflected_too() {
    // Each pixel looks at few places of its ray, and goes by a bar as thin as this one between two of them. Without
    // what the pixels beside it found, it would be in about 320 pixels.
    let mut scene = frame([0.0, 1.0, 8.0], [0.0; 3]);
    scene.items.push(item([0.0, 1.0, 1.0], [20.0, 0.1, 0.1], [0.9, 0.0, 0.0]));
    scene.waters = vec![water(0.0, 0.0)];
    let wet = draw(&scene);
    let is_red = |x: u32, y: u32| {
        let [red, _, blue] = pixel(&wet, [x, y]).map(i32::from);
        red > blue + 25
    };
    let count = (50..100)
        .flat_map(|y| (0..100).map(move |x| (x, y)))
        .filter(|(x, y)| is_red(*x, *y))
        .count();
    assert!(count > 450, "{count}");
}

#[test]
fn waves_move_with_the_tick_and_nothing_else() {
    let at =
        |tick| Frame { waters: vec![water(0.3, 0.0)], tick, tick_seconds: 0.1, ..from_above() };
    let renderer = Renderer::new().unwrap();
    let mut draw = |tick| renderer.render(&at(tick), SIDE, SIDE).unwrap().rgba;
    let [first, later, again] = [3, 8, 3].map(&mut draw);
    assert_ne!(first, later);
    assert_eq!(first, again);
}

#[test]
fn foam_is_white_only_at_the_shore() {
    let shore = |foam| {
        let mut scene = from_above();
        // A floor that is just under the surface.
        scene.items[0] = item([-10.0, -0.51, 0.0], [20.0, 1.0, 40.0], [0.0; 3]);
        scene.waters = vec![water(0.0, foam)];
        let image = draw(&scene);
        let bright = |from: u32| {
            let all = (from..from + 40).flat_map(|x| (10..90).map(move |y| [x, y]));
            all.map(|at| u32::from(pixel(&image, at)[0])).sum::<u32>() / (40 * 80)
        };
        [bright(5), bright(55)]
    };
    let [without, with] = [0.0, 1.0].map(shore);
    assert!(with[0] > without[0] + 40, "{without:?} {with:?}");
    assert!(with[1].abs_diff(without[1]) < 3, "{without:?} {with:?}");
}

#[test]
fn a_camera_in_the_water_or_beside_it_sees_through_it() {
    // The same wall, two metres of water farther or nearer.
    for (eye, name) in [([0.0, -0.75, 5.0], "inside"), ([0.0, -0.75, 15.0], "beside")] {
        let target = [0.0, -0.75, -20.0];
        let mut scene = frame(eye, target);
        scene.items = vec![item([0.0, 0.0, 0.0], [40.0, 6.0, 1.0], [0.8; 3])];
        let dry = draw(&scene);
        scene.waters = vec![water(0.0, 0.0)];
        let wet = draw(&scene);
        let [dry, wet] = [dry, wet].map(|it| pixel(&it, [50, 55]));
        assert!(wet[0] + 40 < dry[0] && wet[1] > wet[0] + 30, "{name}: {dry:?} {wet:?}");
    }
}

#[test]
fn what_moves_in_the_water_leaves_rings_that_spread_and_end() {
    let still = Frame { waters: vec![water(0.0, 0.0)], ..from_above() };
    let ripple = PlacedRipple { position: [2.0, 0.0, 0.0], radius: 0.3, height: 0.3, age: 0.0 };
    let with = |ripple| draw(&Frame { ripples: vec![ripple], ..still.clone() });
    let calm = draw(&still);
    // How far from the middle of the ring something changes, in pixels.
    let reach = |image: &Image| {
        let all = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| [x, y]));
        let changed = all.filter(|at| pixel(image, *at) != pixel(&calm, *at));
        changed.map(|[x, _]| x.abs_diff(86)).max()
    };
    let [early, late] = [0.1, 0.8].map(|age| reach(&with(PlacedRipple { age, ..ripple })).unwrap());
    assert!(early < late, "{early} {late}");
    assert_eq!(reach(&with(PlacedRipple { age: 5.0, ..ripple })), None);
    // Nor what is of other water, far under this one.
    assert_eq!(reach(&with(PlacedRipple { position: [2.0, -5.0, 0.0], age: 0.3, ..ripple })), None);
}

#[test]
fn the_sky_in_the_water_is_the_one_of_the_picture_with_its_fog() {
    // A dark sky behind bright fog, which is seen in the water where it is clear and deep.
    let mut scene = frame([0.0, 1.0, 8.0], [0.0, 1.0, 0.0]);
    scene.sun = Sun { color: [6.0; 3], ambient: [1.0; 3], ..Sun::default() };
    // Only the water in front of the camera and the sky.
    scene.items.clear();
    let dark = [0.0, 0.0, 0.2];
    scene.sky = Some(Sky { top: dark, horizon: dark, ground: dark });
    scene.fog = Some(Fog { visibility: 50.0, color: Some([1.0; 3]), height: None, lit: true });
    scene.waters = vec![water(0.0, 0.0)];
    let mirror = draw(&scene);
    // The same where the picture does not show what is reflected.
    scene.camera.target = [0.0, 0.0, 4.0];
    let looked_down = draw(&scene);
    for (image, at) in [(&mirror, [50, 54]), (&looked_down, [50, 8])] {
        let [red, _, blue] = pixel(image, at);
        assert!(red > 150 && blue.abs_diff(red) < 40, "{:?}", pixel(image, at));
    }
}
