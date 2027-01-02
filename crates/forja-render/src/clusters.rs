//! Cuts the triangles of a mesh in small clusters, so that the graphics card can choose between them.

use forja_assets::{Mesh, Patch, Step};
use glam::Vec3;

use crate::frame::to_bytes;

/// Most triangles of a cluster, as in Nanite.
pub(crate) const TRIANGLES: usize = 128;
/// Bytes of a `Cluster` in `cluster.wgsl`.
pub(crate) const BYTES: usize = 80;
/// The mistake of a step that does not exist. A real one is never less than 0.
const NONE: f32 = -1.0;

/// The clusters of a mesh, for the graphics card.
#[derive(Debug, Default)]
pub(crate) struct Clusters {
    pub(crate) bytes: Vec<u8>,
    /// Corners of the largest one.
    pub(crate) most_corners: u32,
    /// The mistake of what takes the place of each one; without end when nothing does.
    pub(crate) replaced: Vec<f32>,
}

impl Clusters {
    /// Adds those of a patch, whose first index will be at `start`. It puts the triangles of each
    /// one together in `patch`.
    pub(crate) fn add(&mut self, mesh: &Mesh, patch: &mut Patch, steps: &[Step], start: u32) {
        let step = |index: Option<usize>| index.and_then(|it| steps.get(it));
        // Without a step before, nothing is wrong. Without one after, nothing takes its place.
        let (made, replaced) = (step(patch.made_by), step(patch.replaced_by));
        let ball = |step: Option<&Step>| step.map_or(Vec3::ZERO.extend(0.0), of_step);
        let triangles = patch.indices.as_chunks_mut::<3>().0;
        cut(triangles, &|corners| middle_of(mesh, corners));
        let mut first = start;
        for cluster in triangles.chunks(TRIANGLES) {
            let corners = u32::try_from(cluster.as_flattened().len()).unwrap_or(u32::MAX);
            let [low, high] = box_around(mesh, cluster);
            let (middle, half) = (low.midpoint(high), (high - low) / 2.0);
            for (numbers, count) in [(middle, first), (half, corners)] {
                self.bytes.extend(to_bytes(&numbers.to_array()));
                self.bytes.extend(count.to_le_bytes());
            }
            self.bytes.extend(to_bytes(&ball(made).to_array()));
            self.bytes.extend(to_bytes(&ball(replaced).to_array()));
            let mistakes =
                [made.map_or(0.0, |it| it.mistake), replaced.map_or(NONE, |it| it.mistake)];
            self.bytes.extend(to_bytes(&[mistakes[0], mistakes[1], 0.0, 0.0]));
            self.replaced.push(replaced.map_or(f32::INFINITY, |it| it.mistake));
            first = first.saturating_add(corners);
            self.most_corners = self.most_corners.max(corners);
        }
    }

    /// Puts first those that are drawn from farther.
    pub(crate) fn sort(&mut self) {
        let clusters = self.bytes.as_chunks::<BYTES>().0;
        let mut all: Vec<_> = self.replaced.iter().copied().zip(clusters.iter().copied()).collect();
        all.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        (self.replaced, self.bytes) = {
            let (replaced, bytes): (Vec<f32>, Vec<[u8; BYTES]>) = all.into_iter().unzip();
            (replaced, bytes.into_flattened())
        };
    }

    pub(crate) fn count(&self) -> u32 {
        u32::try_from(self.bytes.len() / BYTES).unwrap_or(u32::MAX)
    }
}

fn of_step(step: &Step) -> glam::Vec4 {
    step.middle.extend(step.radius)
}

/// Puts near triangles together, so that each [`TRIANGLES`] that follow each other are a cluster and
/// only the last one is not full. It cuts always across the longest side.
fn cut(triangles: &mut [[u32; 3]], middle_of: &impl Fn(&[u32; 3]) -> Vec3) {
    if triangles.len() <= TRIANGLES {
        return;
    }
    let middles = triangles.iter().map(middle_of);
    let [low, high] = middles.fold(NOTHING, |[low, high], it| [low.min(it), high.max(it)]);
    let axis = (high - low).max_position();
    let along = |triangle: &[u32; 3]| middle_of(triangle).to_array().get(axis).copied();
    let half = (triangles.len().div_ceil(TRIANGLES) / 2).saturating_mul(TRIANGLES);
    triangles.select_nth_unstable_by(half, |a, b| {
        let (along_a, along_b) = (along(a).unwrap_or_default(), along(b).unwrap_or_default());
        along_a.total_cmp(&along_b).then(a.cmp(b))
    });
    let (left, right) = triangles.split_at_mut(half);
    cut(left, middle_of);
    cut(right, middle_of);
}

const NOTHING: [Vec3; 2] = [Vec3::INFINITY, Vec3::NEG_INFINITY];

fn position(mesh: &Mesh, corner: u32) -> Vec3 {
    mesh.vertices.get(corner as usize).map_or(Vec3::ZERO, |it| it.position)
}

fn middle_of(mesh: &Mesh, corners: &[u32; 3]) -> Vec3 {
    corners.iter().map(|it| position(mesh, *it)).sum::<Vec3>() / 3.0
}

fn box_around(mesh: &Mesh, triangles: &[[u32; 3]]) -> [Vec3; 2] {
    let points = triangles.as_flattened().iter().map(|it| position(mesh, *it));
    points.fold(NOTHING, |[low, high], it| [low.min(it), high.max(it)])
}
