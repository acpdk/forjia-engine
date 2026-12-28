//! Copies of a model with fewer triangles.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeSet;

use forja_assets::{Material, Mesh, Model, Simpler, Vertex};
use glam::Vec3;

const SIDE: u32 = 48;

fn corner(position: Vec3, normal: Vec3, uv: [f32; 2]) -> Vertex {
    let (bones, weights) = ([0; 4], [u16::MAX, 0, 0, 0]);
    Vertex { position, normal, uv, color: [u16::MAX; 4], bones, weights }
}

/// A square of 1 metre in `SIDE` x `SIDE` pieces, with its corners where `place` says from two
/// numbers between 0 and 1.
fn sheet(place: impl Fn(f32, f32) -> Vertex) -> Mesh {
    let at = |step: u32| step as f32 / SIDE as f32;
    let corners = (0..=SIDE).flat_map(|y| (0..=SIDE).map(move |x| (x, y)));
    let vertices = corners.map(|(x, y)| place(at(x), at(y))).collect();
    let squares = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| y * (SIDE + 1) + x));
    let row = SIDE + 1;
    let indices = squares.flat_map(|a| [a, a + 1, a + row + 1, a, a + row + 1, a + row]).collect();
    Mesh { vertices, indices, material: Material::default() }
}

fn flat(height: f32) -> Mesh {
    sheet(|x, y| corner(Vec3::new(x, y, height), Vec3::Z, [x, y]))
}

fn model(meshes: Vec<Mesh>) -> Model {
    let bounds = [Vec3::new(0.0, 0.0, -0.5), Vec3::new(1.0, 1.0, 0.5)];
    Model { meshes, textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}

fn triangles<'a>(mesh: &'a Mesh, copy: &'a Simpler) -> impl Iterator<Item = [Vertex; 3]> + 'a {
    let corners = copy.indices.as_chunks::<3>().0.iter();
    corners.map(|triangle| triangle.map(|corner| mesh.vertices[corner as usize]))
}

fn across([a, b, c]: [Vertex; 3]) -> Vec3 {
    (b.position - a.position).cross(c.position - a.position)
}

#[test]
fn a_flat_sheet_keeps_its_shape_with_few_triangles_and_no_mistake() {
    let mesh = flat(0.0);
    let copies = model(vec![mesh.clone()]).simpler().remove(0);
    let mut last = mesh.indices.len();
    for copy in &copies {
        assert!(copy.indices.len() * 10 <= last * 8, "{} {last}", copy.indices.len());
        last = copy.indices.len();
        assert!(copy.mistake < 0.0001, "{}", copy.mistake);
        // Nothing overlaps and nothing is missing: every triangle looks at +z, and together they are
        // the square.
        let area: f32 = triangles(&mesh, copy).map(|it| across(it).z / 2.0).sum();
        assert!(triangles(&mesh, copy).all(|it| across(it).z > 0.0));
        assert!((area - 1.0).abs() < 0.001, "{area}");
    }
    assert!(last <= 256 * 3, "{last}");
}

#[test]
fn what_can_be_seen_costs_more_the_sharper_it_is() {
    // The same sheet, uneven in every corner in its shape, its texture, its light or its colours.
    let wave = |x: f32, y: f32| {
        let (x, y) = ((x * SIDE as f32).round(), (y * SIDE as f32).round());
        (x * x * 3.0 + y * y * 5.0 + x * y) % 7.0 / 6.0
    };
    let shape = sheet(|x, y| corner(Vec3::new(x, y, wave(x, y) * 0.02), Vec3::Z, [x, y]));
    let texture = sheet(|x, y| corner(Vec3::new(x, y, 0.0), Vec3::Z, [x + wave(x, y) * 0.02, y]));
    let light = sheet(|x, y| {
        let normal = Vec3::new(wave(x, y), 0.0, 1.0).normalize();
        corner(Vec3::new(x, y, 0.0), normal, [x, y])
    });
    let colour = sheet(|x, y| {
        let light = (wave(x, y) * f32::from(u16::MAX)) as u16;
        let plain = corner(Vec3::new(x, y, 0.0), Vec3::Z, [x, y]);
        Vertex { color: [light; 4], ..plain }
    });
    for (name, mesh) in
        [("shape", shape), ("texture", texture), ("light", light), ("colour", colour)]
    {
        let copies = model(vec![mesh]).simpler().remove(0);
        let mistakes: Vec<f32> = copies.iter().map(|it| it.mistake).collect();
        assert!(mistakes.is_sorted(), "{name} {mistakes:?}");
        // A copy is not made when all of them would be too wrong.
        assert!(mistakes.iter().all(|it| *it > 0.001), "{name} {mistakes:?}");
    }
}

#[test]
fn no_hole_opens_where_two_materials_meet() {
    let left = flat(0.0);
    let mut right = flat(0.0);
    right.vertices.iter_mut().for_each(|it| it.position.x += 1.0);
    let both = Model { bounds: [Vec3::ZERO, Vec3::new(2.0, 1.0, 0.0)], ..model(vec![left, right]) };
    let copies = both.simpler();
    for (mesh, copies) in both.meshes.iter().zip(&copies) {
        let corners = triangles(mesh, copies.last().unwrap()).flatten();
        let at_seam = corners.filter(|it| it.position.x == 1.0);
        let at_seam: BTreeSet<u32> = at_seam.map(|it| it.position.y.to_bits()).collect();
        assert_eq!(at_seam.len(), SIDE as usize + 1);
    }
}

#[test]
fn a_layer_never_goes_through_the_one_under_it() {
    // A label two millimetres over a ball, both round.
    let round = |radius: f32| {
        sheet(move |x, y| {
            let away = Vec3::new(x - 0.5, y - 0.5, 1.0).normalize();
            corner(away * radius, away, [x, y])
        })
    };
    let ball = |gap: f32| {
        let meshes = vec![round(0.5), round(0.5 + gap)];
        let both = model(meshes);
        let copies = both.simpler();
        let simplest = copies.iter().map(|it| it.last().unwrap().indices.len()).sum::<usize>();
        // How far inwards the middles of the sides of the label are, at most.
        let deepest = |copy: &Simpler| {
            let sides = triangles(&both.meshes[1], copy);
            let sides = sides.flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)]);
            let middles = sides.map(|(a, b)| a.position.midpoint(b.position));
            let nearest = middles.map(|it| it.length());
            0.5 + gap - nearest.fold(f32::INFINITY, f32::min)
        };
        let whole = Simpler { indices: both.meshes[1].indices.clone(), mistake: 0.0 };
        (simplest, deepest(copies[1].last().unwrap()) - deepest(&whole))
    };
    // The ball only goes inwards, so the label stays out while it sinks less than what there is
    // between them.
    let ((near, sunk), (far, _)) = (ball(0.002), ball(0.2));
    assert!(sunk < 0.002, "{sunk}");
    assert!(near > far, "it is only kept where it matters: {near} {far}");
}

#[test]
fn a_corner_with_too_many_triangles_does_not_take_forever() {
    // A fan of a hundred thousand, which would need ten thousand million steps.
    let count = 100_000_u32;
    let rim = |step: u32| {
        let x = step as f32 / count as f32;
        corner(Vec3::new(x, 1.0, 0.0), Vec3::Z, [x, 1.0])
    };
    let vertices =
        std::iter::once(corner(Vec3::ZERO, Vec3::Z, [0.0; 2])).chain((0..=count).map(rim));
    let indices = (1..=count).flat_map(|it| [0, it + 1, it]).collect();
    let mesh = Mesh { vertices: vertices.collect(), indices, material: Material::default() };
    model(vec![mesh]).simpler();
}
