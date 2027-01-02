//! Boxes inside boxes, to find soon what a ray touches.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "every place is of its own lists"
)]

use glam::Vec3;

/// Things in a last box, at most.
const FEW: usize = 3;
/// Places along an axis where a box may be cut.
const BINS: usize = 12;
/// How deep the boxes may go. `DEEP` of `small_world.wgsl` has room for two more: the first box, and the one
/// that joins what stays with what moves.
const DEEPEST: usize = 26;

/// The lowest and the highest corner.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds(pub(crate) Vec3, pub(crate) Vec3);

/// A box as `small_world.wgsl` reads it. One with a `count` has so many things from `first`, and one
/// without has two boxes there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Node {
    pub(crate) bounds: Bounds,
    pub(crate) first: u32,
    pub(crate) count: u32,
}

impl Bounds {
    pub(crate) const NONE: Self = Self(Vec3::INFINITY, Vec3::NEG_INFINITY);

    pub(crate) fn around(points: impl IntoIterator<Item = Vec3>) -> Self {
        points.into_iter().fold(Self::NONE, |it, point| it.with(Self(point, point)))
    }

    pub(crate) fn with(self, other: Self) -> Self {
        Self(self.0.min(other.0), self.1.max(other.1))
    }

    fn area(self) -> f32 {
        let size = (self.1 - self.0).max(Vec3::ZERO);
        size.x * size.y + size.y * size.z + size.z * size.x
    }

    fn middle(self) -> Vec3 {
        self.0.midpoint(self.1)
    }
}

impl Node {
    /// Numbers from the start of its list become numbers after `boxes` and `things`.
    pub(crate) fn bytes(&self, boxes: u32, things: u32) -> [u8; 32] {
        let Bounds(low, high) = self.bounds;
        let first = self.first.wrapping_add(if self.count == 0 { boxes } else { things });
        let [a, b, c] = low.to_array().map(f32::to_bits);
        let [d, e, f] = high.to_array().map(f32::to_bits);
        let words = [a, b, c, first, d, e, f, self.count].map(u32::to_le_bytes);
        let mut bytes = [0; 32];
        bytes.copy_from_slice(words.as_flattened());
        bytes
    }
}

/// The boxes, the one around all first and each one before those inside it, and the order of the things.
pub(crate) fn boxes_around(bounds: &[Bounds]) -> (Vec<Node>, Vec<u32>) {
    let mut order: Vec<u32> = (0..bounds.len() as u32).collect();
    let mut nodes = vec![Node { bounds: Bounds::NONE, first: 0, count: 0 }];
    let mut left = vec![(0, 0..bounds.len(), 0)];
    while let Some((node, range, depth)) = left.pop() {
        let some = &mut order[range.clone()];
        let of = |it: &u32| bounds[*it as usize];
        let whole = some.iter().map(of).fold(Bounds::NONE, Bounds::with);
        let cut = if some.len() <= FEW || depth >= DEEPEST { None } else { cut(some, bounds) };
        let Some(cut) = cut else {
            nodes[node] =
                Node { bounds: whole, first: range.start as u32, count: some.len() as u32 };
            continue;
        };
        let first = nodes.len();
        nodes[node] = Node { bounds: whole, first: first as u32, count: 0 };
        nodes.extend([Node { bounds: Bounds::NONE, first: 0, count: 0 }; 2]);
        let middle = range.start + cut;
        left.push((first, range.start..middle, depth + 1));
        left.push((first + 1, middle..range.end, depth + 1));
    }
    (nodes, order)
}

/// Puts `some` in order and says how many go to the first of two boxes.
fn cut(some: &mut [u32], bounds: &[Bounds]) -> Option<usize> {
    let middle = |it: u32| bounds[it as usize].middle();
    let Bounds(low, high) = Bounds::around(some.iter().map(|it| middle(*it)));
    let size = high - low;
    let axis = size.max_position();
    if size[axis] <= 0.0 {
        return None;
    }
    let bin = |it: u32| {
        let part = (middle(it)[axis] - low[axis]) / size[axis];
        ((part * BINS as f32) as usize).min(BINS - 1)
    };
    let mut bins = [(Bounds::NONE, 0_usize); BINS];
    for it in some.iter() {
        let found = &mut bins[bin(*it)];
        *found = (found.0.with(bounds[*it as usize]), found.1 + 1);
    }
    let cost = |part: &[(Bounds, usize)]| {
        let whole = part.iter().fold(Bounds::NONE, |sum, it| sum.with(it.0));
        let count = part.iter().map(|it| it.1).sum::<usize>();
        if count == 0 { f32::INFINITY } else { whole.area() * count as f32 }
    };
    let costs = (1..BINS).map(|at| (cost(&bins[..at]) + cost(&bins[at..]), at));
    let (_, at) = costs.min_by(|a, b| a.0.total_cmp(&b.0))?;
    some.sort_by_key(|it| bin(*it) >= at);
    Some(some.iter().filter(|it| bin(**it) < at).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_has_room_for_the_deepest_boxes() {
        let shader = include_str!("../small_world.wgsl");
        assert!(shader.contains(&format!("const DEEP = {};", DEEPEST + 2)));
        // Each one is far from all the smaller ones, so that a cut only takes one away.
        let bounds: Vec<Bounds> = (0..120)
            .map(|it| Vec3::splat((1_u128 << it) as f32 * if it % 2 == 0 { 1.0 } else { -1.0 }))
            .map(|it| Bounds(it, it))
            .collect();
        let (nodes, _) = boxes_around(&bounds);
        let mut depths = vec![0; nodes.len()];
        for (index, node) in nodes.iter().enumerate().filter(|(_, it)| it.count == 0) {
            let first = node.first as usize;
            (depths[first], depths[first + 1]) = (depths[index] + 1, depths[index] + 1);
        }
        assert_eq!(depths.iter().max(), Some(&DEEPEST));
    }

    #[test]
    fn the_boxes_hold_everything_once() {
        let at = |it: u32| Vec3::new((it * 37 % 101) as f32, (it * 53 % 97) as f32, it as f32);
        let bounds: Vec<Bounds> = (0..300).map(|it| Bounds(at(it), at(it) + 1.0)).collect();
        let (nodes, order) = boxes_around(&bounds);
        let mut seen = vec![0; 300];
        for node in &nodes {
            for it in &order[node.first as usize..][..node.count as usize] {
                seen[*it as usize] += 1;
                let Bounds(low, high) = bounds[*it as usize];
                assert!(node.bounds.0.cmple(low).all() && node.bounds.1.cmpge(high).all());
            }
        }
        assert!(seen.iter().all(|it| *it == 1));
    }
}
