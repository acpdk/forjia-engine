//! Cloth and what broke, in the engine and in the judge. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::disallowed_methods, clippy::unwrap_used)]

mod agree;

use std::collections::BTreeMap;

use agree::agree_on;
use forja_judge::Judge;
use forja_pieces::{Cell, Cut, Piece};
use forja_render::{Art, Frame, Item, MaterialArt, PlacedCloth, PlacedPiece, Renderer};
use forja_schema::{Camera, Cloth, Coat, Projection, Shape, Sun};
use glam::{Quat, Vec3};

fn frame(direction: [f32; 3]) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 40.0 };
    let camera = Camera { position: [0.6, 1.0, 4.0], target: [0.0; 3], projection };
    let color = [0.9, 0.8, 0.6];
    let sun = Sun { direction, color, ambient: [0.0; 3], shadows: false, ..Sun::default() };
    Frame { sun, ..Frame::new(camera, [0.0; 3]) }
}

fn item(shape: Shape, position: Vec3, size: Vec3) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item {
        id: 1,
        shape,
        position: position.into(),
        rotation,
        size: size.into(),
        color: [0.8, 0.4, 0.3],
    }
}

/// A cloth of 3 by 2 metres with folds and few points, which the engine makes round.
fn curtain(coat: Option<Coat>) -> PlacedCloth {
    let row = 13;
    let point = |at: usize| {
        let (x, y) = ((at % row) as f32 / 12.0, (at / row) as f32 / 8.0);
        [x * 3.0 - 1.5, 1.0 - y * 2.0, (x * 14.0).sin() * 0.2 * (0.4 + y)]
    };
    PlacedCloth {
        cloth: Cloth::default(),
        coat,
        item: item(Shape::Box, Vec3::ZERO, Vec3::new(3.0, 2.0, 0.01)),
        points: (0..row * 9).map(point).collect(),
        row,
        on: None,
    }
}

#[test]
fn a_cloth_has_the_folds_and_the_light_that_it_has_in_the_engine() {
    let renderer = Renderer::new().unwrap();
    for (name, direction) in [("in front", [0.4, 0.6, 1.0]), ("behind", [0.4, 0.6, -1.0])] {
        // Seen from the side that the sun lights, which is its back in the second one.
        let mut frame = frame(direction);
        frame.camera.position[2] *= direction[2];
        frame.cloths.push(curtain(None));
        agree_on(name, &renderer, &frame, &Art::default());
    }
}

#[test]
fn a_cloth_has_its_material_of_the_game() {
    let source = "fn surface(at: At, plain: Surface) -> Surface {
        var out = plain;
        out.color = vec3f(fract(at.uv.x * 2), at.uv.y, 0.3) * (0.7 + 0.3 * at.normal.z);
        out.is_unlit = true;
        return out;
    }";
    let own = MaterialArt {
        source: source.to_string(),
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    };
    let art = Art {
        materials: [("own".to_string(), own)].into(),
        coated_cloths: ["own".to_string()].into(),
        ..Art::default()
    };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    let mut frame = frame([0.0, 1.0, 0.0]);
    let coat = Coat { name: "own".to_string(), numbers: BTreeMap::new() };
    frame.cloths.push(curtain(Some(coat)));
    agree_on("a cloth with a material", &renderer, &frame, &art);
    // Without it the cloth stays.
    let seen = Judge::seen_part(&frame, &Art::default());
    assert_eq!(Judge::leaves_out(&frame, &Art::default()), ["the material own"]);
    assert!(seen.cloths.len() == 1 && seen.cloths.iter().all(|it| it.coat.is_none()));
}

#[test]
fn what_broke_has_the_pieces_and_the_light_that_it_has_in_the_engine() {
    let renderer = Renderer::new().unwrap();
    for shape in [Shape::Box, Shape::Ball] {
        let size = Vec3::splat(2.2);
        let cut = Cut { shape, size, is_flat: false, pieces: 4, seed: 1, hit: None };
        let turn = Quat::from_rotation_y(0.5);
        let place = |(number, cell): (u32, Option<Cell>)| {
            let cell = cell?;
            let [low, high] = cell.bounds()?;
            let whole = item(shape, turn * cell.middle()? * 1.3, high - low);
            let item = Item { rotation: turn.to_array(), id: number.into(), ..whole };
            Some(PlacedPiece { piece: Piece { cut, number, seconds_left: None }, item })
        };
        let mut frame = frame([0.4, 0.8, 1.0]);
        frame.pieces = (0..).zip(cut.cells()).filter_map(place).collect();
        agree_on(&format!("{shape:?}"), &renderer, &frame, &Art::default());
    }
}
