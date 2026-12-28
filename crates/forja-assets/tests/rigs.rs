//! Models with bones and animations, whole and damaged.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::disallowed_types,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

mod common;

use common::{Dice, Glb, absurd, arm, pointers};
use forja_assets::{Layer, MAX_BONES, Model};
use glam::Vec3;
use serde_json::{Value, json};

const REST: Layer<'_> = Layer { animation: "", seconds: 0.0, repeats: false, weight: 1.0 };

fn load(glb: &Glb) -> Result<Model, String> {
    Model::from_glb(&glb.finish()).map_err(|error| error.message)
}

fn at(animation: &str, seconds: f64) -> Layer<'_> {
    Layer { animation, seconds, ..REST }
}

/// Where each corner of the model is with `layers`.
fn corners(model: &Model, layers: &[Layer<'_>]) -> Vec<Vec3> {
    let bones = model.rig.as_ref().unwrap().pose(layers);
    let vertices = model.meshes.iter().flat_map(|mesh| &mesh.vertices);
    let place = |vertex: &forja_assets::Vertex| {
        let influences = vertex.bones.into_iter().zip(vertex.weights);
        influences.fold(Vec3::ZERO, |sum, (bone, weight)| {
            let place = bones[usize::from(bone)].transform_point3(vertex.position);
            sum + place * (f32::from(weight) / 65535.0)
        })
    };
    vertices.map(place).collect()
}

/// The corner at the top left of the arm.
fn tip(model: &Model, layers: &[Layer<'_>]) -> Vec3 {
    *corners(model, layers).last().unwrap()
}

fn is_near(found: Vec3, expected: [f32; 3]) -> bool {
    found.distance(expected.into()) < 1e-4
}

#[test]
fn corners_follow_their_bones_and_not_the_part_of_the_mesh() {
    let model = load(&arm()).unwrap();
    assert_eq!(model.bounds, [Vec3::new(-0.5, 0.0, 0.0), Vec3::new(0.5, 2.0, 0.0)]);
    assert_eq!(model.ignored, [""; 0]);
    let rig = model.rig.as_ref().unwrap();
    assert_eq!(rig.animations().collect::<Vec<_>>(), [("arm_bend", 1.0), ("arm_slide", 1.0)]);
    assert_eq!(rig.bones(), 3, "the two of the file and the one that never moves");
    let bent = tip(&model, &[at("arm_bend", 1.0)]);
    assert!(is_near(bent, [-1.0, 0.5, 0.0]), "{bent}");
    // The lower bone carries the upper one.
    let slid = tip(&model, &[at("arm_slide", 0.5)]);
    assert!(is_near(slid, [1.5, 2.0, 0.0]), "{slid}");
    assert!(is_near(tip(&model, &[at("none", 1.0)]), [-0.5, 2.0, 0.0]));
}

#[test]
fn an_animation_stops_at_its_ends_or_starts_again() {
    let model = load(&arm()).unwrap();
    let x =
        |seconds, repeats| tip(&model, &[Layer { repeats, ..at("arm_slide", seconds) }]).x + 0.5;
    let cases = [(-3.0, false, 0.0), (-3.0, true, 0.0), (0.25, true, 1.0), (1.0, true, 4.0)];
    let ends = [(9.0, false, 4.0), (9.25, true, 1.0), (1e9 + 0.25, true, 1.0)];
    for (seconds, repeats, expected) in cases.into_iter().chain(ends) {
        let found = x(seconds, repeats);
        assert!((found - expected).abs() < 1e-4, "{seconds} {repeats}: {found}");
    }
}

#[test]
fn values_change_in_steps_straight_or_smoothly() {
    let mut glb = arm();
    let sampler = "/animations/1/samplers/0/interpolation";
    let place = |glb: &Glb, seconds| tip(&load(glb).unwrap(), &[at("arm_slide", seconds)]).x + 0.5;
    glb.document["animations"][1]["samplers"][0]["interpolation"] = json!("STEP");
    assert_eq!([0.9, 1.0].map(|seconds| place(&glb, seconds)), [0.0, 4.0]);
    *glb.document.pointer_mut(sampler).unwrap() = json!("CUBICSPLINE");
    assert!(load(&glb).is_err(), "it needs three values each time");
    // Speed before, value and speed after: it leaves at 8 metres per second and arrives still.
    let [zero, end, speed] = [[0.0; 3], [4.0, 0.0, 0.0], [8.0, 0.0, 0.0]];
    let values = [zero, zero, speed, zero, end, zero];
    let output = glb.floats("VEC3", values.as_flattened());
    glb.document["animations"][1]["samplers"][0]["output"] = json!(output);
    for (seconds, expected) in [(0.0, 0.0), (0.5, 3.0), (1.0, 4.0)] {
        let found = place(&glb, seconds);
        assert!((found - expected).abs() < 1e-4, "{seconds}: {found}");
    }
}

#[test]
fn animations_mix_by_their_weight() {
    let model = load(&arm()).unwrap();
    let mixed = |weight| {
        let over = Layer { weight, ..at("arm_slide", 1.0) };
        tip(&model, &[Layer { weight: 0.0, ..at("arm_bend", 1.0) }, over])
    };
    assert!(is_near(mixed(0.0), [-1.0, 0.5, 0.0]), "{}", mixed(0.0));
    assert!(is_near(mixed(1.0), [3.5, 2.0, 0.0]), "{}", mixed(1.0));
    // Half way the upper bone is turned 45 degrees and the lower one is at x = 2.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let expected = [2.0 - 1.5 * half, 1.0 + 0.5 * half, 0.0];
    assert!(is_near(mixed(0.5), expected), "{}", mixed(0.5));
}

#[test]
fn parts_without_bones_move_with_what_they_hang_from() {
    let mut glb = arm();
    let attributes = glb.document["meshes"][0]["primitives"][0]["attributes"].as_object_mut();
    let attributes = attributes.unwrap();
    attributes.remove("JOINTS_0");
    attributes.remove("WEIGHTS_0");
    glb.document["skins"] = json!([]);
    // A mirrored part that hangs from the one that slides, and one that never moves.
    glb.document["nodes"] = json!([
        {"mesh": 0}, {"children": [2]}, {"mesh": 0, "scale": [-1, 1, 1]}]);
    glb.document["animations"].as_array_mut().unwrap().remove(0);
    let model = load(&glb).unwrap();
    assert_eq!(model.rig.as_ref().unwrap().bones(), 2);
    let mut found = corners(&model, &[at("arm_slide", 1.0)]);
    found.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert!(found[..12].iter().all(|it| it.x.abs() == 0.5));
    assert!(found[12..].iter().all(|it| (it.x - 4.0).abs() == 0.5));
    // Both look at +z once in their place.
    let (places, mesh) = (corners(&model, &[]), &model.meshes[0]);
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|index| places[index as usize]);
        assert!((b - a).cross(c - a).z > 0.0);
    }
    // When nothing that is seen moves there is no rig.
    glb.document["nodes"] = json!([{"mesh": 0}, {}]);
    let model = load(&glb).unwrap();
    assert!(model.rig.is_none());
    assert_eq!(model.ignored, ["animations"]);
}

#[test]
fn weights_always_add_up_to_the_whole() {
    let mut glb = arm();
    let thirds = [[0.1, 0.1, 0.1, 0.0], [0.0; 4], [-5.0, 1e30, 1.0, 0.0]].repeat(4);
    let weights = glb.floats("VEC4", thirds.as_flattened());
    let bones = glb.bytes("VEC4", [[1, 0, 1, 77]; 12].as_flattened());
    let attributes = "/meshes/0/primitives/0/attributes";
    glb.document.pointer_mut(attributes).unwrap()["WEIGHTS_0"] = json!(weights);
    glb.document.pointer_mut(attributes).unwrap()["JOINTS_0"] = json!(bones);
    let model = load(&glb).unwrap();
    for vertex in &model.meshes[0].vertices {
        assert_eq!(vertex.weights.iter().map(|it| u32::from(*it)).sum::<u32>(), 65535);
    }
    glb.document.pointer_mut(attributes).unwrap()["JOINTS_1"] = json!(bones);
    glb.document.pointer_mut(attributes).unwrap()["WEIGHTS_1"] = json!(weights);
    assert_eq!(load(&glb).unwrap().ignored, ["bones after the first four of a corner"]);
}

#[test]
fn animations_have_names_that_a_scene_can_use() {
    let mut glb = arm();
    let animation = glb.document["animations"][0].clone();
    let long = "x".repeat(100);
    let names = [Some("Walk"), Some("walk"), None, Some("¡Ay! (2)\n"), Some("|"), Some(&long)];
    let named = names.map(|name| {
        let mut animation = animation.clone();
        animation["name"] = json!(name);
        animation
    });
    glb.document["animations"] = json!(named);
    let model = load(&glb).unwrap();
    let found: Vec<_> = model.rig.as_ref().unwrap().animations().map(|(name, _)| name).collect();
    assert_eq!(found, ["animation", "animation_5", "ay_2", "walk", "walk_2", &long[..64]]);
}

#[test]
fn refuses_damaged_or_too_large_rigs() {
    let mistake = |change: &dyn Fn(&mut Glb)| {
        let mut glb = arm();
        change(&mut glb);
        load(&glb).unwrap_err()
    };
    let set = |pointer: &'static str, value: Value| {
        move |glb: &mut Glb| *glb.document.pointer_mut(pointer).unwrap() = value.clone()
    };
    let attributes = "/meshes/0/primitives/0/attributes";
    let scene = "/scenes/0/nodes";
    for (change, expected) in [
        (set("/skins/0/joints", json!([1])), "do not all have the same data"),
        (set(attributes, json!({"POSITION": 0})), "does not say which"),
        (set(scene, json!([0])), "not in its scene"),
        (set("/nodes/1", json!({"scale": [1e30, 1, 1], "children": [2]})), "too far away"),
        (set("/skins/0/joints", json!(vec![1; MAX_BONES])), "bones or parts"),
        (set("/animations/0/samplers/0/output", json!(7)), "wrong number of numbers"),
    ] {
        let found = mistake(&change);
        assert!(found.contains(expected), "{expected}: {found}");
    }
    let found = mistake(&|glb| {
        let bones = glb.bytes("VEC4", &[2; 48]);
        glb.document["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"] = json!(bones);
    });
    assert!(found.contains("no real bone"), "{found}");
    for times in [[1.0, 0.0], [-1.0, 0.0], [0.0, f32::NAN]] {
        let found = mistake(&|glb| {
            let times = glb.floats("SCALAR", &times);
            glb.document["animations"][0]["samplers"][0]["input"] = json!(times);
        });
        assert!(found.contains("not in order") || found.contains("not a number"), "{found}");
    }
    // One long list that many animations share takes little in the file and a lot in memory.
    let start = std::time::Instant::now();
    let found = mistake(&|glb| {
        let times = glb.floats("SCALAR", &vec![0.0; 100_000]);
        let turns = glb.floats("VEC4", &vec![0.5; 400_000]);
        let mut animation = glb.document["animations"][0].clone();
        animation["samplers"] = json!([{"input": times, "output": turns}]);
        glb.document["animations"] = vec![animation; 1_000].into();
    });
    assert!(found.contains("values"), "{found}");
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// Loads a file and, when it is accepted, plays everything it has.
fn try_out(bytes: &[u8]) {
    let Ok(model) = Model::from_glb(bytes) else { return };
    let Some(rig) = &model.rig else { return };
    for (animation, _) in rig.animations() {
        for seconds in [-1.0, 0.3, 1e300, f64::NAN] {
            let layer = Layer { animation, seconds, repeats: true, weight: 0.5 };
            assert_eq!(rig.pose(&[layer, layer]).len(), rig.bones());
        }
    }
}

#[test]
fn a_damaged_rig_never_panics() {
    let whole = arm();
    let bytes = whole.finish();
    let mut dice = Dice(42);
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

#[test]
fn a_bone_carries_what_is_beside_it() {
    let mut glb = arm();
    glb.document["nodes"][1]["name"] = json!("Upper Arm");
    let model = load(&glb).unwrap();
    let rig = model.rig.as_ref().unwrap();
    assert_eq!(rig.bone_names().into_iter().collect::<Vec<_>>(), ["upper_arm"]);
    let carried = |name, layers: &[Layer<'_>]| {
        rig.carry(name, layers).map(|step| step.transform_point3(Vec3::new(-0.5, 0.0, 0.0)))
    };
    assert!(is_near(carried("upper_arm", &[]).unwrap(), [-0.5, 0.0, 0.0]));
    let slid = carried("upper_arm", &[at("arm_slide", 0.5)]).unwrap();
    assert!(is_near(slid, [1.5, 0.0, 0.0]), "{slid}");
    assert!(carried("tail", &[]).is_none());
}
