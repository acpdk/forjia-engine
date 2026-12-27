//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedModel, Renderer};
use forja_schema::{Camera, Projection, Shape, Sun};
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
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material };
    let bounds = [Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0)];
    let model =
        Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() };
    let mut renderer = Renderer::new().unwrap();
    let models = [("mirror".to_string(), model)].into();
    renderer.load(&Art { models, ..Art::default() }).unwrap();
    renderer
}

fn thing(position: Vec3, rotation: Quat, size: Vec3, color: [f32; 3]) -> Item {
    let (position, rotation) = (position.into(), rotation.to_array());
    Item { shape: Shape::Box, position, rotation, size: size.into(), color }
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
        models: vec![PlacedModel { model: "mirror".to_string(), animation: None, item }],
        rooms: vec![room(Vec3::ZERO)],
        sun: Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() },
        ..Frame::new(camera, [0.0, 0.0, 0.2])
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
        image.rgba[start] >= 188 && image.rgba[start + 1] < 60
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
    dark.sun.ambient = [0.5; 3];
    let without = Frame { rooms: Vec::new(), ..still.clone() };
    for (place, frame) in [&still, &still, &moved, &dark, &without, &still].iter().enumerate() {
        let after_others = renderer.render(frame, SIDE, SIDE).unwrap();
        let alone = mirror().render(frame, SIDE, SIDE).unwrap();
        assert!(after_others == alone, "picture {place}");
    }
    let of = |frame| red(&renderer.render(frame, SIDE, SIDE).unwrap());
    assert_ne!(of(&still), of(&moved));
}
