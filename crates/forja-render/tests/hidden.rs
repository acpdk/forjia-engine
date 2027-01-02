//! Pictures whose triangles are chosen by the graphics card, which have to be the same as the
//! others. Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

mod ball;

use ball::ball;
use forja_assets::{Alpha, Material, Model, Texture, TextureUse, Wrap};
use forja_render::{
    Art, Frame, Image, ImageArt, Item, MaterialArt, PlacedModel, Quality, Renderer,
};
use forja_schema::{Camera, Coat, Look, MaterialCorners, MaterialNumber, Projection, Shape};
use glam::{Quat, Vec3};

const SIDE: u32 = 192;

fn item(id: u64, position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = Quat::from_rotation_y(id as f32).to_array();
    Item { id, shape: Shape::Box, position, rotation, size, color: [0.8, 0.6, 0.4] }
}

fn placed(id: u64, model: &str, position: [f32; 3], side: f32) -> PlacedModel {
    PlacedModel {
        model: model.to_string(),
        coat: None,
        animation: None,
        expression: BTreeMap::new(),
        item: item(id, position, [side; 3]),
    }
}

fn with(side: u32, material: Material, textures: Vec<Texture>) -> Model {
    let mut model = ball(side);
    model.meshes[0].material = material;
    Model { textures: textures.into_iter().map(Arc::new).collect(), ..model }
}

/// Materials of the game: one with images, a number and its own light, one with holes and one that
/// moves its corners with time.
fn materials() -> BTreeMap<String, MaterialArt> {
    let of = |source: &str| MaterialArt {
        source: source.to_string(),
        numbers: [("tint".to_string(), MaterialNumber::Three([0.9, 0.5, 0.2]))].into(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    };
    let image = |other: u8, is_color| {
        let image =
            Texture { width: 2, height: 1, rgba: vec![255, 255, 255, 255, 90, other, 200, 255] };
        ImageArt { image, is_color }
    };
    let painted = MaterialArt {
        images: [("paint", image(20, true)), ("rough", image(250, false))]
            .map(|(name, it)| (name.to_string(), it))
            .into(),
        ..of("fn surface(at: At, plain: Surface) -> Surface {
                var out = plain;
                out.color = image_at(paint, pixelated, at.uv * 8).rgb * at.numbers.tint;
                out.roughness = numbers_at(rough, soft, at.uv * 4).g;
                return out;
            }
            fn light(at: At, facing: f32, clear: f32) -> vec3f {
                return at.numbers.tint * max(facing, 0) * clear;
            }")
    };
    let holed = of("fn surface(at: At, plain: Surface) -> Surface {
            var out = plain;
            out.color = at.numbers.tint;
            out.opacity = step(0.0, sin(at.own.y * 30 + at.seconds));
            return out;
        }");
    let waves = MaterialArt {
        corners: Some(MaterialCorners { cells: 1, reach: 0.4, near_camera: false }),
        ..of("fn corner(at: At) -> vec3f {
                return at.own + vec3f(0.4 * sin(at.seconds * 3 + at.own.y * 4), 0, 0);
            }
            fn surface(at: At, plain: Surface) -> Surface { return plain; }")
    };
    let all = [("painted", painted), ("holed", holed), ("waves", waves)];
    all.map(|(name, it)| (name.to_string(), it)).into()
}

/// A ball of metal with detail to choose from, one with holes that is seen from inside, and one of
/// glass.
fn renderer() -> Renderer {
    let squares = (0..64).map(|at| [255, 255, 255, if (at + at / 8) % 2 == 0 { 255 } else { 0 }]);
    let holes = Texture { width: 8, height: 8, rgba: squares.flatten().collect() };
    let wrap = Wrap::Repeat;
    let texture = TextureUse { index: 0, wrap_u: wrap, wrap_v: wrap, is_pixelated: true };
    let net = Material {
        base_texture: Some(texture),
        alpha: Alpha::Mask(0.5),
        double_sided: true,
        ..Material::default()
    };
    let glass =
        Material { base_color: [0.2, 0.9, 0.4, 0.5], alpha: Alpha::Blend, ..Material::default() };
    let metal = Material { metallic: 0.8, roughness: 0.2, ..Material::default() };
    let models = [
        ("plain", with(160, metal, Vec::new())),
        ("net", with(24, net, vec![holes])),
        ("glass", with(24, glass, Vec::new())),
    ];
    let models = models.map(|(name, model)| (name.to_string(), model)).into();
    let mut renderer = Renderer::new().unwrap();
    let looks = vec![Look { bounced_light: true, ..Look::default() }];
    let materials = materials();
    materials.values().for_each(|it| assert_eq!(it.check(), Ok(())));
    renderer.load(&Art { models, looks, materials, ..Art::default() }).unwrap();
    renderer
}

/// Rows of balls behind some boxes, seen by a camera that goes sideways while one of them moves.
fn frame(step: u16, projection: Projection, look: Look, has_materials: bool) -> Frame {
    let along = f32::from(step) * 0.7;
    let position = [along - 1.0, 1.0, 6.0];
    let camera = Camera { position, target: [along / 2.0, 0.0, 0.0], projection };
    let mut models = vec![placed(100, "plain", [along - 0.5, 1.6, 2.0], 0.8)];
    for index in 0..18_u8 {
        let (column, row) = (f32::from(index % 6), f32::from(index / 6));
        let name = ["plain", "net", "plain", "glass"][usize::from(index % 4)];
        let place = [column * 1.5 - 4.0, 0.0, -row * 2.5];
        models.push(placed(u64::from(index) + 1, name, place, 1.4));
    }
    if has_materials {
        let names = ["painted", "holed", "waves", "painted", "waves"].iter().cycle();
        // Some stay without one.
        for (at, (model, name)) in
            models.iter_mut().zip(names).enumerate().filter(|it| it.0 % 6 > 0)
        {
            let tint = MaterialNumber::Three([at as f32 / 19.0, 0.8, 0.3]);
            let numbers =
                if at % 2 == 0 { [("tint".to_string(), tint)].into() } else { BTreeMap::new() };
            model.coat = Some(Coat { name: name.to_string(), numbers });
        }
    }
    let items = [-2.0, 0.5, 2.5].map(|x| item(0, [x, 0.0, 2.0], [1.0, 2.0, 0.2])).to_vec();
    let tick = u64::from(step) * 4;
    Frame { items, models, tick, look: Some(look), ..Frame::new(camera, [0.1, 0.2, 0.4]) }
}

/// Fails when more than a few pixels, which each graphics card may round, are different. Another step
/// of detail may move a texture by a pixel, so the holes of a net change some of them; a part of a model
/// that is missing changes about a hundred.
fn check(a: &Image, b: &Image, name: &str) {
    let pairs = a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0);
    let is_far = |(a, b): &(&[u8; 4], &[u8; 4])| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 6);
    let far = pairs.filter(is_far).count();
    assert!(far <= 12, "{name}: {far} pixels");
}

/// Draws some pictures that follow each other in both ways, each with its own renderer.
fn compare(projection: Projection, look: Look, name: &str) {
    compare_with(projection, (look, Quality::default()), name, false);
}

fn compare_with(
    projection: Projection,
    (look, quality): (Look, Quality),
    name: &str,
    has_materials: bool,
) {
    let [chosen, plain] = [true, false].map(|skip_hidden| {
        let renderer = renderer();
        let quality = Quality { skip_hidden, ..quality };
        let frame = |step| {
            let frame = frame(step, projection.clone(), look.clone(), has_materials);
            Frame { quality, ..frame }
        };
        let next = |step| renderer.render_next(&frame(step), SIDE, SIDE).unwrap();
        let mut pictures: Vec<_> = (0..4).map(next).collect();
        pictures.push(renderer.render(&frame(1), 97, 61).unwrap());
        pictures
    });
    for (step, (a, b)) in chosen.iter().zip(&plain).enumerate() {
        check(a, b, &format!("{name}, picture {step}"));
    }
    assert!(plain[0] != plain[3], "something has to move");
}

#[test]
fn the_picture_is_the_same_when_the_graphics_card_leaves_out_what_is_hidden() {
    let perspective = Projection::Perspective { fov_degrees: 50.0 };
    let bare = Look { contact_shade: false, ..Look::default() };
    compare(perspective.clone(), bare.clone(), "perspective");
    compare(Projection::Orthographic { height: 5.0 }, bare, "orthographic");
    compare(perspective.clone(), Look::default(), "with contact shade");
    compare(perspective.clone(), Look { mirrors: true, ..Look::default() }, "with mirrors");
    compare(perspective, Look { bounced_light: true, ..Look::default() }, "with bounced light");
}

#[test]
fn a_steady_picture_is_the_same_when_the_graphics_card_leaves_out_what_is_hidden() {
    let quality = Quality { steady: true, resolution: 0.7, ..Quality::default() };
    let perspective = Projection::Perspective { fov_degrees: 50.0 };
    compare_with(perspective, (Look::default(), quality), "steady", false);
}

#[test]
fn a_clean_picture_is_the_same_when_the_graphics_card_leaves_out_what_is_hidden() {
    let perspective = Projection::Perspective { fov_degrees: 50.0 };
    let clean = Quality { clean: true, ..Quality::default() };
    compare_with(perspective.clone(), (Look::default(), clean), "clean", false);
    let few = Quality { resolution: 0.7, ..clean };
    let mirrors = Look { mirrors: true, ..Look::default() };
    compare_with(perspective, (mirrors, few), "clean materials", true);
}

#[test]
fn materials_of_the_game_are_the_same_when_the_graphics_card_leaves_out_what_is_hidden() {
    let perspective = Projection::Perspective { fov_degrees: 50.0 };
    let bare = Look { contact_shade: false, ..Look::default() };
    compare_with(perspective.clone(), (bare, Quality::default()), "materials", true);
    let full = Look { mirrors: true, bounced_light: true, ..Look::default() };
    compare_with(perspective.clone(), (full, Quality::default()), "materials with all", true);
    let steady = Quality { steady: true, resolution: 0.7, ..Quality::default() };
    compare_with(perspective, (Look::default(), steady), "steady materials", true);
}

#[test]
fn a_camera_inside_a_model_sees_it_whole() {
    let renderer = renderer();
    let draw = |skip_hidden| {
        let look = Look { contact_shade: false, ..Look::default() };
        let projection = Projection::Perspective { fov_degrees: 90.0 };
        let camera = Camera { position: [0.0; 3], target: Vec3::NEG_Z.into(), projection };
        let models = vec![placed(1, "net", [0.0; 3], 4.0), placed(2, "plain", [0.0; 3], 6.0)];
        let frame = Frame {
            models,
            look: Some(look),
            quality: Quality { skip_hidden, ..Quality::default() },
            ..Frame::new(camera, [0.0; 3])
        };
        [0, 1].map(|_| renderer.render_next(&frame, SIDE, SIDE).unwrap())
    };
    let [chosen, plain] = [true, false].map(draw);
    (0..2).for_each(|at| check(&chosen[at], &plain[at], "inside"));
    let first = &plain[0].rgba[..4];
    assert!(plain[0].rgba.chunks(4).any(|it| it != first), "it sees the net");
}
