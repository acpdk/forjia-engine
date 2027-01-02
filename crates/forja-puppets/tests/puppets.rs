//! A puppet at rest, moving and bent.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_puppets::{Corner, Mesh, Skeleton, Stand};
use forja_schema::{AnimationMoment, Part, Pose, Puppet, PuppetAnimation, PuppetBone, Way};
use glam::{Quat, Vec2, Vec3};

/// An arm 60 pixels long that hangs from the shoulder, with the elbow in the middle and a hand.
fn arm() -> Puppet {
    let bone = |at, of: Option<&str>| PuppetBone { at, of: of.map(str::to_string) };
    let bones = [
        ("shoulder", bone([10.0, 100.0], None)),
        ("elbow", bone([10.0, 70.0], Some("shoulder"))),
        ("a_hand", bone([10.0, 40.0], Some("elbow"))),
    ];
    let turn = |degrees: f32| BTreeMap::from([("elbow".to_string(), degrees)]);
    let closed = [("arm".to_string(), "closed".to_string())];
    let poses = vec![
        Pose { tick: 0, turn: turn(0.0), way: Way::Straight, ..Pose::default() },
        Pose { tick: 10, turn: turn(90.0), drawing: closed.into(), ..Pose::default() },
    ];
    Puppet {
        sheet: "parts".to_string(),
        height: 100.0,
        bones: bones.map(|(name, bone)| (name.to_string(), bone)).into(),
        parts: vec![part(&["shoulder", "elbow"])],
        animations: [("bend".to_string(), PuppetAnimation { ticks: 20, poses })].into(),
    }
}

fn part(bones: &[&str]) -> Part {
    Part {
        name: "arm".to_string(),
        drawing: "open".to_string(),
        at: [10.0, 70.0],
        turn: 0.0,
        scale: [1.0; 2],
        color: [1.0; 3],
        bones: bones.iter().map(ToString::to_string).collect(),
        bend: None,
    }
}

fn moment(ticks: f64, once: bool, weight: f32) -> AnimationMoment<'static> {
    AnimationMoment { name: "bend", ticks, once, weight }
}

fn at(puppet: &Puppet, bone: &str, moments: &[AnimationMoment<'_>]) -> Vec2 {
    let skeleton = Skeleton::from(puppet);
    let bones = skeleton.pose(moments, &BTreeMap::new());
    bones.joint(skeleton.index_of(bone).unwrap()).unwrap().0
}

fn is_near(found: Vec2, expected: [f32; 2]) -> bool {
    found.distance(expected.into()) < 0.001
}

#[test]
fn what_hangs_from_a_bone_turns_with_it() {
    let puppet = arm();
    assert!(is_near(at(&puppet, "a_hand", &[]), [10.0, 40.0]), "at rest");
    // Counter-clockwise, what hangs down goes to the right.
    assert!(is_near(at(&puppet, "a_hand", &[moment(10.0, true, 1.0)]), [40.0, 70.0]));
    assert!(is_near(at(&puppet, "elbow", &[moment(10.0, true, 1.0)]), [10.0, 70.0]));
    let skeleton = Skeleton::from(&puppet);
    let turns = [("shoulder".to_string(), 90.0), ("elbow".to_string(), -90.0)].into();
    let bones = skeleton.pose(&[], &turns);
    let (hand, right) = bones.joint(skeleton.index_of("a_hand").unwrap()).unwrap();
    assert!(is_near(hand, [40.0, 70.0]) && is_near(right, [1.0, 0.0]), "{hand} {right}");
}

#[test]
fn an_animation_repeats_or_stays_and_mixes_with_the_one_before() {
    let puppet = arm();
    let hand = |moments: &[AnimationMoment<'_>]| at(&puppet, "a_hand", moments);
    assert!(is_near(hand(&[moment(500.0, true, 1.0)]), [40.0, 70.0]), "it stays at its end");
    assert!(is_near(hand(&[moment(520.0, false, 1.0)]), [10.0, 40.0]), "it starts again");
    let half = [moment(0.0, true, 1.0), moment(10.0, true, 0.5)];
    let slanted = 30.0 * std::f32::consts::FRAC_1_SQRT_2;
    assert!(is_near(hand(&half), [10.0 + slanted, 70.0 - slanted]));
    let unknown = AnimationMoment { name: "none", ..moment(10.0, true, 1.0) };
    assert_eq!(hand(&[unknown]), hand(&[]));
}

#[test]
fn a_pose_changes_a_drawing_until_another_one_does() {
    let puppet = arm();
    let shown = |ticks, once, weight| {
        let moments = [moment(0.0, true, 1.0), moment(ticks, once, weight)];
        Skeleton::from(&puppet).pose(&moments, &BTreeMap::new()).drawings[0].clone()
    };
    assert_eq!(shown(9.0, true, 1.0), "open");
    assert_eq!(shown(10.0, true, 1.0), "closed");
    assert_eq!(shown(10.0, true, 0.4), "open", "the other animation is seen more");
    assert_eq!(shown(21.0, false, 1.0), "closed", "it goes on from the round before");
}

fn placed(puppet: &Puppet, part: &Part, degrees: f32) -> (Vec<Corner>, Mesh) {
    let skeleton = Skeleton::from(puppet);
    let mesh = Mesh::new(part, &skeleton, [20, 80], [Vec2::ZERO, Vec2::ONE]);
    let bones = skeleton.pose(&[], &[("elbow".to_string(), degrees)].into());
    let mut corners = Vec::new();
    mesh.place(&bones, &mut corners);
    assert_eq!(corners.len(), mesh.corners());
    (corners, mesh)
}

/// Twice the area of each triangle: more than 0 when it is not turned over.
fn areas(corners: &[Corner], mesh: &Mesh) -> Vec<f32> {
    let corner = |index: u32| corners[index as usize].at;
    let area =
        |it: &[u32; 3]| (corner(it[1]) - corner(it[0])).perp_dot(corner(it[2]) - corner(it[0]));
    mesh.triangles.as_chunks::<3>().0.iter().map(area).collect()
}

#[test]
fn a_part_with_one_bone_is_two_triangles_and_does_not_bend() {
    let (corners, mesh) = placed(&arm(), &part(&["elbow"]), 90.0);
    assert_eq!((corners.len(), mesh.triangles.len()), (4, 6));
    // The upper left corner of the drawing was 40 above the elbow and 10 to its left.
    assert!(is_near(corners[0].at, [-30.0, 60.0]), "{:?}", corners[0]);
    assert_eq!(corners[0].cell, Vec2::ZERO);
    assert!(is_near(corners[0].right, [0.0, 1.0]));
}

#[test]
fn a_part_bends_at_the_joint_without_folding_or_getting_thinner() {
    let puppet = arm();
    for degrees in [0.0, 45.0, 90.0, -90.0] {
        let (corners, mesh) = placed(&puppet, &part(&["shoulder", "elbow"]), degrees);
        assert!(areas(&corners, &mesh).iter().all(|area| *area > 0.0), "{degrees}");
        for row in corners.as_chunks::<2>().0 {
            assert!((row[0].at.distance(row[1].at) - 20.0).abs() < 0.001, "{degrees}: {row:?}");
        }
        // Far from the elbow each side goes with its own bone.
        let (first, last) = (corners[0], corners[corners.len() - 1]);
        assert!(is_near(first.at, [0.0, 110.0]));
        let turned = Vec2::from_angle(degrees.to_radians()).rotate(Vec2::new(10.0, -40.0));
        assert!(last.at.distance(Vec2::new(10.0, 70.0) + turned) < 0.001, "{degrees}");
    }
}

#[test]
fn a_part_whose_drawing_leans_bends_too() {
    let puppet = arm();
    let leaning = Part { turn: 30.0, bend: Some(12.0), ..part(&["shoulder", "elbow", "a_hand"]) };
    let (rest, mesh) = placed(&puppet, &leaning, 0.0);
    let total = |corners: &[Corner]| areas(corners, &mesh).iter().sum::<f32>() / 2.0;
    assert!((total(&rest) - 1_600.0).abs() < 0.5);
    let (bent, mesh) = placed(&puppet, &leaning, 40.0);
    assert!(areas(&bent, &mesh).iter().all(|area| *area > 0.0));
}

#[test]
fn stands_at_the_bottom_of_its_box_and_takes_its_height() {
    let size = Vec3::new(9.0, 2.0, 1.0);
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let place = |rotation, is_flipped, point: [f32; 2]| {
        let middle = Vec3::new(5.0, 1.0, 3.0);
        Stand::new((middle, rotation, size), 100.0, is_flipped).place(point.into())
    };
    let near = |found: Vec3, expected: [f32; 3]| found.distance(expected.into()) < 0.001;
    assert!(near(place(Quat::IDENTITY, false, [50.0, 100.0]), [6.0, 2.0, 3.0]));
    assert!(near(place(Quat::IDENTITY, true, [50.0, 0.0]), [4.0, 0.0, 3.0]));
    assert!(near(place(quarter, false, [50.0, 0.0]), [6.0, 2.0, 3.0]));
}
