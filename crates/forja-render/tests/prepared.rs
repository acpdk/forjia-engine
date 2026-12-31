//! The light that was computed before the game is played. Needs a graphics driver, such as Mesa's
//! software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::sync::Arc;

use forja_render::{
    Art, Frame, Image, Item, PlacedLamp, PreparedKind, PreparedLight, PreparedSource, Renderer,
    pack_light,
};
use forja_schema::{Camera, Fog, Lamp, Look, Projection, Shape, Sun};
use glam::{IVec3, Quat, Vec3, Vec4};

const SIDE: u32 = 64;
const LAMP: u64 = 7;

/// A box of 2 metres seen from a corner, so that it shows the sides that look at x, y and z.
fn frame(light: Option<&str>) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 50.0 };
    let camera = Camera { position: [3.0, 3.0, 3.0], target: [0.0; 3], projection };
    let name = light.map(str::to_string);
    let look = Look { bounced_light: name.is_some(), prepared_light: name, ..Look::default() };
    let look = Some(Look { contact_shade: false, ..look });
    let sun = Sun { color: [0.0; 3], ambient: [0.4; 3], ..Sun::default() };
    let rotation = Quat::IDENTITY.to_array();
    let color = [0.6; 3];
    let item =
        Item { id: 1, shape: Shape::Box, position: [0.0; 3], rotation, size: [2.0; 3], color };
    Frame { items: vec![item], look, sun, ..Frame::new(camera, [0.0; 3]) }
}

/// Cubes with 1 metre between places around the box, each with its own places, and inside the first a
/// smaller one for each that `finer` names.
fn light(
    finer: &[[i32; 3]],
    light_of: impl Fn(usize, Vec3) -> [(PreparedKind, Vec4); 2],
) -> PreparedLight {
    let around = (0..8).map(|it| [-(it & 1), -(it >> 1 & 1), -(it >> 2)]);
    let levels = [around.collect::<Vec<_>>(), finer.to_vec()];
    let mut numbers = 0..;
    let levels =
        levels.map(|it| it.into_iter().zip(&mut numbers).collect::<Vec<([i32; 3], u32)>>());
    let mut sources: Vec<PreparedSource> = Vec::new();
    let mut cubes = Vec::new();
    for (level, cube) in
        levels.iter().enumerate().flat_map(|(a, it)| it.iter().map(move |b| (a, b.0)))
    {
        cubes.push(std::array::from_fn(|inside| {
            let number = u32::try_from(cubes.len() * 125 + inside).unwrap();
            let inside = i32::try_from(inside).unwrap();
            let inside = IVec3::new(inside % 5, inside / 5 % 5, inside / 25);
            let place = (IVec3::from(cube) * 4 + inside).as_vec3() / (1 << level) as f32;
            for (index, (kind, light)) in light_of(level, place).into_iter().enumerate() {
                if sources.len() <= index {
                    sources.push(PreparedSource { kind, places: Vec::new(), light: Vec::new() });
                }
                sources[index].places.push(number);
                sources[index].light.push(pack_light(&[light; 3]));
            }
            number
        }));
    }
    let places = u32::try_from(cubes.len() * 125).unwrap();
    let [first, second] = levels;
    let levels = vec![first, second];
    PreparedLight { coarsest: 1.0, levels, cubes, places, sources, things: Vec::new() }
}

/// The light from all sides, the same everywhere, and nothing of the lamp.
fn even(_: usize, _: Vec3) -> [(PreparedKind, Vec4); 2] {
    [(PreparedKind::SkyTop, Vec4::W), (PreparedKind::Lamp(LAMP, [0.0, 9.0, 0.0]), Vec4::ZERO)]
}

fn renderer(light: PreparedLight) -> Renderer {
    let mut renderer = Renderer::new().unwrap();
    let prepared_light = [("a.light".to_string(), Arc::new(light))].into();
    // Its shaders have no other light from all sides.
    let looks = frame(Some("a.light")).look.into_iter().collect();
    renderer.load(&Art { prepared_light, looks, ..Art::default() }).unwrap();
    renderer
}

fn draw(renderer: &Renderer, frame: &Frame) -> Image {
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn most(a: &Image, b: &Image) -> u8 {
    a.rgba.iter().zip(&b.rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

/// The green of the sides that look at x, y and z.
fn sides(image: &Image) -> [u8; 3] {
    let at = |x: u32, y: u32| image.rgba[((y * SIDE + x) * 4 + 1) as usize];
    [at(38, 30), at(32, 24), at(26, 30)]
}

#[test]
fn an_even_light_that_was_prepared_is_the_even_light() {
    let mut renderer = renderer(light(&[], even));
    let prepared = draw(&renderer, &frame(Some("a.light")));
    let plain = draw(&renderer, &frame(None));
    assert!(most(&prepared, &plain) <= 2, "{}", most(&prepared, &plain));
    let mut mirrored = frame(Some("a.light"));
    mirrored.look = mirrored.look.map(|look| Look { mirrors: true, ..look });
    let mirrored = draw(&renderer, &mirrored);
    assert!(most(&mirrored, &plain) <= 2, "{}", most(&mirrored, &plain));
    let in_fog = |light| {
        let fog = Some(Fog { visibility: 10.0, color: None, height: None, lit: true });
        draw(&renderer, &Frame { fog, ..frame(light) })
    };
    let (prepared, no_light) = (in_fog(Some("a.light")), in_fog(None));
    assert!(most(&prepared, &no_light) <= 2, "{}", most(&prepared, &no_light));
    assert!(most(&no_light, &plain) > 20);
    // One that was not loaded leaves the light that bounces as it is.
    let name = "b.light";
    let looks = frame(Some(name)).look.into_iter().collect();
    renderer.load(&Art { looks, ..Art::default() }).unwrap();
    let other = draw(&renderer, &frame(Some(name)));
    assert!(most(&other, &plain) <= 6, "{}", most(&other, &plain));
}

#[test]
fn each_side_takes_its_own_light_from_the_finest_cube_that_has_it() {
    let of_x = |level: usize, _: Vec3| {
        let light = if level == 0 { Vec4::new(0.8, 0.0, 0.0, 0.9) } else { Vec4::W * 0.1 };
        [(PreparedKind::SkyTop, light), (PreparedKind::Glow, Vec4::ZERO)]
    };
    let [x, y, z] = sides(&draw(&renderer(light(&[], of_x)), &frame(Some("a.light"))));
    assert!(x > y + 30 && y.abs_diff(z) <= 1, "{x} {y} {z}");
    // The smaller cube is from 0 to 2 metres along each axis: it has the corner that is seen.
    let [x, y, z] = sides(&draw(&renderer(light(&[[0; 3]], of_x)), &frame(Some("a.light"))));
    assert!(x < 60 && x.abs_diff(y) <= 1 && y.abs_diff(z) <= 1, "{x} {y} {z}");
}

#[test]
fn a_colour_that_changes_is_seen_at_once_and_ends_as_in_a_picture_alone() {
    let half = |_: usize, place: Vec3| {
        let of_lamp = Vec4::W * (place.x + 2.0).max(0.0) * 0.2;
        let place = PreparedKind::Lamp(LAMP, [0.0, 9.0, 0.0]);
        [(PreparedKind::SkyTop, Vec4::W * 0.5), (place, of_lamp)]
    };
    let light = light(&[], half);
    let mut frame = frame(Some("a.light"));
    let rotation = Quat::IDENTITY.to_array();
    let (position, size, color) = ([0.0, 9.0, 0.0], [0.1; 3], [1.0; 3]);
    let item = Item { id: LAMP, shape: Shape::Box, position, rotation, size, color };
    // Its own light does not arrive so far.
    let lamp = Lamp { color: [1.0; 3], reach: 1.0, ..Lamp::default() };
    frame.lamps = vec![PlacedLamp { lamp, item }];
    let played = renderer(light.clone());
    let first = draw(&played, &frame);
    for step in 0..50 {
        frame.lamps[0].lamp.color = [0.02 * step as f32; 3];
        frame.sun.ambient = [0.4 + 0.01 * step as f32; 3];
        draw(&played, &frame);
    }
    frame.lamps[0].lamp.color = [0.0; 3];
    frame.sun.ambient = [0.4; 3];
    let last = draw(&played, &frame);
    assert_eq!(most(&last, &draw(&renderer(light.clone()), &frame)), 0);
    assert!(sides(&first)[0] > sides(&last)[0] + 20, "{:?} {:?}", sides(&first), sides(&last));
    // The lamp went away from where its light was computed.
    frame.lamps[0].lamp.color = [1.0; 3];
    frame.lamps[0].item.position = [0.0, 5.0, 0.0];
    assert_eq!(most(&last, &draw(&played, &frame)), 0);
}

#[test]
fn the_sun_between_two_known_directions_takes_a_part_of_each() {
    let suns = |_: usize, _: Vec3| {
        [
            (PreparedKind::Sun([1.0, 0.0, 0.0]), Vec4::W * 0.2),
            (PreparedKind::Sun([0.0, 1.0, 0.0]), Vec4::W * 0.6),
        ]
    };
    let renderer = renderer(light(&[], suns));
    let mut frame = frame(Some("a.light"));
    frame.sun = Sun { color: [1.0; 3], ambient: [0.0; 3], ..Sun::default() };
    // From behind the side that looks at z, which has only the light from all sides.
    let mut seen = |x: f32, y: f32| {
        frame.sun.direction = [x, y, -0.01];
        sides(&draw(&renderer, &frame))[2]
    };
    let [low, middle, high] = [seen(1.0, 0.0), seen(1.0, 1.0), seen(0.0, 1.0)];
    assert!(low + 15 < middle && middle + 15 < high, "{low} {middle} {high}");
}
