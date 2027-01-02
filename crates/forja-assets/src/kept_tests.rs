#![allow(clippy::disallowed_methods, clippy::arithmetic_side_effects)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::{Material, Texture, Wrap};

/// A ground of `side` x `side` squares with soft hills and a picture on it.
fn hills(side: u32) -> Model {
    let texture =
        TextureUse { index: 0, wrap_u: Wrap::Repeat, wrap_v: Wrap::Mirror, is_pixelated: false };
    let material = Material { base_texture: Some(texture), ..Material::default() };
    let corner = |index: u32| {
        let (x, z) = ((index % (side + 1)) as f32, (index / (side + 1)) as f32);
        let y = (x * 0.3 - z * 0.1).rem_euclid(3.0) * 0.2;
        Vertex {
            position: Vec3::new(x, y, z),
            normal: Vec3::Y,
            uv: [x / 4.0, z / 4.0],
            color: [u16::MAX; 4],
            bones: [0; 4],
            weights: [0; 4],
        }
    };
    let square = |index: u32| {
        let first = index / side * (side + 1) + index % side;
        let (right, below) = (first + 1, first + side + 1);
        [first, below, right, right, below, below + 1]
    };
    let mesh = Mesh {
        vertices: (0..(side + 1) * (side + 1)).map(corner).collect(),
        indices: (0..side * side).flat_map(square).collect(),
        material,
        shifts: Vec::new(),
    };
    let rgba = (0..64_u8).flat_map(|it| [it * 3, 200 - it, 90, 255]).collect();
    Model {
        meshes: vec![mesh],
        textures: vec![Arc::new(Texture { width: 8, height: 8, rgba })],
        rig: None,
        bounds: [Vec3::ZERO, Vec3::new(side as f32, 0.6, side as f32)],
        ignored: Vec::new(),
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("forja-{name}-{}", std::process::id()));
    drop(fs::remove_dir_all(&folder));
    folder
}

#[test]
fn what_is_read_is_what_would_be_worked_out() {
    let (model, folder) = (hills(60), folder("found"));
    let worked_out = model.found(true, None);
    assert!(worked_out.0[0].steps.len() > 1 && worked_out.1.is_some());
    assert_eq!(model.found(true, Some(&folder)), worked_out, "the first time");
    let files = || fs::read_dir(&folder).unwrap().map(|it| it.unwrap().path());
    let file = files().next().unwrap();
    assert_eq!(model.read_found(&fs::read(&file).unwrap()), Some(worked_out.clone()));
    assert_eq!(model.found(true, Some(&folder)), worked_out, "the second");
    assert_eq!(files().count(), 1);
    // One that is cut, or has another bit, is as if it was not there.
    let whole = fs::read(&file).unwrap();
    let mut other = whole.clone();
    other[whole.len() / 2] ^= 1;
    for broken in [&whole[..whole.len() - 1], &other, &[]] {
        assert_eq!(model.read_found(broken), None);
        fs::write(&file, broken).unwrap();
        assert_eq!(model.found(true, Some(&folder)), worked_out);
        assert_eq!(fs::read(&file).unwrap(), whole, "it is mended");
    }
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_model_that_changes_has_another_mark() {
    type Change = fn(&mut Model);
    let changes: [Change; 9] = [
        |it| it.meshes[0].vertices[7].position.y += 1e-6,
        |it| it.meshes[0].vertices[7].normal.x = 0.1,
        |it| it.meshes[0].vertices[7].color[3] = 0,
        |it| it.meshes[0].indices.swap(0, 1),
        |it| it.meshes[0].material.double_sided = true,
        |it| it.meshes[0].material.alpha = Alpha::Mask(0.5),
        |it| it.bounds[1].y = 0.7,
        |it| {
            it.textures =
                vec![Arc::new(Texture { rgba: vec![9; 256], ..(*it.textures[0]).clone() })]
        },
        |it| it.meshes[0].material.base_texture = None,
    ];
    let mut marks: Vec<u128> = changes
        .iter()
        .map(|change| {
            let mut model = hills(4);
            change(&mut model);
            model.mark(true)
        })
        .collect();
    marks.extend([hills(4).mark(true), hills(4).mark(false), hills(5).mark(true)]);
    marks.sort_unstable();
    marks.dedup();
    assert_eq!(marks.len(), changes.len() + 3);
    assert_eq!(hills(4).mark(true), hills(4).mark(true));
}

#[test]
fn numbers_of_any_size_are_read_as_they_were_written() {
    let numbers = [0, 1, 127, 128, 300, u64::from(u32::MAX), u64::MAX];
    let mut writing = Writing(Vec::new());
    numbers.iter().for_each(|it| writing.count(*it));
    let mut reading = Reading(&writing.0);
    assert!(numbers.iter().all(|it| reading.count() == Some(*it)));
    assert_eq!(reading.count(), None);
}
