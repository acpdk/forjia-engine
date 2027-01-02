//! Models drawn with fewer triangles.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use forja_assets::{Alpha, Material, Mesh, Model, Patches, Step, Vertex};
use glam::{Quat, Vec3};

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
    Mesh { vertices, indices, material: Material::default(), shifts: Vec::new() }
}

fn flat(height: f32) -> Mesh {
    sheet(|x, y| corner(Vec3::new(x, y, height), Vec3::Z, [x, y]))
}

fn model(meshes: Vec<Mesh>) -> Model {
    let bounds = [Vec3::new(0.0, 0.0, -0.5), Vec3::new(1.0, 1.0, 0.5)];
    Model { meshes, textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}

/// What is drawn of a mesh with the steps that are `good_enough`.
struct Drawn {
    indices: Vec<u32>,
    mistake: f32,
}

fn draw(patches: &Patches, good_enough: impl Fn(&Step) -> bool) -> Drawn {
    let chosen = patches.patches.iter().zip(patches.choose(good_enough)).filter(|(_, it)| *it);
    let chosen: Vec<_> = chosen.map(|(patch, _)| patch).collect();
    let steps = chosen.iter().filter_map(|it| it.made_by).map(|it| patches.steps[it].mistake);
    Drawn {
        mistake: steps.fold(0.0, f32::max),
        indices: chosen.iter().flat_map(|it| it.indices.iter().copied()).collect(),
    }
}

/// Everything that is drawn from the finest to the simplest, when only the mistake counts.
fn copies(patches: &Patches) -> Vec<Drawn> {
    let mut mistakes: Vec<f32> = patches.steps.iter().map(|it| it.mistake).collect();
    mistakes.sort_by(f32::total_cmp);
    mistakes.iter().map(|most| draw(patches, |it| it.mistake <= *most)).collect()
}

fn triangles<'a>(mesh: &'a Mesh, copy: &'a Drawn) -> impl Iterator<Item = [Vertex; 3]> + 'a {
    let corners = copy.indices.as_chunks::<3>().0.iter();
    corners.map(|triangle| triangle.map(|corner| mesh.vertices[corner as usize]))
}

fn across([a, b, c]: [Vertex; 3]) -> Vec3 {
    (b.position - a.position).cross(c.position - a.position)
}

#[test]
fn a_flat_sheet_keeps_its_shape_with_few_triangles_and_no_mistake() {
    let mesh = flat(0.0);
    let copies = copies(&model(vec![mesh.clone()]).patches()[0]);
    let mut last = mesh.indices.len();
    for copy in &copies {
        assert!(copy.indices.len() <= last, "{} {last}", copy.indices.len());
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

/// From 0 to 1, another in each corner of a sheet.
fn wave(x: f32, y: f32) -> f32 {
    let (x, y) = ((x * SIDE as f32).round(), (y * SIDE as f32).round());
    (x * x * 3.0 + y * y * 5.0 + x * y) % 7.0 / 6.0
}

#[test]
fn what_can_be_seen_costs_more_the_sharper_it_is() {
    // The same sheet, uneven in every corner in its shape, its texture, its light or its colours.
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
        let copies = copies(&model(vec![mesh]).patches()[0]);
        let mistakes: Vec<f32> = copies.iter().map(|it| it.mistake).collect();
        assert!(mistakes.is_sorted(), "{name} {mistakes:?}");
        // A copy is not made when all of them would be too wrong.
        assert!(mistakes.iter().all(|it| *it > 0.0005), "{name} {mistakes:?}");
    }
}

/// The edge of a stone is seen against anything, and what is painted on it only against itself. A leaf
/// is all edge.
#[test]
fn a_texture_may_be_more_wrong_than_a_shape_and_a_stone_than_a_leaf() {
    let shape = sheet(|x, y| corner(Vec3::new(x, y, wave(x, y) * 0.02), Vec3::Z, [x, y]));
    let texture = sheet(|x, y| corner(Vec3::new(x, y, 0.0), Vec3::Z, [x + wave(x, y) * 0.02, y]));
    let material = Material { double_sided: true, ..Material::default() };
    let leaf = Mesh { material, ..shape.clone() };
    let first = |mesh| copies(&model(vec![mesh]).patches()[0])[0].mistake;
    let (leaf, shape, texture) = (first(leaf), first(shape), first(texture));
    assert!(texture < shape * 0.75 && shape < leaf * 0.75, "{texture} {shape} {leaf}");
}

#[test]
fn a_shadow_only_has_to_be_right_in_what_it_shows() {
    let uneven = sheet(|x, y| {
        let slide = wave(x, y) * 0.02;
        corner(Vec3::new(x, y, 0.0), Vec3::Z, [x + slide, y])
    });
    let outline = |alpha| {
        let mut mesh = uneven.clone();
        mesh.material.alpha = alpha;
        let steps = model(vec![mesh]).patches().remove(0).steps;
        assert!(steps.iter().any(|it| it.mistake > 0.001));
        steps.iter().map(|it| (it.outline, it.mistake)).collect::<Vec<_>>()
    };
    // The sheet is flat, so only its texture is wrong, and its edge a little.
    assert!(outline(Alpha::Opaque).iter().all(|(outline, mistake)| *outline < mistake * 0.8));
    // A texture with holes is also the shape.
    assert!(outline(Alpha::Mask(0.5)).iter().all(|(outline, mistake)| outline == mistake));
}

/// On average the corners of a branch that became flat are near its surface, and its shadow is not.
#[test]
fn the_shadow_of_a_branch_stays_as_wide() {
    let mut branch = Mesh::default();
    for ring in 0..=200_u32 {
        for side in 0..8_u32 {
            let turn = Quat::from_rotation_y(side as f32 * std::f32::consts::TAU / 8.0);
            let (away, up) = (turn * Vec3::X, ring as f32 / 200.0);
            branch.vertices.push(corner(away * 0.01 + Vec3::Y * up, away, [up, 0.0]));
            if ring < 200 {
                let (a, b) = (ring * 8 + side, ring * 8 + (side + 1) % 8);
                branch.indices.extend([a, a + 8, b, b, a + 8, b + 8]);
            }
        }
    }
    let patches = model(vec![branch.clone()]).patches().remove(0);
    let area = |copy: &Drawn| triangles(&branch, copy).map(|it| across(it).length()).sum::<f32>();
    let whole = area(&Drawn { indices: branch.indices.clone(), mistake: 0.0 });
    let shadow = draw(&patches, |it| it.outline < 0.002);
    assert!(shadow.indices.len() < branch.indices.len(), "{}", shadow.indices.len());
    assert!(area(&shadow) > whole * 0.8, "{} of {whole}", area(&shadow));
}

#[test]
fn no_hole_opens_where_two_materials_meet() {
    let left = flat(0.0);
    let mut right = flat(0.0);
    right.vertices.iter_mut().for_each(|it| it.position.x += 1.0);
    let both = Model { bounds: [Vec3::ZERO, Vec3::new(2.0, 1.0, 0.0)], ..model(vec![left, right]) };
    for (mesh, patches) in both.meshes.iter().zip(both.patches()) {
        let copies = copies(&patches);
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
        let copies: Vec<_> = both.patches().iter().map(copies).collect();
        let simplest = copies.iter().map(|it| it.last().unwrap().indices.len()).sum::<usize>();
        // How far inwards the middles of the sides of the label are, at most.
        let deepest = |copy: &Drawn| {
            let sides = triangles(&both.meshes[1], copy);
            let sides = sides.flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)]);
            let middles = sides.map(|(a, b)| a.position.midpoint(b.position));
            let nearest = middles.map(|it| it.length());
            0.5 + gap - nearest.fold(f32::INFINITY, f32::min)
        };
        let whole = Drawn { indices: both.meshes[1].indices.clone(), mistake: 0.0 };
        (simplest, deepest(copies[1].last().unwrap()) - deepest(&whole))
    };
    // The ball only goes inwards, so the label stays out while it sinks less than what there is
    // between them.
    let ((near, sunk), (far, _)) = (ball(0.002), ball(0.2));
    assert!(sunk < 0.002, "{sunk}");
    assert!(near > far, "it is only kept where it matters: {near} {far}");
}

/// How far from the axis Y a straight line from it, at the height of `point` and towards it, last
/// leaves the triangles.
fn radius_at(mesh: &Mesh, copy: &Drawn, point: Vec3) -> f32 {
    let start = Vec3::Y * point.y;
    let toward = (point - start).normalize();
    let hits = triangles(mesh, copy).filter_map(|triangle| {
        let across = across(triangle);
        let far = across.dot(triangle[0].position - start) / across.dot(toward);
        let hit = start + toward * far;
        let sides = [(0, 1), (1, 2), (2, 0)].map(|(from, to)| {
            let (from, to) = (triangle[from].position, triangle[to].position);
            (to - from).cross(hit - from).dot(across)
        });
        (far > 0.0 && sides.iter().all(|it| *it >= 0.0)).then_some(far)
    });
    hits.fold(0.0, f32::max)
}

#[test]
fn a_cap_stays_over_the_lip_of_its_bottle() {
    // The neck of a bottle with a round lip, much more bent than what is between both is wide.
    let neck = |gap: f32| {
        sheet(|x, y| {
            let turn = Quat::from_rotation_y((x % 1.0) * std::f32::consts::TAU);
            let near = ((y - 0.5) * 4.0).clamp(-1.0, 1.0);
            let round = 1.0 - near * near;
            let slope = if near.abs() < 1.0 { -4.0 * near * round * 0.8 } else { 0.0 };
            let normal = turn * Vec3::new(1.0, -slope, 0.0).normalize();
            let place = turn * Vec3::X * (0.05 + 0.02 * round * round) + Vec3::Y * y * 0.1;
            corner(place + normal * gap, normal, [x, y])
        })
    };
    let bottle = model(vec![neck(0.0), neck(0.0015)]);
    // With larger mistakes the whole bottle is less than a pixel.
    let seen = |patches: &Patches| {
        let copies = copies(patches).into_iter();
        copies.filter(|it| it.mistake < 0.05).collect::<Vec<_>>()
    };
    let copies: Vec<_> = bottle.patches().iter().map(seen).collect();
    let [glass, cap] = &bottle.meshes[..] else { panic!("two meshes") };
    let simplest = |copies: &[Drawn]| copies.last().unwrap().indices.len();
    assert!(simplest(&copies[1]) < cap.indices.len(), "it is left with fewer");
    let whole = |mesh: &Mesh| Drawn { indices: mesh.indices.clone(), mistake: 0.0 };
    let deepest = |under: &Drawn, over: &Drawn| {
        let middles =
            triangles(cap, over).map(|[a, b, c]| (a.position + b.position + c.position) / 3.0);
        let away = |it: Vec3| (it - Vec3::Y * it.y).length() - radius_at(glass, under, it);
        middles.map(away).fold(f32::INFINITY, f32::min)
    };
    let (under, over) = (copies[0].last().unwrap(), copies[1].last().unwrap());
    let before = deepest(&whole(glass), &whole(cap));
    let after = [deepest(under, over), deepest(&whole(glass), over), deepest(under, &whole(cap))];
    assert!(before > 0.0 && after.iter().all(|it| *it > 0.0), "{before} {after:?}");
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
    let mesh = Mesh {
        vertices: vertices.collect(),
        indices,
        material: Material::default(),
        shifts: Vec::new(),
    };
    model(vec![mesh]).patches();
}

/// A closed ball with `side` x `side` x 2 triangles, less the empty ones of its ends, and with waves.
fn ball(side: u32) -> Mesh {
    let row = side + 1;
    let corners = (0..=side).flat_map(|y| (0..=side).map(move |x| (x, y)));
    let vertices = corners.map(|(x, y)| {
        let (turn, up) = (x as f32 / side as f32, y as f32 / side as f32);
        let around = Quat::from_rotation_y((turn % 1.0) * std::f32::consts::TAU);
        let is_end = y == 0 || y == side;
        let normal = Quat::from_rotation_x(up * std::f32::consts::PI) * Vec3::Y;
        let normal = if is_end { normal.round() } else { around * normal };
        let wave = Vec3::splat(9.0).dot(normal).fract().abs() * 0.01;
        corner(normal * (1.0 + wave), normal, [turn, up])
    });
    let squares = (0..side).flat_map(|y| (0..side).map(move |x| y * row + x));
    let indices = squares.flat_map(|a| [a, a + row, a + row + 1, a, a + row + 1, a + 1]).collect();
    Mesh {
        vertices: vertices.collect(),
        indices,
        material: Material::default(),
        shifts: Vec::new(),
    }
}

/// Whether every side of a triangle is, the other way, the side of another one.
fn is_closed(mesh: &Mesh, copy: &Drawn) -> bool {
    let mut sides: BTreeMap<[[u32; 3]; 2], i32> = BTreeMap::new();
    for [a, b, c] in triangles(mesh, copy) {
        let [a, b, c] = [a, b, c].map(|it| it.position.to_array().map(|it| (it + 0.0).to_bits()));
        for (one, other) in [(a, b), (b, c), (c, a)].into_iter().filter(|(one, other)| one != other)
        {
            let way = if one < other { 1 } else { -1 };
            *sides.entry([one.min(other), one.max(other)]).or_default() += way;
        }
    }
    sides.len() > 100 && sides.values().all(|it| *it == 0)
}

#[test]
fn parts_with_different_detail_leave_no_hole_between_them() {
    let mesh = ball(160);
    let bounds = [Vec3::NEG_ONE, Vec3::ONE];
    let patches = Model { bounds, ..model(vec![mesh.clone()]) }.patches().remove(0);
    let mut mixed = 0;
    for from in [Vec3::X, Vec3::Y * 1.5, Vec3::new(2.0, -1.0, 0.5), Vec3::ZERO] {
        for share in [0.001, 0.004, 0.02, 0.1] {
            // Better the nearer each part is, as a camera asks.
            let good_enough = |step: &Step| {
                let far = (step.middle.distance(from) - step.radius).max(0.0);
                step.mistake <= far * share
            };
            let copy = draw(&patches, good_enough);
            let chosen = patches.patches.iter().zip(patches.choose(good_enough));
            let levels = chosen.filter(|(_, it)| *it).map(|(patch, _)| patch.made_by.is_some());
            mixed += usize::from(levels.collect::<BTreeSet<_>>().len() == 2);
            assert!(is_closed(&mesh, &copy), "{from} {share}");
        }
    }
    assert!(mixed > 3, "{mixed}");
}

#[test]
fn a_part_is_never_drawn_twice_whatever_is_good_enough() {
    let mesh = ball(160);
    let patches = Model { bounds: [Vec3::NEG_ONE, Vec3::ONE], ..model(vec![mesh.clone()]) };
    let patches = patches.patches().remove(0);
    let area = |copy: &Drawn| triangles(&mesh, copy).map(|it| across(it).length()).sum::<f32>();
    let whole = area(&draw(&patches, |_| false));
    // Answers without sense, as rounding could give.
    for salt in 1..9 {
        let copy = draw(&patches, |step| (step.middle.x * 1e4) as i32 % 9 != salt % 5);
        let share = area(&copy) / whole;
        assert!(is_closed(&mesh, &copy) && (0.8..1.2).contains(&share), "{salt} {share}");
    }
}

/// Blades of grass of 7 corners, each with its own size and turn, over a square of 1 metre.
fn meadow(count: u32) -> Mesh {
    let mut mesh = Mesh::default();
    for blade in 0..count {
        // Numbers from 0 to 1 without order.
        let chance = |salt: u32| {
            let mixed = (blade * 7 + salt + 1).wrapping_mul(2_654_435_769);
            (mixed ^ (mixed >> 15)).wrapping_mul(2_246_822_519) as f32 / u32::MAX as f32
        };
        let turn = Quat::from_rotation_z(chance(0) * std::f32::consts::TAU);
        let (tall, half) = (0.05 + chance(1) * 0.05, 0.001 + chance(2) * 0.001);
        let root = Vec3::new(chance(3), chance(4), 0.0);
        let first = mesh.vertices.len() as u32;
        for (side, up) in
            [(-1.0, 0.0), (1.0, 0.0), (-0.8, 0.4), (0.8, 0.4), (-0.5, 0.7), (0.5, 0.7), (0.0, 1.0)]
        {
            let place = Vec3::new(side * half, up * up * tall * 0.4, up * tall);
            mesh.vertices.push(corner(root + turn * place, turn * Vec3::Y, [side, up]));
        }
        let corners = [0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4, 4, 5, 6];
        mesh.indices.extend(corners.map(|it| first + it));
    }
    mesh.material.double_sided = true;
    mesh
}

#[test]
fn a_meadow_covers_the_same_from_far() {
    let mesh = meadow(8_000);
    let patches = model(vec![mesh.clone()]).patches().remove(0);
    let all = Mesh { vertices: [&mesh.vertices[..], &patches.added].concat(), ..mesh.clone() };
    let area = |copy: &Drawn| triangles(&all, copy).map(|it| across(it).length()).sum::<f32>();
    let whole = area(&Drawn { indices: mesh.indices.clone(), mistake: 0.0 });
    let copies = copies(&patches);
    for copy in &copies {
        let share = area(copy) / whole;
        assert!((0.8..1.05).contains(&share), "{} {share}", copy.indices.len() / 3);
    }
    assert!(copies.last().unwrap().indices.len() < mesh.indices.len() / 100);
}

#[test]
fn what_is_in_one_piece_gets_no_more_corners() {
    let mut one_sheet = flat(0.0);
    one_sheet.material.double_sided = true;
    for mesh in [one_sheet, ball(160)] {
        assert!(model(vec![mesh]).patches()[0].added.is_empty());
    }
}

#[test]
fn a_bush_has_few_triangles_from_far() {
    // Three-sided twigs that are closed, and leaves of another material that touch them.
    let mut twigs = Mesh::default();
    for twig in 0..2_000_u16 {
        let place = |salt: f32| (f32::from(twig) * salt).fract();
        let root = Vec3::new(place(0.618), place(0.755), place(0.57) - 0.5);
        let turn = Quat::from_rotation_z(place(0.819) * std::f32::consts::TAU);
        let first = twigs.vertices.len() as u32;
        for it in [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 40.0, 0.0]] {
            let place = turn * Vec3::from(it) * 0.001;
            twigs.vertices.push(corner(root + place, place.normalize(), [0.0; 2]));
        }
        twigs.indices.extend([0, 1, 2, 0, 3, 1, 1, 3, 2, 2, 3, 0].map(|it| first + it));
    }
    let leaves = meadow(3_000);
    for (mesh, patches) in
        [&twigs, &leaves].iter().zip(model(vec![twigs.clone(), leaves.clone()]).patches())
    {
        let copies = copies(&patches);
        let simplest = copies.last().unwrap();
        assert!(simplest.indices.len() <= 256 * 3, "{}", simplest.indices.len());
        // Those that stay cover for those that go.
        let all =
            Mesh { vertices: [&mesh.vertices[..], &patches.added].concat(), ..Mesh::default() };
        let area = |indices: &[u32]| {
            let copy = Drawn { indices: indices.to_vec(), mistake: 0.0 };
            triangles(&all, &copy).map(|it| across(it).length()).sum::<f32>()
        };
        let share = area(&simplest.indices) / area(&mesh.indices);
        assert!(share > 0.6, "{share}");
        // Nothing goes while it is seen.
        let near = draw(&patches, |it| it.mistake < 0.001);
        assert!(area(&near.indices) > area(&mesh.indices) * 0.9);
    }
}
