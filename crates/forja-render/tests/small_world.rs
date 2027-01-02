//! What the light copy of the scene shows in a mirror. Needs a graphics driver; on a computer without a
//! graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::{Mesh, Model, Texture, TextureUse, Vertex, Wrap};
use forja_render::*;
use forja_schema::*;
use glam::{Quat, Vec2, Vec3};
use serde_json::{from_value, json};
use std::{collections::BTreeMap, f32::consts::FRAC_PI_2, sync::Arc};

const EYE: Vec3 = Vec3::new(0.3, 1.6, 4.0);
/// Where the ray that the middle of the mirror reflects goes, behind the camera.
const BEHIND: Vec3 = Vec3::new(-0.6, -3.2, 8.0);

fn grid(side: usize, material: forja_assets::Material, height: impl Fn(f32, f32) -> f32) -> Model {
    let (s, e) = (side as f32, 0.5 / side as f32);
    let corner = |i: usize| {
        let (u, v) = ((i % (side + 1)) as f32 / s, (i / (side + 1)) as f32 / s);
        let slope = [height(u - e, v) - height(u + e, v), height(u, v - e) - height(u, v + e)];
        let normal = Vec3::new(slope[0], 2.0 * e, slope[1]).normalize();
        let position = Vec3::new(u, height(u, v), v);
        Vertex {
            position,
            normal,
            uv: [u, v],
            color: [u16::MAX; 4],
            bones: [0; 4],
            weights: [u16::MAX, 0, 0, 0],
        }
    };
    let vertices: Vec<Vertex> = (0..(side + 1) * (side + 1)).map(corner).collect();
    let row = side as u32 + 1;
    let squares = (0..row * row).filter(|i| i % row < row - 1 && i / row < row - 1);
    let indices = squares.flat_map(|a| [a, a + row, a + 1, a + 1, a + row, a + row + 1]).collect();
    let low = vertices.iter().map(|it| it.position).fold(Vec3::INFINITY, Vec3::min);
    let high = vertices.iter().map(|it| it.position).fold(Vec3::NEG_INFINITY, Vec3::max);
    let mesh = Mesh { vertices, indices, material, shifts: vec![] };
    Model { meshes: vec![mesh], textures: vec![], rig: None, bounds: [low, high], ignored: vec![] }
}
fn metal(double_sided: bool) -> forja_assets::Material {
    forja_assets::Material { metallic: 1.0, roughness: 0.0, double_sided, ..Default::default() }
}
fn matt(color: [f32; 3]) -> forja_assets::Material {
    let [r, g, b] = color;
    forja_assets::Material {
        metallic: 0.0,
        roughness: 1.0,
        double_sided: true,
        base_color: [r, g, b, 1.0],
        ..Default::default()
    }
}
fn renderer(more: Vec<(&str, Model)>, sheets: BTreeMap<String, SheetArt>) -> Renderer {
    let flat = |material| grid(1, material, |_, _| 0.0);
    let own = [("mirror", flat(metal(false))), ("red", flat(matt([0.8, 0.0, 0.0])))];
    let models = own.into_iter().chain(more).map(|(name, it)| (name.to_string(), it)).collect();
    let mut renderer = Renderer::new().unwrap();
    let looks = vec![Look { mirrors: true, ..Look::default() }];
    renderer.load(&Art { models, sheets, looks, ..Art::default() }).unwrap();
    renderer
}
fn item(at: Vec3, size: f32, color: [f32; 3]) -> Item {
    Item {
        id: 0,
        shape: Shape::Box,
        position: at.into(),
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: [size; 3],
        color,
    }
}
fn model(name: &str, item: Item) -> PlacedModel {
    PlacedModel {
        model: name.into(),
        coat: None,
        animation: None,
        expression: BTreeMap::new(),
        item,
    }
}
fn standing(at: Vec3, size: f32) -> Item {
    Item { rotation: Quat::from_rotation_x(FRAC_PI_2).to_array(), ..item(at, size, [1.0; 3]) }
}
/// A mirror that stands before the camera, under an even grey light.
fn mirror() -> Frame {
    let camera = Camera {
        position: EYE.into(),
        target: [0.0; 3],
        projection: Projection::Perspective { fov_degrees: 50.0 },
    };
    let look = Look {
        mirrors: true,
        colors: Some(Colors::Vivid),
        contact_shade: false,
        smooth_edges: false,
        ..Look::default()
    };
    Frame {
        models: vec![model("mirror", standing(Vec3::ZERO, 6.0))],
        sun: Sun { color: [0.0; 3], ambient: [0.5; 3], ..Sun::default() },
        look: Some(look),
        ..Frame::new(camera, [0.5; 3])
    }
}
fn draw(renderer: &Renderer, frame: &Frame) -> Image {
    renderer.render(frame, 200, 200).unwrap()
}
fn middle(renderer: &Renderer, frame: &Frame) -> [u8; 3] {
    draw(renderer, frame).rgba[(100 * 200 + 100) * 4..][..3].try_into().unwrap()
}
fn is_near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 25)
}
fn reds(image: &Image) -> usize {
    image.rgba.chunks(4).filter(|it| it[0] > 60 && it[1] < 40).count()
}

#[test]
fn a_model_of_size_0_breaks_no_reflection() {
    let (r, empty) = (renderer(vec![], BTreeMap::new()), mirror());
    let mut frame = mirror();
    frame.models.push(model("red", item(BEHIND, 0.0, [1.0; 3])));
    let [with, without] = [&frame, &empty].map(|it| middle(&r, it));
    assert!(is_near(with, without), "with {with:?} without {without:?}");
}
#[test]
fn a_mirror_of_a_bright_scene_is_as_bright_as_it() {
    let r = renderer(vec![], BTreeMap::new());
    let look = |mirrors| {
        let mut frame = mirror();
        frame.sun.ambient = [40.0; 3];
        frame.look = frame.look.map(|it| Look { mirrors, exposure: 0.0125, ..it });
        middle(&r, &frame)
    };
    let [with, without] = [true, false].map(look);
    assert!(is_near(with, without), "with {with:?} without {without:?}");
}
#[test]
fn a_mirror_seen_in_a_mirror_seen_in_a_mirror_is_not_black() {
    let r = renderer(vec![], BTreeMap::new());
    let mut frame = mirror();
    let turn = Quat::from_rotation_x(-FRAC_PI_2).to_array();
    frame
        .models
        .push(model("mirror", Item { rotation: turn, ..item(Vec3::Z * 5.0, 20.0, [1.0; 3]) }));
    frame.camera.position = [0.3, 0.2, 4.0];
    let found = middle(&r, &frame);
    assert!(found[0] > 60, "{found:?}");
}
#[test]
fn a_sprite_that_the_picture_shows_is_reflected() {
    let still = Animation { cells: vec![0], ticks: 10, once: false };
    let sheet = Sheet {
        image: "a.png".into(),
        relief: None,
        smooth: false,
        lit: false,
        thick: false,
        volume: 0.0,
        cell: [2, 2],
        animations: [("still".to_string(), still)].into(),
    };
    let sheet = SheetArt {
        sheet,
        image: Texture { width: 2, height: 2, rgba: [200, 0, 0, 255].repeat(4) },
        relief: None,
    };
    let r = renderer(vec![], [("a".to_string(), sheet)].into());
    let mut frame = mirror();
    // A floor instead of a wall, and the sprite over it.
    frame.models[0].item = item(Vec3::ZERO, 6.0, [1.0; 3]);
    let sprite = Sprite { sheet: "a".into(), animation: "still".into(), start: 0, flipped: false };
    let place = item(Vec3::new(0.0, 1.0, -0.5), 1.0, [1.0; 3]);
    frame.sprites =
        vec![PlacedSprite { sprite, item: place, paint: Paint::default(), blocks_light: false }];
    let with = reds(&draw(&r, &frame));
    frame.models.clear();
    let alone = reds(&draw(&r, &frame));
    assert!(with > alone + 300, "{with} red pixels with the floor, {alone} without");
}
#[test]
fn the_fourth_head_of_hair_is_reflected() {
    let r = renderer(vec![], BTreeMap::new());
    let hair: Hair = from_value(json!({"length": 0.3, "strands": 1000, "stiffness": 1.0})).unwrap();
    let head = |at: Vec3| {
        let lock = |root: &[f32; 3]| {
            (0..12)
                .map(|it| (at + Vec3::from(*root) * (1.0 + it as f32 * 0.027)).to_array())
                .collect::<Vec<_>>()
        };
        PlacedHair {
            points: hair.roots().iter().flat_map(lock).collect(),
            hair: hair.clone(),
            item: item(at, 2.0, [0.8, 0.0, 0.0]),
            row: 12,
            on: None,
        }
    };
    let seen = [0, 1, 2, 3].map(|others| {
        let others = (0..others).map(|it| head(Vec3::new(it as f32 * 3.0, 60.0, 0.0)));
        reds(&draw(&r, &Frame { hairs: others.chain([head(BEHIND * 0.8)]).collect(), ..mirror() }))
    });
    assert!(seen.iter().all(|it| *it > 300), "{seen:?}");
}
#[test]
fn a_tree_beside_much_grass_is_reflected() {
    let r = renderer(vec![], BTreeMap::new());
    let seen = [4_000, 4_096].map(|blades| {
        let blade =
            |it: i32| [(it % 64) as f32 * 0.5 - 16.0, -30.0, (it / 64) as f32 * 0.5, 0.0, 1.0];
        let grass = PlacedGroup {
            model: model("mirror", Item { id: 1, ..item(Vec3::ZERO, 0.1, [1.0; 3]) }),
            copies: (0..blades).map(blade).collect::<Vec<_>>().into(),
        };
        let tree = PlacedGroup {
            model: model("red", standing(BEHIND, 3.0)),
            copies: vec![[0.0, -1.5, 0.0, 0.0, 1.0]].into(),
        };
        middle(&r, &Frame { groups: vec![grass, tree], ..mirror() })
    });
    assert!(is_near(seen[0], seen[1]), "{seen:?}");
}
#[test]
fn the_fog_of_a_reflection_has_its_colour() {
    let r = renderer(vec![], BTreeMap::new());
    let look = |is_mirrored: bool| {
        let mut frame = mirror();
        frame.fog =
            Some(from_value(json!({"color": [0.6, 0.6, 0.6], "visibility": 60.0})).unwrap());
        frame.sky = Some(from_value(json!({"top": [0.05, 0.05, 0.05], "horizon": [0.05, 0.05, 0.05], "ground": [0.05, 0.05, 0.05]})).unwrap());
        if !is_mirrored {
            frame.models.clear();
        }
        let toward = if is_mirrored { BEHIND } else { -EYE };
        frame.items = vec![item(toward.normalize() * 300.0, 200.0, [0.8, 0.0, 0.0])];
        middle(&r, &frame)
    };
    let [mirrored, straight] = [true, false].map(look);
    assert!(is_near(mirrored, straight), "mirrored {mirrored:?} straight {straight:?}");
}
#[test]
fn metal_with_two_sides_reflects_as_metal_with_one() {
    let wave = |u: f32, v: f32| 0.012 * Vec2::from_angle(u * 40.0).y * Vec2::from_angle(v * 40.0).y;
    let r = renderer(
        vec![("one", grid(200, metal(false), wave)), ("two", grid(200, metal(true), wave))],
        BTreeMap::new(),
    );
    let [one, two] = ["one", "two"].map(|name| {
        let mut frame = mirror();
        frame.models = vec![model(name, item(Vec3::ZERO, 6.0, [0.9, 0.5, 0.1]))];
        draw(&r, &frame)
    });
    let pairs = one.rgba.chunks(4).zip(two.rgba.chunks(4));
    let others = pairs.filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 20)).count();
    assert!(others < 400, "{others} pixels of 40000 are different");
}
#[test]
fn a_mirror_shows_the_side_of_a_thin_thing_that_looks_at_it() {
    let r = renderer(vec![], BTreeMap::new());
    let mut frame = mirror();
    (frame.camera.position, frame.models[0].item) =
        ([0.0, 0.0, 6.0], standing(Vec3::Z * -2.0, 12.0));
    let card = |z: f32, color| Item {
        size: [1.0, 1.0, 0.005],
        ..item(Vec3::new(1.3, 0.0, z), 1.0, color)
    };
    frame.items = vec![card(0.0, [0.8, 0.0, 0.0]), card(-0.005, [0.0, 0.8, 0.0])];
    let image = draw(&r, &frame);
    let greens = image.rgba.chunks(4).filter(|it| it[1] > 60 && it[0] < 40).count();
    assert!(greens > 100, "{greens} green pixels, {} red", reds(&image));
}
#[test]
fn textures_that_stop_at_their_edge_and_shine_are_reflected_as_they_are() {
    let used = |wrap| Some(TextureUse { index: 0, wrap_u: wrap, wrap_v: wrap, is_pixelated: true });
    let mut stops = grid(1, matt([1.0; 3]), |_, _| 0.0);
    stops.meshes[0].material.base_texture = used(Wrap::Clamp);
    stops.meshes[0].vertices.iter_mut().for_each(|it| it.uv = [1.05 + 0.3 * it.uv[0], 0.5]);
    stops.textures =
        vec![Arc::new(Texture { width: 2, height: 1, rgba: vec![0, 0, 255, 255, 200, 0, 0, 255] })];
    let mut shines = grid(1, matt([0.0; 3]), |_, _| 0.0);
    shines.meshes[0].material.emissive = [1.0; 3];
    shines.meshes[0].material.emissive_texture = used(Wrap::Repeat);
    let pixel =
        |it: usize| if (it / 64 + it % 64).is_multiple_of(4) { [255; 4] } else { [0, 0, 0, 255] };
    shines.textures = vec![Arc::new(Texture {
        width: 64,
        height: 64,
        rgba: (0..4096).flat_map(pixel).collect(),
    })];
    let r = renderer(vec![("stops", stops), ("shines", shines)], BTreeMap::new());
    let found = ["stops", "shines"].map(|name| {
        let mut frame = mirror();
        if name == "shines" {
            frame.sun.ambient = [0.0; 3];
        }
        frame.models.push(model(name, standing(BEHIND, 3.0)));
        middle(&r, &frame)
    });
    // A quarter of the light is 137.
    assert!(found[0][0] > 100 && found[1][0] > 110, "{found:?}");
}
#[test]
fn a_small_file_is_reflected() {
    let seen = [1.0, 1e-3, 1e-4].map(|scale| {
        let mut small = grid(30, matt([0.8, 0.0, 0.0]), |_, _| 0.0);
        small.meshes[0].vertices.iter_mut().for_each(|it| it.position *= scale);
        small.bounds = small.bounds.map(|it| it * scale);
        let mut frame = mirror();
        frame.models.push(model("small", standing(BEHIND, 3.0)));
        middle(&renderer(vec![("small", small)], BTreeMap::new()), &frame)
    });
    assert!(seen.iter().all(|it| it[1] < 40), "{seen:?}");
}

#[test]
fn a_box_that_starts_to_move_is_reflected_where_it_is() {
    let r = renderer(vec![], BTreeMap::new());
    let look = |at: Vec3| {
        let far = item(Vec3::X * 50.0, 1.0, [1.0; 3]);
        let moving = item(at, 3.0, [0.8, 0.0, 0.0]);
        middle(&r, &Frame { items: vec![far, moving], ..mirror() })
    };
    let away = Vec3::Y * 90.0;
    let seen = [away, away, BEHIND, away, BEHIND, BEHIND].map(look);
    let is_red = seen.map(|it| it[1] < 40);
    assert_eq!(is_red, [false, false, true, false, true, true], "{seen:?}");
}
