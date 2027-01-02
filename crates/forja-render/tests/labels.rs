//! Letters on the things of the scene and above them.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_assets::{Font, Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedLabel, PlacedModel, RenderError, Renderer};
use forja_schema::{Camera, Label, LabelPlace, Pixels, Projection, Shape, Sun};
use glam::{Quat, Vec3};

#[path = "../../forja-assets/tests/letters/mod.rs"]
mod letters;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];
const SIDE: u32 = 200;

fn art() -> Art {
    let fonts = [("font".to_string(), Font::read(letters::letters()).unwrap())].into();
    Art { fonts, ..Art::default() }
}

fn draw(art: &Art, frame: &Frame) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

/// A box of a metre in the middle, a little green, that says `text` in red.
fn board(text: &str, place: LabelPlace) -> (Item, PlacedLabel) {
    let item = Item {
        id: 0,
        shape: Shape::Box,
        position: [0.0; 3],
        rotation: Quat::IDENTITY.to_array(),
        size: [1.0; 3],
        color: [0.0, 1.0, 0.0],
    };
    let label = Label {
        text: text.to_string(),
        font: "font".to_string(),
        place,
        size: 0.5,
        color: [1.0, 0.0, 0.0],
        outline: None,
    };
    (item, PlacedLabel { label, item, layer: 0 })
}

/// Two metres of the scene in 200 pixels, on blue, with the same light everywhere.
fn frame(from: Vec3, boards: Vec<(Item, PlacedLabel)>) -> Frame {
    let projection = Projection::Orthographic { height: 2.0 };
    let camera = Camera { position: from.into(), target: [0.0; 3], projection };
    let (items, labels) = boards.into_iter().unzip();
    let sun = Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() };
    Frame { items, labels, sun, ..Frame::new(camera, [0.0, 0.0, 1.0]) }
}

fn pixel(image: &Image, x: usize, y: usize) -> [u8; 3] {
    let start = (y * image.width as usize + x) * 4;
    image.rgba[start..start + 3].try_into().unwrap()
}

fn count(image: &Image, color: [u8; 3]) -> usize {
    image.rgba.chunks(4).filter(|it| it[..3] == color).count()
}

/// The first and the last places with that colour, across and down.
fn ends(image: &Image, color: [u8; 3]) -> [usize; 4] {
    let side = SIDE as usize;
    let all = (0..side * side).filter(|it| pixel(image, it % side, it / side) == color);
    all.fold([side, 0, side, 0], |[left, right, top, bottom], it| {
        let (x, y) = (it % side, it / side);
        [left.min(x), right.max(x), top.min(y), bottom.max(y)]
    })
}

#[test]
fn letters_are_in_the_middle_of_the_front_and_only_there() {
    let on_front = frame(Vec3::Z * 5.0, vec![board("o", LabelPlace::Front)]);
    let image = draw(&art(), &on_front);
    // The line is 50 pixels tall and 25 wide. The middle of the square of `o` is 30 below its top.
    let [left, right, top, bottom] = ends(&image, RED);
    assert!((left + right).abs_diff(200) <= 2, "{left} {right}");
    assert!((top + bottom).abs_diff(2 * (100 - 25 + 30)) <= 2, "{top} {bottom}");
    assert_eq!(pixel(&image, 100, 105), GREEN);
    for from in [Vec3::NEG_Z, Vec3::X, Vec3::NEG_X] {
        let image =
            draw(&art(), &Frame { camera: frame(from * 5.0, vec![]).camera, ..on_front.clone() });
        assert_eq!(count(&image, RED), 0, "{from}");
    }
    // They turn with the box.
    let (mut item, mut label) = board("o", LabelPlace::Front);
    item.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array();
    label.item = item;
    let turned = draw(&art(), &frame(Vec3::X * 5.0, vec![(item, label)]));
    assert!(
        ends(&turned, RED).iter().zip([left, right, top, bottom]).all(|(a, b)| a.abs_diff(b) <= 1)
    );
}

#[test]
fn a_name_above_looks_at_the_camera_from_every_side() {
    let one = |from: Vec3| {
        let image = draw(&art(), &frame(from * 5.0, vec![board("o", LabelPlace::Above)]));
        (ends(&image, RED), count(&image, RED))
    };
    let (found, all) = one(Vec3::Z);
    // Its line ends at the top of the box, 50 pixels from the edge of the picture.
    assert!((found[2] + found[3]).abs_diff(2 * 30) <= 2, "{found:?}");
    assert!(all > 100);
    for from in [Vec3::NEG_Z, Vec3::X, Vec3::NEG_X] {
        let (other, count) = one(from);
        assert!(other.iter().zip(found).all(|(a, b)| a.abs_diff(b) <= 1), "{from} {other:?}");
        assert!(count.abs_diff(all) < 20, "{from}");
    }
}

#[test]
fn what_is_in_front_hides_the_letters() {
    let (mut wall, _) = board("", LabelPlace::Front);
    wall.position = [0.5, 0.0, 2.0];
    let mut hidden = frame(Vec3::Z * 5.0, vec![board("o", LabelPlace::Front)]);
    let whole = count(&draw(&art(), &hidden), RED);
    hidden.items.push(wall);
    let half = count(&draw(&art(), &hidden), RED);
    assert!(half.abs_diff(whole / 2) < whole / 10, "{half} of {whole}");

    hidden.labels[0].layer = 1;
    assert_eq!(count(&draw(&art(), &hidden), RED), whole, "in a layer over all");
}

#[test]
fn light_falls_on_the_front_but_not_on_a_name() {
    for (place, reds) in [(LabelPlace::Front, false), (LabelPlace::Above, true)] {
        let mut dark = frame(Vec3::Z * 5.0, vec![board("o", place)]);
        dark.sun.ambient = [0.0; 3];
        assert_eq!(count(&draw(&art(), &dark), RED) > 100, reds, "{place:?}");
    }
}

#[test]
fn the_line_around_a_far_name_is_still_seen() {
    let (item, mut label) = board("+", LabelPlace::Above);
    label.label.size = 0.12;
    label.label.outline = Some([0.0; 3]);
    let image = draw(&art(), &frame(Vec3::Z * 5.0, vec![(item, label)]));
    // Without its least width it would be half a pixel, and nowhere this dark.
    let dark = image.rgba.chunks(4).filter(|it| it[..3].iter().all(|it| *it < 110)).count();
    assert!(dark >= 5, "{dark}");
}

#[test]
fn in_pixel_art_no_pixel_of_a_label_is_half_covered() {
    let pixels = Pixels { width: 100, height: 100, palette: Vec::new() };
    let art = Art { pixels: Some(pixels), ..art() };
    for place in [LabelPlace::Front, LabelPlace::Above] {
        let image = draw(&art, &frame(Vec3::Z * 5.0, vec![board("o+", place)]));
        assert!(count(&image, RED) > 100);
        let whole = [RED, GREEN, BLUE].map(|color| count(&image, color)).iter().sum::<usize>();
        assert_eq!(whole, (SIDE * SIDE) as usize, "{place:?}");
    }
}

/// A mirror that looks at the camera, in a room with a board behind the camera.
fn before_a_mirror(place: LabelPlace) -> (Art, Frame) {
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
    let art = Art { models: [("mirror".to_string(), model)].into(), ..art() };

    let (mut item, mut label) = board("+", place);
    item.position = [0.0, 0.0, 4.0];
    item.rotation = Quat::from_rotation_y(std::f32::consts::PI).to_array();
    label.item = item;
    label.label.size = 0.9;
    let mut frame = frame(Vec3::Z * 2.0, vec![(item, label)]);
    let item = Item { size: [2.0, 2.0, 0.1], rotation: Quat::IDENTITY.to_array(), ..item };
    let item = Item { position: [0.0; 3], color: [1.0; 3], ..item };
    let room = Item { position: [0.0, 0.0, 2.0], size: [10.0; 3], ..item };
    frame.models = vec![PlacedModel {
        model: "mirror".to_string(),
        coat: None,
        animation: None,
        expression: BTreeMap::new(),
        item,
    }];
    frame.rooms = vec![room];
    // In the room only the background lights it.
    frame.background = [1.0; 3];
    (art, frame)
}

#[test]
fn a_mirror_shows_the_letters_of_a_thing_and_follows_them() {
    let reds = |image: &Image| {
        image.rgba.chunks(4).filter(|it| it[0] > 150 && it[1] < 100 && it[2] < 100).count()
    };
    let (art, frame) = before_a_mirror(LabelPlace::Front);
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    assert!(reds(&image) > 50, "{}", reds(&image));
    // What was drawn before does not stay in the reflection.
    let mut other = frame.clone();
    other.labels[0].label.color = [0.0, 1.0, 0.0];
    assert_eq!(reds(&renderer.render(&other, SIDE, SIDE).unwrap()), 0);
    assert!(renderer.render(&frame, SIDE, SIDE).unwrap() == image);
    // A name looks at the camera, and a mirror has no side to turn it to.
    let (art, frame) = before_a_mirror(LabelPlace::Above);
    assert_eq!(reds(&draw(&art, &frame)), 0);
}

#[test]
fn labels_count_for_the_most_letters_of_a_picture() {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art()).unwrap();
    let many = frame(Vec3::Z * 5.0, vec![board(&"o".repeat(20_000), LabelPlace::Front)]);
    assert!(matches!(renderer.render(&many, 10, 10), Err(RenderError::TooManyLetters)));
}
