use forja_schema::Part;
use glam::Vec2;

use crate::{Bones, Skeleton};

/// Steps in which a drawing bends at each joint.
const STEPS: u8 = 8;
/// How much a joint may lean from the sides of a drawing and still be cut straight across.
const STRAIGHT: f32 = 0.02;
/// Most cuts along each side.
const MAX_CUTS: usize = 64;

/// The triangles of a part, at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// Its bones in [`Bones`], from the one that carries the others.
    bones: Vec<usize>,
    corners: Vec<Corner>,
    /// How much of the change of each bone after the first a corner makes, for each corner.
    shares: Vec<f32>,
    /// Three corners for each triangle, counter-clockwise at rest.
    pub triangles: Vec<u32>,
    /// Where the right of the drawing looks at rest, with a length of 1.
    right: Vec2,
}

/// A corner of the triangles of a part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// Where it is, in pixels of the puppet.
    pub at: Vec2,
    /// Its place in the cell, from 0 to 1 to the right and down.
    pub cell: Vec2,
    /// Where the right of the drawing looks there, with a length of 1.
    pub right: Vec2,
}

/// A joint at which a part bends.
struct Bend {
    joint: Vec2,
    /// From the bone before to the one after.
    along: Vec2,
    /// How far from the joint it bends, to each side.
    reach: f32,
}

impl Mesh {
    /// The triangles of `part`, whose drawings measure `cell` pixels. They only cover what is between
    /// the two corners `seen` of the cell, from 0 to 1 to the right and down.
    pub fn new(part: &Part, skeleton: &Skeleton, cell: [u32; 2], seen: [Vec2; 2]) -> Self {
        let bones: Vec<usize> =
            part.bones.iter().filter_map(|name| skeleton.index_of(name)).collect();
        let size = Vec2::from(cell.map(|side| side as f32)) * Vec2::from(part.scale);
        let turn = Vec2::from_angle(part.turn.to_radians());
        let bends =
            Bend::all(&bones, skeleton, part.bend, (size * (seen[1] - seen[0])).min_element());
        // The sides of the drawing, from its upper left corner.
        let (across, down) = (turn * size.x, -turn.perp() * size.y);
        let corner = Vec2::from(part.at) - (across + down) / 2.0;
        let columns = cuts((corner, across, down), seen.map(|it| it.x), &bends);
        let rows = cuts((corner, down, across), seen.map(|it| it.y), &bends);
        let mut corners = Vec::new();
        let mut shares = Vec::new();
        for y in &rows {
            for x in &columns {
                let at = corner + across * *x + down * *y;
                corners.push(Corner { at, cell: Vec2::new(*x, *y), right: turn });
                shares.extend(bends.iter().map(|bend| bend.share(at)));
            }
        }
        let triangles = triangles(columns.len(), rows.len());
        Self { bones, corners, shares, triangles, right: turn }
    }

    /// How many corners it has.
    pub fn corners(&self) -> usize {
        self.corners.len()
    }

    /// Adds to `placed` where `bones` put each corner.
    pub fn place(&self, bones: &Bones, placed: &mut Vec<Corner>) {
        let Some((first, others)) = self.bones.split_first() else { return };
        let Some(first) = bones.bones.get(*first) else { return };
        if others.is_empty() {
            let right = first.place.transform_vector2(self.right).normalize_or(self.right);
            placed.extend(self.corners.iter().map(|corner| Corner {
                at: first.place.transform_point2(corner.at),
                right,
                ..*corner
            }));
            return;
        }
        let shares = self.shares.chunks_exact(others.len());
        placed.extend(self.corners.iter().zip(shares).map(|(corner, shares)| {
            let (mut at, mut right) = (corner.at, corner.right);
            // From the last bone to the first, each one turns what is beyond its joint and only a
            // part of what is near, so that nothing gets thinner where it bends.
            for (bone, share) in others.iter().zip(shares).rev() {
                let Some(bone) = bones.bones.get(*bone).filter(|_| *share > 0.0) else { continue };
                let change = bone.part_of_change(*share);
                (at, right) = (change.transform_point2(at), change.transform_vector2(right));
            }
            let right = first.place.transform_vector2(right).normalize_or(self.right);
            Corner { at: first.place.transform_point2(at), right, ..*corner }
        }));
    }
}

impl Bend {
    /// The joint of each bone after the first. `narrow` is the narrow side of the drawing.
    fn all(bones: &[usize], skeleton: &Skeleton, reach: Option<f32>, narrow: f32) -> Vec<Self> {
        let joints: Vec<Vec2> = bones.iter().map(|bone| skeleton.rest(*bone)).collect();
        let at = |index: usize| joints.get(index).copied();
        let after_first = joints.iter().enumerate().skip(1);
        let bend = |(index, joint): (usize, &Vec2)| {
            let before = *joint - at(index.saturating_sub(1)).unwrap_or(*joint);
            let after = at(index.saturating_add(1)).unwrap_or(*joint) - *joint;
            let toward = before.normalize_or_zero() + after.normalize_or_zero();
            let near = [before, after].map(Vec2::length).into_iter().filter(|it| *it > 0.0);
            let room = near.fold(f32::INFINITY, f32::min);
            Self {
                joint: *joint,
                along: toward.try_normalize().or(before.try_normalize()).unwrap_or(Vec2::NEG_Y),
                reach: reach.unwrap_or((narrow * 0.75).min(room)).max(f32::MIN_POSITIVE),
            }
        };
        after_first.map(bend).collect()
    }

    /// How much a point goes with the bone after the joint: 0 before it, 1 beyond, and little by
    /// little between.
    fn share(&self, point: Vec2) -> f32 {
        let far = (point - self.joint).dot(self.along) / self.reach;
        let share = (far / 2.0 + 0.5).clamp(0.0, 1.0);
        share * share * (3.0 - 2.0 * share)
    }
}

impl Skeleton {
    /// Where a joint is at rest.
    fn rest(&self, index: usize) -> Vec2 {
        self.rests().nth(index).unwrap_or_default()
    }
}

/// Where to cut the side `side` of a drawing that starts in `corner`, from 0 to 1, so that it can bend
/// between `start` and `end`.
fn cuts(
    (corner, side, other): (Vec2, Vec2, Vec2),
    [start, end]: [f32; 2],
    bends: &[Bend],
) -> Vec<f32> {
    let mut cuts = vec![start, end];
    for bend in bends {
        let length = side.dot(bend.along);
        // Along this side nothing bends.
        if length.abs() <= STRAIGHT * side.length() {
            continue;
        }
        let place =
            |reach: f32, start: Vec2| ((bend.joint - start).dot(bend.along) + reach) / length;
        // The joint may lean, and then it crosses each edge of the drawing in another place.
        let ends = [corner, corner + other]
            .into_iter()
            .flat_map(|start| [-bend.reach, bend.reach].map(|reach| place(reach, start)));
        let ends: Vec<f32> = ends.collect();
        let low = ends.iter().copied().fold(f32::INFINITY, f32::min);
        let high = ends.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let steps = (0..=STEPS).map(|step| f32::from(step) / f32::from(STEPS));
        cuts.extend(
            steps.map(|step| low + (high - low) * step).filter(|it| *it > start && *it < end),
        );
    }
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    if cuts.len() > MAX_CUTS {
        let last = MAX_CUTS.saturating_sub(1) as f32;
        return (0..MAX_CUTS).map(|cut| start + (end - start) * (cut as f32 / last)).collect();
    }
    cuts
}

/// Two triangles for each square between `columns` and `rows` of corners.
fn triangles(columns: usize, rows: usize) -> Vec<u32> {
    let corner = |row: usize, column: usize| {
        u32::try_from(row.saturating_mul(columns).saturating_add(column)).unwrap_or(u32::MAX)
    };
    let squares = (1..rows).flat_map(|row| (1..columns).map(move |column| (row, column)));
    let square = |(row, column): (usize, usize)| {
        let (above, left) = (row.saturating_sub(1), column.saturating_sub(1));
        let [a, b] = [corner(above, left), corner(above, column)];
        let [c, d] = [corner(row, left), corner(row, column)];
        [a, c, d, a, d, b]
    };
    squares.flat_map(square).collect()
}
