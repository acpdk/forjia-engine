//! The other shapes of a model, such as a smile, whole and damaged.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;

use common::{Dice, Glb, absurd, face, pointers};
use forja_assets::{Layer, Model};
use glam::Vec3;
use serde_json::json;

const PRIMITIVE: &str = "/meshes/0/primitives/0";

fn load(glb: &Glb) -> Result<Model, String> {
    Model::from_glb(&glb.finish()).map_err(|error| error.message)
}

fn talk(seconds: f64) -> Layer<'static> {
    Layer { animation: "arm_talk", seconds, repeats: false, weight: 1.0 }
}

fn expression(shapes: &[(&str, f32)]) -> BTreeMap<String, f32> {
    shapes.iter().map(|(name, weight)| ((*name).to_string(), *weight)).collect()
}

#[test]
fn a_shape_moves_only_its_corners() {
    let model = load(&face()).unwrap();
    assert_eq!(model.ignored, [""; 0]);
    let rig = model.rig.as_ref().unwrap();
    assert_eq!(rig.shapes().into_iter().collect::<Vec<_>>(), ["mouth_open", "shape_2"]);
    let mesh = &model.meshes[0];
    assert_eq!(mesh.shifts.len(), 2 + 12, "nothing is kept of a corner that stays");
    let moves = |weights: &[f32]| -> Vec<Vec3> {
        let shaped = mesh.shaped(weights);
        shaped.iter().zip(&mesh.vertices).map(|(a, b)| a.position - b.position).collect()
    };
    let both = moves(&[0.5, 1.0]);
    for (corner, moved) in both.iter().enumerate() {
        let across = if [0, 3].contains(&corner) { -0.5 } else { 0.0 };
        assert_eq!(*moved, Vec3::new(across, 1.0, 0.0), "{corner}");
    }
    assert!(moves(&[0.0, 0.0]).iter().all(|moved| *moved == Vec3::ZERO));
}

#[test]
fn a_shape_turns_the_light_with_its_surface() {
    let mut glb = face();
    let lean = glb.floats("VEC3", &[0.0, 0.0, 1.0].repeat(12));
    let turned = glb.floats("VEC3", &[1.0, 0.0, -1.0].repeat(12));
    let node = json!({"mesh": 0, "scale": [2, 2, 2]});
    glb.document["nodes"] = json!([node]);
    glb.document["scenes"] = json!([{"nodes": [0]}]);
    glb.document["animations"] = json!([]);
    glb.document["skins"] = json!([]);
    let primitive = glb.document.pointer_mut(PRIMITIVE).unwrap();
    primitive["targets"] = json!([{"POSITION": lean, "NORMAL": turned}]);
    let model = load(&glb).unwrap();
    let vertex = model.meshes[0].shaped(&[1.0])[0];
    assert!(vertex.normal.distance(Vec3::X) < 1e-4, "{vertex:?}");
    assert_eq!(vertex.position.z, 2.0, "it is as large as its part");

    // Without normals each triangle looks where its corners say. Lifting one tilts it.
    let lift = glb.sparse("VEC3", 12, &[2], &[0.0, 0.0, 1.0]);
    let primitive = glb.document.pointer_mut(PRIMITIVE).unwrap();
    primitive["attributes"].as_object_mut().unwrap().remove("NORMAL");
    primitive["targets"] = json!([{"POSITION": lift}]);
    let model = load(&glb).unwrap();
    let shaped = model.meshes[0].shaped(&[1.0]);
    let [a, b, c] = [0, 1, 2].map(|corner| shaped[corner].position);
    let expected = (b - a).cross(c - a).normalize();
    assert!(shaped[..3].iter().all(|it| it.normal.distance(expected) < 1e-4), "{shaped:?}");
    assert_eq!(shaped[3].normal, Vec3::Z);
}

#[test]
fn animations_change_the_shapes_and_an_expression_wins() {
    let model = load(&face()).unwrap();
    let rig = model.rig.as_ref().unwrap();
    let none = expression(&[]);
    assert_eq!(rig.weights(&[], &none), [0.0, 0.0]);
    assert_eq!(rig.weights(&[talk(0.5)], &none), [0.5, 0.25]);
    assert_eq!(rig.weights(&[talk(9.0)], &none), [1.0, 0.0]);
    let rest = Layer { animation: "", ..talk(0.0) };
    let half = Layer { weight: 0.5, ..talk(1.0) };
    assert_eq!(rig.weights(&[rest, half], &none), [0.5, 0.0], "it mixes as poses do");
    let smile = expression(&[("mouth_open", 0.2), ("unknown", 1.0)]);
    assert_eq!(rig.weights(&[talk(0.0)], &smile), [0.2, 0.5]);
    let wrong = expression(&[("mouth_open", f32::NAN), ("shape_2", 7.0)]);
    assert_eq!(rig.weights(&[], &wrong), [0.0, 1.0]);
}

#[test]
fn a_file_says_how_much_of_each_shape_is_seen_at_rest() {
    let mut glb = face();
    glb.document["meshes"][0]["weights"] = json!([0.25, 0.5]);
    let at_rest = |glb: &Glb| {
        let model = load(glb).unwrap();
        (model.rig.unwrap().weights(&[], &BTreeMap::new()), model.bounds)
    };
    let (weights, [low, high]) = at_rest(&glb);
    assert_eq!(weights, [0.25, 0.5]);
    assert_eq!((low, high), (Vec3::new(-0.75, 0.5, 0.0), Vec3::new(0.5, 2.5, 0.0)));
    glb.document["nodes"][0]["weights"] = json!([1, 0]);
    assert_eq!(at_rest(&glb).0, [1.0, 0.0], "a part may say its own");
}

#[test]
fn parts_of_the_same_name_change_together() {
    let mut glb = face();
    glb.document["scenes"][0]["nodes"] = json!([0, 1, 3]);
    let node = json!({"mesh": 0, "translation": [3, 0, 0]});
    glb.document["nodes"].as_array_mut().unwrap().push(node);
    let model = load(&glb).unwrap();
    let rig = model.rig.unwrap();
    assert_eq!(
        rig.shapes().into_iter().collect::<Vec<_>>(),
        ["mouth_open", "shape_2", "shape_4"],
        "one without a name is only of its part"
    );
    let weights = rig.weights(&[], &expression(&[("mouth_open", 1.0), ("shape_4", 1.0)]));
    assert_eq!(weights.iter().sum::<f32>(), 3.0, "{weights:?}");
}

#[test]
fn a_model_with_shapes_needs_no_bones() {
    let mut glb = face();
    glb.document["nodes"] = json!([{"mesh": 0}]);
    glb.document["scenes"] = json!([{"nodes": [0]}]);
    glb.document["skins"] = json!([]);
    glb.document["animations"].as_array_mut().unwrap().drain(..2);
    let model = load(&glb).unwrap();
    let rig = model.rig.unwrap();
    assert!(!rig.has_bones());
    assert_eq!(rig.animations().collect::<Vec<_>>(), [("arm_talk", 1.0)]);
    assert_eq!(rig.pose(&[talk(0.5)]), [glam::Mat4::IDENTITY]);
}

#[test]
fn refuses_damaged_or_too_many_shapes() {
    let mistake = |change: &dyn Fn(&mut Glb)| {
        let mut glb = face();
        change(&mut glb);
        load(&glb).unwrap_err()
    };
    let targets = |glb: &mut Glb, targets| {
        glb.document.pointer_mut(PRIMITIVE).unwrap()["targets"] = targets;
    };
    let found = mistake(&|glb| targets(glb, json!([{"POSITION": 0}, {"POSITION": 5}])));
    assert!(found.contains("same data"), "{found}");
    for places in [[3, 0], [3, 3], [0, 12]] {
        let found = mistake(&|glb| {
            let shape = glb.sparse("VEC3", 12, &places, &[1.0; 6]);
            targets(glb, json!([{"POSITION": shape}]));
        });
        assert!(found.contains("sparse"), "{places:?}: {found}");
    }
    let found = mistake(&|glb| targets(glb, json!(vec![json!({"POSITION": 0}); 1_025])));
    assert!(found.contains("1024 shapes"), "{found}");
    let found = mistake(&|glb| {
        let few = glb.floats("SCALAR", &[0.0; 3]);
        glb.document["animations"][2]["samplers"][0]["output"] = json!(few);
    });
    assert!(found.contains("same data"), "{found}");
}

/// Loads a file and, when it is accepted, shows everything it has.
fn try_out(bytes: &[u8]) {
    let Ok(model) = Model::from_glb(bytes) else { return };
    let Some(rig) = &model.rig else { return };
    for (animation, _) in rig.animations() {
        let layer = Layer { animation, seconds: 0.3, repeats: true, weight: 0.5 };
        let weights = rig.weights(&[layer, layer], &BTreeMap::new());
        for mesh in &model.meshes {
            assert_eq!(mesh.shaped(&weights).len(), mesh.vertices.len());
        }
    }
}

#[test]
fn a_damaged_shape_never_panics() {
    let whole = face();
    let bytes = whole.finish();
    let mut dice = Dice(7);
    for _ in 0..20_000 {
        let mut bytes = bytes.clone();
        for _ in 0..=dice.below(4) {
            let at = dice.below(bytes.len());
            bytes[at] = dice.below(256) as u8;
        }
        try_out(&bytes);
    }
    let mut found = Vec::new();
    pointers(&whole.document, "", &mut found);
    for pointer in &found {
        for value in absurd() {
            let mut glb = Glb { document: whole.document.clone(), data: whole.data.clone() };
            *glb.document.pointer_mut(pointer).unwrap() = value;
            try_out(&glb.finish());
        }
    }
}
