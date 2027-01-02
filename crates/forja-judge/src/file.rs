use std::hash::{DefaultHasher, Hash, Hasher};

use forja_assets::in_parallel;
use forja_render::Frame;
use glam::Vec3;

use crate::{Judge, Reference};

const START: &[u8; 8] = b"FORJAREF";
/// The start, the mark of the frame, and the width and height.
const HEAD: usize = 24;
/// Bytes of each pixel: seven numbers.
const PIXEL: usize = 28;

impl Judge<'_> {
    /// Writes down a reference of this frame, to compare several fast pictures with it.
    pub fn to_bytes(&self, reference: &Reference) -> Vec<u8> {
        let Reference { width, height, light, direct, noise, .. } = reference;
        let head = [START.to_vec(), self.mark().to_le_bytes().to_vec()].concat();
        let size = [width, height].into_iter().flat_map(|it| it.to_le_bytes());
        let pixels = light.iter().zip(direct).zip(noise);
        let numbers = pixels.flat_map(|((a, b), noise)| {
            a.to_array().into_iter().chain(b.to_array()).chain([*noise]).flat_map(f32::to_le_bytes)
        });
        head.into_iter().chain(size).chain(numbers).collect()
    }

    /// Reads it. Nothing if it is damaged or its frame had other things, lights or camera; the `look` may
    /// be another one.
    pub fn from_bytes(&self, bytes: &[u8]) -> Option<Reference> {
        let (head, pixels) = bytes.split_at_checked(HEAD)?;
        let is_mine = head.starts_with(START) && head[8..16] == self.mark().to_le_bytes();
        let side = |at: usize| Some(u32::from_le_bytes(head[at..at + 4].try_into().ok()?));
        let (width, height) = (side(16)?, side(20)?);
        let size = (width as usize).checked_mul(height as usize)?.checked_mul(PIXEL)?;
        if !is_mine || pixels.len() != size {
            return None;
        }
        let numbers: Vec<f32> =
            pixels.as_chunks::<4>().0.iter().map(|it| f32::from_le_bytes(*it)).collect();
        let pixels = numbers.as_chunks::<7>().0;
        let rows: Vec<u32> = (0..height).collect();
        let points = in_parallel(&rows, |row| {
            (0..width).map(|it| self.point((it, *row), (width, height))).collect::<Vec<_>>()
        });
        Some(Reference {
            width,
            height,
            light: pixels.iter().map(|it| Vec3::new(it[0], it[1], it[2])).collect(),
            direct: pixels.iter().map(|it| Vec3::new(it[3], it[4], it[5])).collect(),
            noise: pixels.iter().map(|it| it[6]).collect(),
            points: points.concat(),
        })
    }

    /// A number that changes with all that changes the light.
    fn mark(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        format!("{:?}", Frame { look: None, ..self.frame.clone() }).hash(&mut hasher);
        self.bounces.hash(&mut hasher);
        for (name, model) in self.models {
            name.hash(&mut hasher);
            for mesh in &model.meshes {
                mesh.indices.hash(&mut hasher);
                format!("{:?} {:?}", mesh.material, mesh.vertices.first()).hash(&mut hasher);
            }
            model.textures.iter().for_each(|it| it.rgba.hash(&mut hasher));
        }
        for (name, heights) in &self.lands {
            (name, heights.columns, &heights.values).hash(&mut hasher);
        }
        for (name, material) in self.skins.sources() {
            (name, &material.source).hash(&mut hasher);
            for (name, image) in &material.images {
                (name, image.is_color, image.image.width, &image.image.rgba).hash(&mut hasher);
            }
            format!("{:?}", material.numbers).hash(&mut hasher);
            if let Some(corners) = &material.corners {
                format!("{corners:?}").hash(&mut hasher);
            }
        }
        hasher.finish()
    }
}
