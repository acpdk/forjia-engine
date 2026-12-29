//! What a program gives: the same thing always, near its own surface, and errors that say where.
#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    missing_docs
)]

use forja_made::Made;
use glam::Vec3;

const ROCK: &str = include_str!("rock.made");

/// The program inside the guide, that an agent copies first.
fn of_the_guide() -> String {
    let guide = include_str!("../../../docs/made.md");
    guide.split("```wgsl").nth(1).unwrap().split("```").next().unwrap().to_owned()
}

#[test]
fn a_thing_is_the_same_each_time_and_another_with_another_seed() {
    let places = |seed: f32| {
        let model = Made::read(ROCK, seed).unwrap().model(8_000).unwrap();
        model.meshes[0].vertices.iter().map(|it| it.position).collect::<Vec<Vec3>>()
    };
    let first = places(0.0);
    assert!(first == places(0.0));
    assert!(first != places(2.0));
}

#[test]
fn a_coarse_thing_is_near_the_surface_with_all_its_detail() {
    let made = Made::read(ROCK, 0.0).unwrap();
    let model = made.model(30_000).unwrap();
    let places: Vec<_> = model.meshes[0].vertices.iter().map(|it| it.position).collect();
    let mut far: Vec<_> = made.distances(&places, 0.0005).iter().map(|it| it.abs()).collect();
    far.sort_by(f32::total_cmp);
    // Of a rock of 1.8 m.
    assert!(far[far.len() * 99 / 100] < 0.012, "{}", far[far.len() * 99 / 100]);
}

#[test]
fn every_program_and_the_one_of_the_guide_can_be_read() {
    let guide = of_the_guide();
    for text in [
        ROCK,
        include_str!("amphora.made"),
        include_str!("brickwall.made"),
        include_str!("ground.made"),
        include_str!("trunk.made"),
        &guide,
    ] {
        let made = Made::read(text, 0.0).unwrap();
        assert!(made.wgsl().len() > 1000);
    }
}

#[test]
fn an_error_says_the_line() {
    let text = "fn shape(p: vec3f) -> f32 {\n    return bal(p, 1.0);\n}\n";
    let error = Made::read(text, 0.0).err().unwrap();
    assert!(error.line == Some(2) && error.message.contains("bal"), "{error:?}");
}

#[test]
fn what_collides_is_as_large_as_what_is_drawn() {
    for text in [ROCK, include_str!("trunk.made")] {
        let made = Made::read(text, 0.0).unwrap();
        let drawn = made.model(500_000).unwrap().bounds;
        let solid = made.solid(500_000).unwrap();
        assert!(drawn[0].distance(solid.bounds[0]) < 0.003, "{drawn:?} {:?}", solid.bounds);
        assert!(drawn[1].distance(solid.bounds[1]) < 0.003, "{drawn:?} {:?}", solid.bounds);
        assert!(solid.triangles.len() < 12_000, "{}", solid.triangles.len());
        let mut far: Vec<_> =
            made.distances(&solid.corners, 0.0005).iter().map(|it| it.abs()).collect();
        far.sort_by(f32::total_cmp);
        assert!(far[far.len() * 9 / 10] < 0.012, "{}", far[far.len() * 9 / 10]);
    }
}
