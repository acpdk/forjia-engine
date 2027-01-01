//! Models with bones on a picture. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

#[path = "../../forja-assets/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;

use common::{Glb, arm, face};
use forja_assets::Model;
use forja_render::{Art, Frame, Image, Item, MaterialArt, PlacedModel, RenderError, Renderer};
use forja_schema::{Camera, Coat, ModelAnimation, Projection, Shape};
use serde_json::json;

const SIDE: u32 = 100;
const WHITE: [u8; 3] = [255; 3];
const BLUE: [u8; 3] = [0, 0, 255];

fn placed(model: &str, animation: Option<ModelAnimation>) -> PlacedModel {
    let item = Item {
        id: 0,
        shape: Shape::Box,
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: [2.0; 3],
        color: [1.0; 3],
    };
    PlacedModel {
        model: model.to_string(),
        coat: None,
        animation,
        expression: BTreeMap::new(),
        item,
    }
}

fn renderer(models: &[(&str, &Glb)]) -> Renderer {
    let mut renderer = Renderer::new().unwrap();
    let load =
        |(name, glb): &(&str, &Glb)| (name.to_string(), Model::from_glb(&glb.finish()).unwrap());
    let models = models.iter().map(load).collect();
    renderer.load(&Art { models, ..Art::default() }).unwrap();
    renderer
}

/// 25 pixels a metre, 10 ticks a second.
fn frame(models: Vec<PlacedModel>, tick: u64) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let mut frame = Frame::new(camera, [0.0, 0.0, 1.0]);
    (frame.models, frame.tick, frame.tick_seconds) = (models, tick, 0.1);
    frame
}

fn draw(renderer: &Renderer, models: Vec<PlacedModel>, tick: u64) -> Result<Image, RenderError> {
    renderer.render(&frame(models, tick), SIDE, SIDE)
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn a_model_is_drawn_in_the_pose_of_its_animation() {
    let renderer = renderer(&[("arm", &arm())]);
    // At rest its top is above the centre; bent, it is on the left.
    let (top, left) = ((50, 30), (30, 50));
    let look = |animation: Option<ModelAnimation>, tick| {
        let image = draw(&renderer, vec![placed("arm", animation)], tick).unwrap();
        [top, left].map(|(x, y)| pixel(&image, x, y))
    };
    let bend = || ModelAnimation { once: true, ..ModelAnimation::new("arm_bend", 20) };
    assert_eq!(look(None, 0), [WHITE, BLUE]);
    assert_eq!(look(Some(bend()), 10), [WHITE, BLUE], "before it starts");
    assert_eq!(look(Some(bend()), 30), [BLUE, WHITE]);
    assert_eq!(look(Some(bend()), 99), [BLUE, WHITE], "it stays at its end");
    assert_eq!(look(Some(ModelAnimation::new("none", 0)), 30), [WHITE, BLUE]);
    // Half way of a slow change it is still nearly at rest.
    let mut changed = ModelAnimation { fade: 1_000, ..ModelAnimation::new("none", 0) };
    changed.play_once("arm_bend", 20);
    assert_eq!(look(Some(changed), 30), [WHITE, BLUE]);
}

#[test]
fn each_entity_has_its_own_pose_beside_models_without_bones() {
    let mut still = arm();
    still.document["nodes"][0].as_object_mut().unwrap().remove("skin");
    still.document["animations"] = json!([]);
    let renderer = renderer(&[("a", &arm()), ("b", &still), ("c", &arm())]);
    let bend = ModelAnimation { once: true, ..ModelAnimation::new("arm_bend", 0) };
    let mut models = vec![
        placed("a", Some(bend.clone())),
        placed("a", None),
        placed("b", None),
        placed("c", Some(bend)),
    ];
    for (model, [x, y]) in models.iter_mut().zip([[-1., 1.], [1., 1.], [-1., -1.], [1., -1.]]) {
        (model.item.position, model.item.size) = ([x, y, 0.0], [1.0; 3]);
    }
    let image = draw(&renderer, models, 50).unwrap();
    for ((x, y), is_bent) in
        [((25, 25), true), ((75, 25), false), ((25, 75), false), ((75, 75), true)]
    {
        let found = [pixel(&image, x, y - 10), pixel(&image, x - 10, y)];
        assert_eq!(found, if is_bent { [BLUE, WHITE] } else { [WHITE, BLUE] }, "{x} {y}");
    }
}

#[test]
fn a_model_that_moves_has_the_height_of_its_entity_whatever_its_width() {
    let renderer = renderer(&[("arm", &arm())]);
    let mut narrow = placed("arm", None);
    narrow.item.size = [0.1, 1.0, 0.1];
    let image = draw(&renderer, vec![narrow], 0).unwrap();
    let is_white = |x, y| pixel(&image, x, y) == WHITE;
    assert!(is_white(50, 39) && is_white(50, 60) && is_white(45, 50));
    assert!(!is_white(50, 35) && !is_white(50, 64) && !is_white(42, 50));
}

#[test]
fn the_light_of_a_model_that_moves_is_the_one_of_a_model_that_does_not() {
    for scale in [[-2.0, 1.0, 0.5], [0.5, 1.0, 3.0]] {
        let mut still = arm();
        let normals = still.floats("VEC3", &[0.6, 0.0, 0.8].repeat(12));
        still.document["materials"] = json!([{"doubleSided": true}]);
        let primitive = &mut still.document["meshes"][0]["primitives"][0];
        primitive["attributes"] = json!({"POSITION": 0, "NORMAL": normals});
        let turn = [0.0, 0.3826834, 0.0, 0.9238795];
        still.document["nodes"] = json!([{"mesh": 0, "scale": scale, "rotation": turn}, {}, {}]);
        still.document["skins"] = json!([]);
        still.document["animations"] = json!([]);
        let mut moving = Glb { document: still.document.clone(), data: still.data.clone() };
        let output = moving.floats("VEC3", &[scale, scale].concat());
        moving.document["animations"] = json!([{"name": "same",
            "samplers": [{"input": 5, "output": output}],
            "channels": [{"sampler": 0, "target": {"node": 0, "path": "scale"}}]}]);
        let renderer = renderer(&[("still", &still), ("moving", &moving)]);
        let look = |model| {
            let mut place = placed(model, Some(ModelAnimation::new("same", 0)));
            place.item.size = [9.0, 2.0, 9.0];
            draw(&renderer, vec![place], 5).unwrap()
        };
        let (still, moving) = (look("still"), look("moving"));
        assert_ne!(pixel(&still, 50, 50), BLUE);
        let largest = still.rgba.iter().zip(&moving.rgba).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(largest.unwrap() <= 1, "{scale:?}: {largest:?}");
    }
}

#[test]
fn the_shadow_has_the_pose_of_the_model() {
    let renderer = renderer(&[("arm", &arm())]);
    // A wall one metre behind, where the shadow falls one metre to the left.
    let look = |animation| {
        let mut arm = placed("arm", animation);
        arm.item.size = [1.0; 3];
        let wall = Item { position: [0.0, 0.0, -1.5], size: [8.0, 8.0, 1.0], ..arm.item };
        let mut frame = frame(vec![arm], 50);
        frame.items = vec![wall];
        frame.sun.direction = [1.0, 0.0, 1.0];
        frame.sun.shadows = true;
        let image = renderer.render(&frame, SIDE, SIDE).unwrap();
        let light = pixel(&image, 90, 50)[0];
        [(25, 40), (14, 50)].map(|(x, y)| pixel(&image, x, y)[0] < light - 30)
    };
    assert_eq!(look(None), [true, false]);
    let bend = ModelAnimation { once: true, ..ModelAnimation::new("arm_bend", 0) };
    assert_eq!(look(Some(bend)), [false, true]);
}

/// The face of the tests with `weight` of the shape that takes it a metre up.
fn raised(weight: f32) -> PlacedModel {
    PlacedModel { expression: [("shape_2".to_string(), weight)].into(), ..placed("face", None) }
}

#[test]
fn a_model_and_its_shadow_have_the_shape_of_its_expression() {
    let renderer = renderer(&[("face", &face())]);
    // The sheet goes from the row 25 to the 75, and up to 25 rows higher.
    let look = |face: PlacedModel| {
        let image = draw(&renderer, vec![face], 0).unwrap();
        [10, 20, 60, 70].map(|y| pixel(&image, 50, y) == WHITE)
    };
    assert_eq!(look(raised(0.0)), [false, false, true, true]);
    assert_eq!(look(raised(1.0)), [true, true, false, false]);
    let mut talks = raised(0.0);
    talks.animation = Some(ModelAnimation::new("arm_talk", 0));
    assert_eq!(look(talks.clone()), [false, false, true, true], "the expression wins");
    talks.expression.clear();
    assert_eq!(look(talks), [false, true, true, false], "half of it at the start");

    // A wall one metre behind, where the shadow falls one metre to the left.
    let shadow = |weight| {
        let face = raised(weight);
        let wall = Item { position: [0.0, 0.0, -1.5], size: [8.0, 8.0, 1.0], ..face.item };
        let mut frame = frame(vec![face], 0);
        frame.items = vec![wall];
        frame.sun.direction = [1.0, 0.0, 1.0];
        frame.sun.shadows = true;
        let image = renderer.render(&frame, SIDE, SIDE).unwrap();
        let light = pixel(&image, 90, 50)[0];
        [10, 60].map(|y| pixel(&image, 25, y)[0] < light - 30)
    };
    assert_eq!(shadow(0.0), [false, true]);
    assert_eq!(shadow(1.0), [true, false]);
}

#[test]
fn a_shape_is_added_before_the_bones_move_its_corners() {
    let renderer = renderer(&[("face", &face())]);
    // Bent, the top of the sheet is at the left, and what goes up in it goes to the left.
    let look = |weight| {
        let bend = ModelAnimation { once: true, ..ModelAnimation::new("arm_bend", 0) };
        let mut face = raised(weight);
        face.animation = Some(bend);
        face.item.size = [1.0; 3];
        let image = draw(&renderer, vec![face], 50).unwrap();
        [38, 25].map(|x| pixel(&image, x, 50) == WHITE)
    };
    assert_eq!(look(0.0), [true, false]);
    assert!(look(1.0)[1]);
}

#[test]
fn a_model_is_seen_where_its_expression_takes_it() {
    let mut glb = face();
    let far = glb.floats("VEC3", &[-7.0, 0.0, 0.0].repeat(12));
    glb.document["meshes"][0]["primitives"][0]["targets"] =
        json!([{"POSITION": far}, {"POSITION": far}]);
    glb.document["animations"] = json!([]);
    let mut still = Glb { document: glb.document.clone(), data: glb.data.clone() };
    still.document["skins"] = json!([]);
    still.document["nodes"] = json!([{"mesh": 0}, {}, {}]);
    let renderer = renderer(&[("bones", &glb), ("still", &still)]);
    let look = |model: &str, weight, x: f32| {
        let mut face = PlacedModel { model: model.to_string(), ..raised(weight) };
        face.item.position[0] = x;
        pixel(&draw(&renderer, vec![face], 0).unwrap(), 50, 50)
    };
    for model in ["bones", "still"] {
        assert_eq!([look(model, 0.0, 0.0), look(model, 0.0, 7.0)], [WHITE, BLUE], "{model}");
        assert_eq!([look(model, 1.0, 0.0), look(model, 1.0, 7.0)], [BLUE, WHITE], "{model}");
    }
}

#[test]
fn a_picture_with_too_many_bones_is_refused() {
    let mut glb = arm();
    glb.document["skins"] = json!([{"joints": vec![1; 1_000]}]);
    let renderer = renderer(&[("arm", &glb)]);
    let crowd = |count| draw(&renderer, vec![placed("arm", None); count], 0);
    assert!(crowd(10).is_ok());
    assert!(matches!(crowd(1_000), Err(RenderError::TooMuch)));
}

#[test]
fn a_model_is_seen_where_its_animation_takes_it() {
    let mut glb = arm();
    glb.document["skins"] = json!([]);
    glb.document["nodes"] = json!([{"mesh": 0}, {}, {}]);
    let output = glb.floats("VEC3", &[-7.0, 0.0, 0.0].repeat(2));
    glb.document["animations"] = json!([{"name": "away",
        "samplers": [{"input": 5, "output": output}],
        "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}]}]);
    let renderer = renderer(&[("arm", &glb)]);
    let look = |x: f32, animation| {
        let mut arm = placed("arm", animation);
        arm.item.position[0] = x;
        pixel(&draw(&renderer, vec![arm], 5).unwrap(), 50, 50)
    };
    // The picture shows two metres to each side.
    let away = || Some(ModelAnimation::new("away", 0));
    assert_eq!([look(0.0, None), look(7.0, None)], [WHITE, BLUE]);
    assert_eq!([look(0.0, away()), look(7.0, away())], [BLUE, WHITE]);
}

#[test]
fn a_material_knows_which_way_a_shape_presses_the_surface() {
    let mut glb = face();
    // The other shape makes the sheet, of a metre and centred, a quarter narrower.
    let narrower =
        [0.125, -0.125, -0.125, 0.125, -0.125, 0.125, 0.125, -0.125, -0.125, 0.125, -0.125, 0.125];
    let narrower = glb.floats("VEC3", narrower.map(|x| [x, 0.0, 0.0]).as_flattened());
    glb.document["meshes"][0]["primitives"][0]["targets"][1] = json!({ "POSITION": narrower });
    let source = "fn surface(at: At, plain: Surface) -> Surface {
        var out = plain;
        out.is_unlit = true;
        out.color = vec3f(at.pressed, abs(at.pressed_along.x), at.rest.y / 2);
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
    let mut renderer = Renderer::new().unwrap();
    let models = [("face".to_string(), Model::from_glb(&glb.finish()).unwrap())].into();
    let materials = [("own".to_string(), own)].into();
    renderer.load(&Art { models, materials, ..Art::default() }).unwrap();
    let look = |weight| {
        let coat = Some(Coat { name: "own".to_string(), numbers: BTreeMap::new() });
        let face = PlacedModel { coat, ..raised(weight) };
        pixel(&draw(&renderer, vec![face], 0).unwrap(), 50, 50)
    };
    // The middle of the sheet is a metre up.
    let near = |found: [u8; 3], expected: [u8; 3]| {
        assert!(found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 4), "{found:?}");
    };
    near(look(0.0), [0, 0, 188]);
    near(look(1.0), [137, 255, 188]);
    near(look(0.5), [99, 255, 188]);
}
