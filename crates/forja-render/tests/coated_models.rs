//! Models with a material of the game. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod ball;
#[path = "../../forja-assets/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;

use ball::ball;
use common::arm;
use forja_assets::{Alpha, Model, Texture};
use forja_render::{
    Art, Frame, Image, ImageArt, Item, MaterialArt, PlacedModel, Quality, Renderer,
};
use forja_schema::{Camera, Coat, Look, MaterialNumber, ModelAnimation, Projection, Shape, Sun};
use serde_json::json;

const SIDE: u32 = 80;
const FLAT: &str = "var out = plain; out.is_unlit = true;";

fn placed(model: &str, tint: Option<[f32; 3]>, position: [f32; 3]) -> PlacedModel {
    let numbers = tint.map(|it| ("tint".to_string(), MaterialNumber::Three(it)));
    let (shape, rotation) = (Shape::Box, [0.0, 0.0, 0.0, 1.0]);
    PlacedModel {
        model: model.to_string(),
        animation: None,
        expression: BTreeMap::new(),
        coat: Some(Coat { name: "own".to_string(), numbers: numbers.into_iter().collect() }),
        item: Item { id: 1, shape, position, rotation, size: [1.0; 3], color: [1.0; 3] },
    }
}

/// Four metres of the scene, seen from the front, with 20 pixels for each.
fn frame(models: Vec<PlacedModel>) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    Frame { models, tick_seconds: 0.1, ..Frame::new(camera, [0.0; 3]) }
}

fn art(body: &str) -> Art {
    let source = format!("fn surface(at: At, plain: Surface) -> Surface {{\n{body}\n}}\n");
    let numbers = [("tint".to_string(), MaterialNumber::Three([0.0, 1.0, 0.0]))].into();
    let mut glass = ball(24);
    let material = &mut glass.meshes[0].material;
    (material.base_color[3], material.alpha) = (0.5, Alpha::Blend);
    let models =
        [("ball", ball(24)), ("glass", glass), ("arm", Model::from_glb(&arm().finish()).unwrap())];
    Art {
        coated_models: [("ball".to_string(), "own".to_string())].into(),
        models: models.map(|(name, model)| (name.to_string(), model)).into(),
        materials: [(
            "own".to_string(),
            MaterialArt {
                source,
                numbers,
                images: BTreeMap::new(),
                corners: None,
                sees_behind: false,
                reads_grid: false,
                fills: false,
            },
        )]
        .into(),
        ..Art::default()
    }
}

fn draw(body: &str, frame: &Frame) -> Image {
    let art = art(body);
    art.materials["own"].check().unwrap();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, [x, y]: [u32; 2]) -> [u8; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn a_material_that_changes_nothing_leaves_the_model_as_it_is() {
    let animation: ModelAnimation = serde_json::from_value(json!({"name": "Arm|Bend"})).unwrap();
    let sun = Sun { direction: [0.4, 1.0, 0.6], shadows: true, ..Sun::default() };
    for (model, animation) in [("ball", None), ("glass", None), ("arm", Some(animation))] {
        let one = PlacedModel { animation, ..placed(model, None, [0.0; 3]) };
        let plain = PlacedModel { coat: None, ..one.clone() };
        let [with, plain] = [one, plain].map(|one| {
            draw("return plain;", &Frame { sun: sun.clone(), tick: 7, ..frame(vec![one]) })
        });
        assert!(plain.rgba.chunks(4).any(|it| it[0] > 60), "{model} is seen");
        for (a, b) in with.rgba.iter().zip(&plain.rgba) {
            assert!(a.abs_diff(*b) <= 1, "{model}: {a} {b}");
        }
    }
}

#[test]
fn each_model_has_its_own_numbers_beside_models_without_material() {
    let models = vec![
        PlacedModel { coat: None, ..placed("ball", None, [0.0, 1.0, 0.0]) },
        placed("ball", None, [-1.0, 0.0, 0.0]),
        placed("ball", Some([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]),
        placed("arm", Some([1.0, 0.0, 0.0]), [0.0, -1.0, 0.0]),
        placed("glass", Some([1.0, 0.0, 1.0]), [-1.0, 1.0, 0.0]),
        placed("glass", Some([1.0, 1.0, 0.0]), [1.0, 1.0, 0.0]),
    ];
    let body = format!("{FLAT} out.color = at.numbers.tint; return out;");
    let image = draw(&body, &frame(models));
    assert_eq!(pixel(&image, [20, 40]), [0, 255, 0], "that of the material");
    assert_eq!(pixel(&image, [60, 40]), [0, 0, 255]);
    assert_eq!(pixel(&image, [40, 62]), [255, 0, 0], "with bones");
    let grey = pixel(&image, [40, 20]);
    assert!(grey[0] > 0 && grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");
    // Half of each over black.
    let [left, right] = [[20, 20], [60, 20]].map(|at| pixel(&image, at));
    assert!(left[0] > 100 && left[0] < 255 && left[1] == 0 && left[2] == left[0], "{left:?}");
    assert!(right[0] > 100 && right[1] == right[0] && right[2] == 0, "{right:?}");
}

#[test]
fn a_material_joins_its_images_with_those_of_the_model() {
    let mut art = art("var out = plain; out.is_unlit = true;
        out.color = plain.color * image_at(a, soft, at.uv).rgb + numbers_at(c, pixelated, at.uv).rgb;
        return out;");
    let pixel_of = |color: [u8; 3], is_color| ImageArt {
        image: Texture { width: 1, height: 1, rgba: [&color[..], &[255]].concat() },
        is_color,
    };
    let material = art.materials.get_mut("own").unwrap();
    material.images = [("a", [255, 0, 0], true), ("b", [255; 3], false), ("c", [0, 0, 255], false)]
        .map(|(name, color, is_color)| (name.to_string(), pixel_of(color, is_color)))
        .into();
    material.check().unwrap();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    let image = renderer.render(&frame(vec![placed("ball", None, [0.0; 3])]), SIDE, SIDE).unwrap();
    assert_eq!(pixel(&image, [40, 40]), [255, 0, 255]);
}

#[test]
fn a_material_knows_where_it_is_on_a_model_that_turned() {
    let mut one = placed("ball", None, [0.5, 0.5, 0.0]);
    // A quarter around z: its right is up.
    one.item.rotation = [0.0, 0.0, 0.5_f32.sqrt(), 0.5_f32.sqrt()];
    let body = format!("{FLAT} out.color = vec3f(step(0, at.own.x), 0, 1); return out;");
    let image = draw(&body, &frame(vec![one]));
    assert_eq!(pixel(&image, [50, 25]), [255, 0, 255]);
    assert_eq!(pixel(&image, [50, 35]), [0, 0, 255]);
}

#[test]
fn the_holes_of_a_model_leave_light_in_its_shadow_as_they_change() {
    // Until the second 1 the ball is whole.
    let body = "var out = plain; out.opacity = step(at.seconds, 1); return out;";
    let wall = Item {
        position: [0.0, 0.0, -1.0],
        size: [4.0, 4.0, 0.1],
        ..placed("ball", None, [0.0; 3]).item
    };
    let sun = Sun {
        direction: [0.0, 1.0, 1.0],
        color: [1.0; 3],
        ambient: [0.0; 3],
        shadows: true,
        ..Sun::default()
    };
    let mut scene = Frame { sun, items: vec![wall], ..frame(vec![placed("ball", None, [0.0; 3])]) };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art(body)).unwrap();
    // The shadow falls one metre below.
    let [before, after] = [5, 15].map(|tick| {
        scene.tick = tick;
        pixel(&renderer.render(&scene, SIDE, SIDE).unwrap(), [40, 58])[0]
    });
    assert!(before < 40 && after > 100, "{before} {after}");
}

#[test]
fn a_model_with_material_is_drawn_with_everything_that_a_scene_may_turn_on() {
    let look = Look {
        mirrors: true,
        contact_shade: true,
        bounced_light: true,
        ..serde_json::from_str("{}").unwrap()
    };
    let models =
        ["ball", "glass", "arm"].map(|name| PlacedModel { ..placed(name, None, [0.0; 3]) });
    let mut scene = Frame {
        look: Some(look.clone()),
        quality: Quality { steady: true, many_lamps: true, ..Quality::default() },
        ..frame(models.into())
    };
    scene.rooms = vec![Item { size: [4.0; 3], ..scene.models[0].item }];
    let body = "var out = plain; out.metallic = 1; out.roughness = 0.1; return out;";
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { looks: vec![look], ..art(body) }).unwrap();
    for (tick, x) in [(1, 0.0), (2, 0.1)] {
        scene.tick = tick;
        for model in &mut scene.models {
            model.item.position[0] = x;
        }
        renderer.render(&scene, SIDE, SIDE).unwrap();
    }
}
