//! Compares the light of the engine with that of the judge before it bounces.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_judge::Judge;
use forja_render::{Art, Frame, Renderer};
use glam::Vec3;

const SIZE: (u32, u32) = (96, 54);

/// Checks that nearly all the pixels that are seen have the same light in both, but for those at an edge, which
/// is smooth only in the judge.
pub(crate) fn agree_on(name: &str, renderer: &Renderer, frame: &Frame, art: &Art) {
    let left_out = Judge::leaves_out(frame, art);
    assert!(left_out.is_empty(), "{name}: {left_out:?}");
    let light = renderer.light(frame, SIZE.0, SIZE.1).unwrap();
    let right = Judge::of_art(frame, art).picture(SIZE.0, SIZE.1, 16).direct;
    let (across, down) = (SIZE.0 as usize, SIZE.1 as usize);
    let is_seen = |at: usize| light[at].iter().any(|it| *it > 0.0);
    // Its four neighbours are seen too.
    let is_inside = |at: &usize| {
        let (x, y) = (at % across, at / across);
        x > 0
            && y > 0
            && x + 1 < across
            && y + 1 < down
            && [*at, at - 1, at + 1, at - across, at + across].into_iter().all(is_seen)
    };
    let pairs: Vec<(Vec3, Vec3)> =
        (0..light.len()).filter(is_inside).map(|at| (light[at].into(), right[at])).collect();
    assert!(pairs.len() > 100, "{name}: only {} pixels are seen", pairs.len());
    let apart = |(light, right): &(Vec3, Vec3)| {
        (light - right).abs().max_element() / right.max_element().max(0.1)
    };
    let wrong: Vec<_> = pairs.iter().filter(|it| apart(it) > 0.04).collect();
    // What has a border is smooth only in the judge.
    let seen = pairs.len();
    assert!(
        wrong.len() * 10 < seen,
        "{name}: {} of {seen}, {:?}",
        wrong.len(),
        wrong[wrong.len() / 2]
    );
}
