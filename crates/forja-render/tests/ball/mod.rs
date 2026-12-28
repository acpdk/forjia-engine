//! A model with as many triangles as a test needs.
#![allow(clippy::arithmetic_side_effects)]

use forja_assets::{Material, Mesh, Model, Vertex};
use glam::{Quat, Vec3};

/// A ball of `side` x `side` x 2 triangles.
pub(crate) fn ball(side: u32) -> Model {
    let row = side + 1;
    let corners = (0..=side).flat_map(|y| (0..=side).map(move |x| (x, y)));
    let vertices = corners.map(|(x, y)| {
        let (turn, up) = (x as f32 / side as f32, y as f32 / side as f32);
        let around = Quat::from_rotation_y((turn % 1.0) * std::f32::consts::TAU);
        let normal = around * Quat::from_rotation_x(up * std::f32::consts::PI) * Vec3::Y;
        let (bones, weights) = ([0; 4], [u16::MAX, 0, 0, 0]);
        Vertex { position: normal, normal, uv: [turn, up], color: [u16::MAX; 4], bones, weights }
    });
    let squares = (0..side).flat_map(|y| (0..side).map(move |x| y * row + x));
    let indices = squares.flat_map(|a| [a, a + row, a + row + 1, a, a + row + 1, a + 1]).collect();
    let mesh = Mesh {
        vertices: vertices.collect(),
        indices,
        material: Material::default(),
        shifts: Vec::new(),
    };
    let bounds = [Vec3::NEG_ONE, Vec3::ONE];
    Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}
