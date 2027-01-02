//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedEffect, PlacedLamp, PlacedModel, Renderer};
use forja_schema::{Camera, Effect, Emitter, Lamp, Matter, Projection, Shape, Sky, Sun};
use glam::{Quat, Vec3};

const SIDE: u32 = 100;
/// Where the mirror is, away from the middle of the room.
const PLACE: Vec3 = Vec3::new(1.0, 0.5, -1.0);

fn mirror() -> Renderer {
    let corner = |x: f32, y: f32| Vertex {
        position: Vec3::new(x, y, 0.0),
        normal: Vec3::Z,
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    };
    let vertices = vec![corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)];
    let material = Material { metallic: 1.0, roughness: 0.0, ..Material::default() };
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0)];
    let model =
        Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() };
    let mut renderer = Renderer::new().unwrap();
    let models = [("mirror".to_string(), model)].into();
    // One red spot that lasts ten seconds, still.
    let spot = Effect {
        count: 1,
        life: 10.0,
        once: true,
        direction: [0.0, 1.0, 0.0],
        spread: 0.0,
        speed: [0.0; 2],
        gravity: [0.0; 3],
        size: [2.0; 2],
        color: [[1.0, 0.0, 0.0]; 2],
        opacity: [1.0; 2],
        adds_light: false,
        ragged: 0.0,
        stretch: 1.0,
        lit: false,
        drag: 0.0,
        swirl: 0.0,
        trail: false,
        image: None,
        spin: [0.0; 2],
        made_of: Matter::Puffs,
        wind: 0.0,
        with: Vec::new(),
        above: 0.0,
        within: 1.0,
        wait: 0.0,
        grows: false,
        begun: false,
    };
    let effects = [("spot".to_string(), spot)].into();
    renderer.load(&Art { models, effects, ..Art::default() }).unwrap();
    renderer
}

fn thing(position: Vec3, rotation: Quat, size: Vec3, color: [f32; 3]) -> Item {
    let (position, rotation) = (position.into(), rotation.to_array());
    Item { id: 0, shape: Shape::Box, position, rotation, size: size.into(), color }
}

/// A mirror in a room of 10 metres that shows what is towards `side`, where there is a red square
/// of 40 centimetres on the wall, and the camera that looks at the mirror.
fn scene(side: Vec3) -> Frame {
    let to_camera = if side.x == 0.0 { Vec3::X } else { Vec3::Z };
    let projection = Projection::Orthographic { height: 2.0 };
    let position = (PLACE + to_camera * 3.0).into();
    let camera = Camera { position, target: PLACE.into(), projection };
    let turn = Quat::from_rotation_arc(Vec3::Z, (side + to_camera).normalize());
    let item = thing(PLACE, turn, Vec3::ONE, [1.0; 3]);
    let on_the_wall = PLACE - side * PLACE.dot(side) + side * 5.0;
    let size = Vec3::splat(0.4) - side.abs() * 0.38;
    Frame {
        items: vec![thing(on_the_wall, Quat::IDENTITY, size, [1.0, 0.0, 0.0])],
        models: vec![PlacedModel {
            model: "mirror".to_string(),
            coat: None,
            animation: None,
            expression: BTreeMap::new(),
            item,
        }],
        rooms: vec![room(Vec3::ZERO)],
        // In the room only the background lights it.
        sun: Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() },
        ..Frame::new(camera, [1.0; 3])
    }
}

/// It is turned, which changes nothing in a cube.
fn room(position: Vec3) -> Item {
    let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    thing(position, turn, Vec3::splat(10.0), [1.0; 3])
}

/// Where at least half of the light is that of the square, whose edges are soft.
fn red(image: &Image) -> Vec<(u32, u32)> {
    let is_red = |place: &u32| {
        let start = (place * 4) as usize;
        image.rgba[start] >= 188 && image.rgba[start + 1] < 188
    };
    (0..SIDE * SIDE).filter(is_red).map(|place| (place % SIDE, place / SIDE)).collect()
}

#[test]
fn a_mirror_shows_what_is_in_the_room_where_it_is() {
    let renderer = mirror();
    for side in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
        let mut frame = scene(side);
        // 50 pixels a metre, so the square has 20 of a side, in the middle.
        let found = red(&renderer.render(&frame, SIDE, SIDE).unwrap());
        assert!(found.len().abs_diff(400) < 90, "{side}: {}", found.len());
        assert!(found.iter().all(|(x, y)| (37..63).contains(x) && (37..63).contains(y)), "{side}");
        // A mirror out of the room does not know what is in it.
        frame.rooms = vec![room(Vec3::splat(20.0))];
        assert_eq!(red(&renderer.render(&frame, SIDE, SIDE).unwrap()).len(), 0, "{side}");
    }
}

#[test]
fn reflections_follow_what_changes_in_the_room() {
    let renderer = mirror();
    let still = scene(Vec3::X);
    let mut moved = still.clone();
    moved.items[0].position[1] += 0.2;
    let mut dark = still.clone();
    dark.background = [0.5; 3];
    let without = Frame { rooms: Vec::new(), ..still.clone() };
    for (place, frame) in [&still, &still, &moved, &dark, &without, &still].iter().enumerate() {
        let after_others = renderer.render(frame, SIDE, SIDE).unwrap();
        let alone = mirror().render(frame, SIDE, SIDE).unwrap();
        assert!(after_others == alone, "picture {place}");
    }
    let of = |frame| red(&renderer.render(frame, SIDE, SIDE).unwrap());
    assert_ne!(of(&still), of(&moved));
}

/// A closed room of 10 metres, white but for its red wall at -x, seen from its middle.
fn closed(lamps: Vec<PlacedLamp>) -> Frame {
    let sides = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
    let wall = |side: Vec3| {
        let color = if side == Vec3::NEG_X { [1.0, 0.0, 0.0] } else { [1.0; 3] };
        thing(side * 5.5, Quat::IDENTITY, Vec3::splat(12.0) - side.abs() * 11.0, color)
    };
    let projection = Projection::Perspective { fov_degrees: 90.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    Frame {
        items: sides.map(wall).into(),
        lamps,
        rooms: vec![room(Vec3::ZERO)],
        sky: Some(Sky { top: [1.0; 3], horizon: [1.0; 3], ground: [1.0; 3] }),
        sun: Sun { color: [0.0; 3], ..Sun::default() },
        ..Frame::new(camera, [0.0; 3])
    }
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn the_sky_does_not_light_a_closed_room() {
    let renderer = Renderer::new().unwrap();
    let mut frame = closed(Vec::new());
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    assert!(image.rgba.chunks(4).all(|it| it[..3] == [0; 3]));
    // Without the front wall it does.
    frame.items.pop();
    frame.camera.target = [0.0, 0.0, 1.0];
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    assert!(pixel(&image, 50, 50)[0] > 60, "{:?}", pixel(&image, 50, 50));
}

#[test]
fn the_sun_does_not_light_a_closed_room() {
    // Two metres high, so its floor and its walls are far for its height.
    let slab =
        |height: f32| thing(Vec3::Y * height, Quat::IDENTITY, Vec3::new(12.0, 1.0, 12.0), [1.0; 3]);
    let light = |color: f32| {
        let mut frame = closed(Vec::new());
        frame.items.extend([slab(1.5), slab(-1.5)]);
        let direction = [0.4, 1.0, 0.3];
        frame.sun = Sun { direction, color: [color; 3], shadows: true, ..frame.sun };
        Renderer::new().unwrap().render(&frame, SIDE, SIDE).unwrap()
    };
    let image = light(3.0);
    assert!(image == light(0.0), "{:?}", [10, 50, 90].map(|y| pixel(&image, 50, y)));
}

#[test]
fn light_takes_the_colour_of_a_wall_to_what_is_near_it() {
    // It lights the middle of the red wall alone, two metres away from it.
    let item = thing(Vec3::new(-3.0, 0.0, 0.0), Quat::IDENTITY, Vec3::splat(0.1), [1.0; 3]);
    let lamp = Lamp { color: [9.0; 3], reach: 3.5, ..Lamp::default() };
    let image =
        Renderer::new().unwrap().render(&closed(vec![PlacedLamp { lamp, item }]), SIDE, SIDE);
    let image = image.unwrap();
    // The wall in front, from near the red one to far.
    let line = [3, 25, 50, 75, 97].map(|x| pixel(&image, x, 50));
    assert!(line.iter().all(|[red, green, _]| *red > 20 && *green < red / 2), "{line:?}");
    // The corner sees the light of the wall from its side, so it receives less.
    assert!(line[1..].is_sorted_by(|a, b| a[0] > b[0]), "{line:?}");
}

#[test]
fn a_room_under_an_even_sky_has_its_light() {
    // The same from everywhere, so every side of a thing receives all of it.
    let even = Sky { top: [0.5; 3], horizon: [0.5; 3], ground: [0.5; 3] };
    let turn = Quat::from_rotation_y(0.6);
    for position in [Vec3::new(3.0, 0.0, 0.0), Vec3::new(-2.0, 1.0, -3.0)] {
        let mut frame = closed(Vec::new());
        frame.items = vec![thing(position, turn, Vec3::ONE, [1.0; 3])];
        frame.sky = Some(even.clone());
        frame.camera.position = (position + Vec3::new(1.0, 2.0, 3.0)).into();
        frame.camera.target = position.into();
        let image = Renderer::new().unwrap().render(&frame, SIDE, SIDE).unwrap();
        let found: Vec<_> = image.rgba.chunks(4).map(|it| it[0]).collect();
        assert!(found.iter().all(|it| it.abs_diff(188) <= 2), "{:?}", found.iter().min());
    }
}

#[test]
fn a_mirror_shows_the_flames_unless_they_burn_in_the_middle_of_the_room() {
    let renderer = mirror();
    let mut frame = scene(Vec3::X);
    let square = frame.items.pop().unwrap();
    let spots = |frame: &Frame| red(&renderer.render(frame, SIDE, SIDE).unwrap());
    let effect = |position: Vec3, start| PlacedEffect {
        layer: 0,
        emitter: Emitter { effect: "spot".to_string(), start },
        item: thing(position, Quat::IDENTITY, Vec3::splat(0.001), [1.0; 3]),
        seed: 1,
        trail: Vec::new(),
    };
    assert_eq!(spots(&frame).len(), 0);
    frame.effects = vec![effect(square.position.into(), 5)];
    assert_eq!(spots(&frame).len(), 0, "it has not started");
    frame.tick = 5;
    let found = spots(&frame);
    assert!(found.contains(&(SIDE / 2, SIDE / 2)), "{found:?}");
    // Just above the middle, in a mirror that shows what is above.
    let mut frame = Frame { tick: 5, ..scene(Vec3::Y) };
    frame.items.clear();
    frame.effects = vec![effect(Vec3::Y * 0.4, 5)];
    let in_the_mirror = |(x, y): &(u32, u32)| (35..65).contains(x) && (35..65).contains(y);
    let reflected = spots(&frame).into_iter().filter(in_the_mirror).count();
    assert_eq!(reflected, 0, "it would hide everything");
}

#[test]
fn a_mirror_is_the_same_when_only_the_flames_are_drawn_again() {
    let (kept, alone) = (mirror(), mirror());
    let mut frame = scene(Vec3::X);
    let square = frame.items.pop().unwrap();
    frame.tick = 5;
    let mut before = None;
    let mut same = |frame: &Frame, what: &str| {
        alone.forget();
        let draw = |it: &Renderer| it.render(frame, SIDE, SIDE).unwrap();
        let image = draw(&kept);
        assert!(image == draw(&alone), "{what}");
        assert!(before.replace(image.clone()) != Some(image), "{what}: nothing changed");
    };
    same(&frame, "no flames");
    let place = Vec3::from(square.position);
    for step in 0..4_u8 {
        let item = thing(
            place + Vec3::Y * 0.1 * f32::from(step),
            Quat::IDENTITY,
            Vec3::splat(0.001),
            [1.0; 3],
        );
        let emitter = Emitter { effect: "spot".to_string(), start: 5 };
        frame.effects = vec![PlacedEffect { layer: 0, emitter, item, seed: 1, trail: Vec::new() }];
        same(&frame, "the flames move, and leave nothing where they were");
    }
    frame.items.push(Item { color: [0.0, 1.0, 0.0], ..square });
    same(&frame, "something comes behind them");
    frame.effects.clear();
    same(&frame, "they go out");
}
