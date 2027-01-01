//! Many lamps, of which each pixel looks at those that reach it. Needs a graphics driver; on a computer without a
//! graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, PlacedLamp, Quality, Renderer};
use forja_schema::{Camera, Fog, Lamp, Look, Projection, Shape, Sun};

const SIDE: u32 = 96;
const PERSPECTIVE: Projection = Projection::Perspective { fov_degrees: 60.0 };

fn thing(position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 0, shape: Shape::Box, position, rotation, size, color: [0.8; 3] }
}

/// A floor of 24 metres with four posts, seen from above one side, in the dark.
fn yard(projection: Projection, lamps: Vec<PlacedLamp>, many_lamps: bool) -> Frame {
    let camera = Camera { position: [0.0, 9.0, 11.0], target: [0.0; 3], projection };
    let sun = Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() };
    let look = Look { contact_shade: false, ..Look::default() };
    let posts = [[-3.0, -2.0], [2.0, -3.0], [-2.0, 3.0], [3.0, 2.0]];
    let mut items = vec![thing([0.0, -0.5, 0.0], [24.0, 1.0, 24.0])];
    items.extend(posts.map(|[x, z]| thing([x, 1.0, z], [0.6, 2.0, 0.6])));
    let quality = Quality { steady: true, many_lamps, ..Quality::default() };
    Frame { items, sun, lamps, look: Some(look), quality, ..Frame::new(camera, [0.0; 3]) }
}

/// A square of lamps over the floor, each of a colour, with the light of one shared by all.
fn lamps(side: u8, reach: f32, shadows: bool) -> Vec<PlacedLamp> {
    let count = f32::from(side);
    let place = |it: u8| (f32::from(it) + 0.5) * 12.0 / count - 6.0;
    let light = 60.0 / (count * count);
    let lamp = |x: u8, z: u8| {
        let hues = [[1.0, 0.5, 0.2], [0.3, 0.6, 1.0], [0.6, 1.0, 0.4]];
        let color = hues[usize::from((x + z) % 3)].map(|it: f32| it * light);
        let item = thing([place(x), 2.5, place(z)], [0.0; 3]);
        PlacedLamp { lamp: Lamp { color, reach, shadows, ..Lamp::default() }, item }
    };
    (0..side).flat_map(|x| (0..side).map(move |z| lamp(x, z))).collect()
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

/// The mean of all the bytes of colour, and the mean difference between two pictures.
fn compare(a: &Image, b: &Image) -> (f64, f64, f64) {
    let mean = |values: Vec<f64>| values.iter().sum::<f64>() / values.len() as f64;
    let of = |image: &Image| mean(image.rgba.iter().map(|it| f64::from(*it)).collect());
    let apart = a.rgba.iter().zip(&b.rgba).map(|(a, b)| f64::from(a.abs_diff(*b))).collect();
    (of(a), of(b), mean(apart))
}

fn assert_alike(a: &Image, b: &Image, most: f64, what: &str) {
    let (first, second, apart) = compare(a, b);
    assert!(first > 80.0, "{what}: too dark to tell, {first}");
    assert!(
        (first - second).abs() < most / 2.0 && apart < most,
        "{what}: {first} {second} {apart}"
    );
}

#[test]
fn a_few_lamps_look_the_same_as_without_many_lamps() {
    // The maps have fewer pixels, so shadows are left for another test.
    for projection in [PERSPECTIVE, Projection::Orthographic { height: 14.0 }] {
        let draw = |many| draw(&yard(projection.clone(), lamps(2, 9.0, false), many));
        assert_alike(&draw(false), &draw(true), 0.05, "4 lamps");
    }
}

#[test]
fn the_light_of_64_lamps_in_one_place_is_whole() {
    // Each of them reaches everything, and 64 is the most of one cell.
    // Without other pictures to clean it, any noise would be seen.
    for (projection, steady) in [
        (PERSPECTIVE, true),
        (PERSPECTIVE, false),
        (Projection::Orthographic { height: 14.0 }, false),
    ] {
        let draw = |many| {
            let mut frame = yard(projection.clone(), lamps(8, 30.0, false), many);
            frame.quality.steady = steady;
            draw(&frame)
        };
        assert_alike(&draw(false), &draw(true), 0.05, "64 lamps");
    }
}

#[test]
fn many_lamps_cast_the_same_shadows_as_a_few() {
    // 16 is the most that the other way does. They are lower than the walls.
    let draw = |shadows, many| {
        let mut frame = yard(PERSPECTIVE, lamps(4, 14.0, shadows), many);
        frame.lamps.iter_mut().for_each(|it| it.item.position[1] = 1.0);
        // Three long walls, so that most of the floor is in some shadow.
        let walls = [-3.0, 0.0, 3.0].map(|x| thing([x, 1.0, 0.0], [0.2, 2.0, 24.0]));
        frame.items.extend(walls);
        draw(&frame)
    };
    let few = draw(true, false);
    let shaded = compare(&few, &draw(false, true)).2;
    let apart = compare(&few, &draw(true, true)).2;
    assert!(apart * 3.0 < shaded, "{apart} {shaded}");
}

#[test]
fn far_more_lamps_than_16_cast_shadows() {
    // A roof over the floor, without posts, stops all the light.
    let scene = |shadows| {
        let mut frame = yard(PERSPECTIVE, lamps(10, 4.0, shadows), true);
        frame.items.truncate(1);
        frame.items.push(thing([0.0, 1.8, 0.0], [24.0, 0.1, 24.0]));
        frame.camera.position = [0.0, 1.2, 8.0];
        frame.camera.target = [0.0, 0.0, 0.0];
        draw(&frame)
    };
    let brightest = |image: &Image| image.rgba.chunks(4).map(|it| it[0]).max().unwrap();
    assert!(brightest(&scene(false)) > 30);
    assert!(brightest(&scene(true)) <= 1, "{}", brightest(&scene(true)));
}

#[test]
fn pictures_that_follow_each_other_come_to_the_one_alone() {
    let renderer = Renderer::new().unwrap();
    let frame = yard(PERSPECTIVE, lamps(6, 9.0, true), true);
    let alone = renderer.render(&frame, SIDE, SIDE).unwrap();
    let next = || renderer.render_next(&frame, SIDE, SIDE).unwrap();
    let pictures: Vec<Image> = (0..40).map(|_| next()).collect();
    assert_alike(&alone, &pictures[39], 3.0, "after 40 pictures");
    // And they do not shake.
    let shake = compare(&pictures[38], &pictures[39]).2;
    assert!(shake < 1.0, "{shake}");
}

#[test]
fn the_noise_stays_low_while_the_camera_moves() {
    let renderer = Renderer::new().unwrap();
    let scene = |step: u8, many| {
        let mut frame = yard(PERSPECTIVE, lamps(4, 14.0, true), many);
        frame.camera.position[0] += f32::from(step) * 0.05;
        frame
    };
    let after = |many| {
        let last =
            (0..20).map(|step| renderer.render_next(&scene(step, many), SIDE, SIDE).unwrap());
        last.last().unwrap()
    };
    let expected = renderer.render(&scene(19, false), SIDE, SIDE).unwrap();
    let [few, many] = [false, true].map(|many| compare(&expected, &after(many)).2);
    assert!(many < few + 3.0, "{few} {many}");
}

#[test]
fn a_picture_alone_does_not_know_of_those_before() {
    let renderer = Renderer::new().unwrap();
    let frame = yard(PERSPECTIVE, lamps(6, 9.0, true), true);
    let first = renderer.render(&frame, SIDE, SIDE).unwrap();
    let mut other = yard(PERSPECTIVE, lamps(3, 9.0, true), true);
    other.camera.position = [5.0, 6.0, 3.0];
    (0..3).for_each(|_| drop(renderer.render_next(&other, SIDE, SIDE).unwrap()));
    // The other way uses the same texture for its maps.
    let few = yard(PERSPECTIVE, lamps(2, 9.0, true), false);
    let expected = draw(&few);
    assert!(renderer.render(&few, SIDE, SIDE).unwrap() == expected);
    assert!(renderer.render(&frame, SIDE, SIDE).unwrap() == first);
}

#[test]
fn many_lamps_light_the_fog_and_rooms() {
    let scene = |many, is_room: bool| {
        let mut frame = yard(PERSPECTIVE, lamps(4, 14.0, true), many);
        if is_room {
            frame.rooms.push(thing([0.0, 2.0, 0.0], [24.0, 6.0, 24.0]));
        } else {
            let color = Some([1.0; 3]);
            frame.fog = Some(Fog { visibility: 25.0, color, height: None, lit: true });
        }
        draw(&frame)
    };
    for is_room in [false, true] {
        assert_alike(&scene(false, is_room), &scene(true, is_room), 3.5, "fog or room");
    }
}

#[test]
fn what_is_behind_a_wall_changes_nothing_and_what_is_beside_it_does() {
    let draw = |x: f32| {
        let mut frame = yard(PERSPECTIVE, lamps(5, 9.0, true), true);
        frame.quality = Quality { clean: true, many_lamps: true, ..Quality::default() };
        frame.camera =
            Camera { position: [0.0, 1.5, 10.0], target: [0.0, 1.5, 0.0], ..frame.camera };
        frame.items.push(thing([0.0, 3.0, 5.0], [4.0, 7.0, 0.2]));
        if x.is_finite() {
            let mut lamp = lamps(1, 1.5, true).remove(0);
            lamp.item.position = [x, 1.5, -2.0];
            frame.lamps.push(lamp);
            frame.items.push(thing([x, 1.5, -2.5], [0.5; 3]));
        }
        draw(&frame)
    };
    let without = draw(f32::INFINITY);
    assert!(draw(0.0) == without);
    assert!(draw(5.5) != without);
}
