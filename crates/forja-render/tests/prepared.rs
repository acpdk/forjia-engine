//! The light that was computed before the game is played. Needs a graphics driver, such as Mesa's
//! software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::sync::Arc;

use forja_render::{
    Art, Frame, Image, Item, PlacedLamp, PreparedKind, PreparedLight, PreparedSource,
    PreparedThing, Renderer, pack_light,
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
                    sources.push(PreparedSource {
                        kind,
                        pose: 0,
                        places: Vec::new(),
                        light: Vec::new(),
                    });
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
    let (below, sunny) = (vec![10.0; places as usize], vec![!0; places as usize]);
    // The box that `frame` has.
    let (rotation, size) = (Quat::IDENTITY.to_array(), [2.0; 3]);
    let things = vec![PreparedThing { id: 1, position: [0.0; 3], rotation, size }];
    PreparedLight {
        coarsest: 1.0,
        levels,
        cubes,
        places,
        below,
        sunny,
        sources,
        things,
        poses: Vec::new(),
    }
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

/// A floor that looks up, seen from above, with the light that comes from above and what the floor sends back.
fn floor(things: &[Item]) -> (PreparedLight, Frame) {
    let from_above = |_: usize, _: Vec3| {
        [
            (PreparedKind::SkyTop, Vec4::new(0.0, 0.5, 0.0, 0.5)),
            (PreparedKind::Sun([0.0, 1.0, 0.0]), Vec4::new(0.0, -0.2, 0.0, 0.2)),
        ]
    };
    let mut frame = frame(Some("a.light"));
    frame.camera.position = [0.0, 9.0, 0.01];
    frame.items[0].position = [0.0, -1.0, 0.0];
    frame.items[0].size = [8.0, 2.0, 8.0];
    let light = light(&[], from_above);
    let thing = PreparedThing {
        position: frame.items[0].position,
        size: frame.items[0].size,
        ..light.things[0]
    };
    frame.items.extend(things);
    (PreparedLight { things: vec![thing], ..light }, frame)
}

fn box_at(position: [f32; 3]) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 5, shape: Shape::Box, position, rotation, size: [2.0; 3], color: [0.1; 3] }
}

/// The floor at some metres from its middle.
fn pixel_at(image: &Image, [x, z]: [f32; 2]) -> [u8; 3] {
    // What half of 50 degrees see from 9 metres.
    let across = 4.197;
    let at = |metres: f32| ((metres / across + 1.0) * SIDE as f32 / 2.0) as usize;
    image.rgba[(at(z) * SIDE as usize + at(x)) * 4..][..3].try_into().unwrap()
}

#[test]
fn what_arrives_shades_the_light_around_it_and_leaves_nothing_when_it_goes() {
    let (light, empty) = floor(&[]);
    let played = renderer(light.clone());
    let before = draw(&played, &empty);
    let (_, full) = floor(&[box_at([0.0, 1.0, 0.0])]);
    let with_box = draw(&played, &full);
    let [beside, far] =
        [[1.4, 0.0], [-3.6, 3.6]].map(|at| [&before, &with_box].map(|it| pixel_at(it, at)[1]));
    assert!(beside[0] > beside[1] + 12, "{beside:?}");
    assert!(far[0].abs_diff(far[1]) <= 1, "{far:?}");
    // It walks through the floor in many pictures, and ends as in one alone.
    for step in 0..40 {
        let (_, walks) = floor(&[box_at([step as f32 * 0.05, 1.0, 0.0])]);
        played.draw(&walks, SIDE, SIDE).unwrap();
    }
    let (_, there) = floor(&[box_at([2.0, 1.0, 0.0])]);
    let alone = draw(&renderer(light), &there);
    assert!(most(&draw(&played, &there), &alone) <= 1);
    assert!(most(&draw(&played, &empty), &before) <= 1, "nothing is left of it");
}

#[test]
fn what_arrives_sends_its_colour_to_what_is_beside_it() {
    let red = Item { color: [0.9, 0.0, 0.0], ..box_at([0.0, 1.0, 0.0]) };
    let (light, frame) = floor(&[red]);
    let image = draw(&renderer(light), &frame);
    let pixel = pixel_at(&image, [1.4, 0.0]);
    assert!(pixel[0] > pixel[1] + 3, "{pixel:?}");
}

#[test]
fn what_opens_gives_its_part_of_the_light_as_it_moves() {
    let (shut, _) = floor(&[]);
    let door = |x: f32| box_at([x, 5.0, 0.0]);
    let place = |x: f32| {
        let Item { id, position, rotation, size, .. } = door(x);
        PreparedThing { id, position, rotation, size }
    };
    let mut light = PreparedLight { poses: vec![place(44.0)], ..shut };
    light.things.push(place(40.0));
    let count = light.places;
    light.sources.push(PreparedSource {
        kind: PreparedKind::SkyTop,
        pose: 1,
        places: (0..count).collect(),
        light: vec![pack_light(&[Vec4::new(0.0, 0.3, 0.0, 0.3); 3]); count as usize],
    });
    let played = renderer(light.clone());
    let seen = |x: f32| pixel_at(&draw(&played, &floor(&[door(x)]).1), [1.4, 0.0])[1];
    let [before, half, open, beyond, after] = [40.0, 42.0, 44.0, 50.0, 40.0].map(seen);
    assert!(before + 10 < half && half + 10 < open, "{before} {half} {open}");
    assert!(beyond <= open && beyond > half, "{beyond}");
    assert_eq!(before, after);
    // A level without it has the light of when it was shut.
    assert_eq!(pixel_at(&draw(&renderer(light), &floor(&[]).1), [1.4, 0.0])[1], before);
}

#[test]
fn what_arrives_does_not_light_what_the_sun_or_a_wall_keeps_dark() {
    let red = Item { color: [0.9, 0.0, 0.0], ..box_at([0.0, 1.0, 0.0]) };
    let seen = |sunny: u32, here: f32| {
        let (mut light, mut frame) = floor(&[red]);
        light.sunny.fill(sunny);
        // The sun lights the side of the box that looks at it, and the floor only through the light here.
        let here = pack_light(&[Vec4::W * here; 3]);
        light.sources.iter_mut().for_each(|it| it.light.fill(here));
        frame.sun =
            Sun { direction: [1.0, 0.0, 0.0], color: [3.0; 3], ambient: [0.0; 3], ..frame.sun };
        pixel_at(&draw(&renderer(light), &frame), [1.4, 0.0])[0]
    };
    let [in_sun, in_shade, behind_a_wall] = [seen(1, 0.05), seen(0, 0.05), seen(1, 0.0)];
    assert!(in_sun > in_shade + 20 && behind_a_wall < 3, "{in_sun} {in_shade} {behind_a_wall}");
}
