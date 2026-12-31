//! What is left of a dug tile as convex pieces, whose cuts are all vertical and under its surface.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, reason = "small lists")]

use std::collections::BTreeMap;

use forja_schema::{DugTile, GroundEdge, GroundLine};
use glam::Vec2;

/// Shares of a tile that are nothing.
const NOTHING: f32 = 1e-4;

/// A dug tile in metres from the centre of its map.
#[derive(Clone)]
pub(crate) struct Dug {
    /// What it was made of.
    pub(crate) tile: DugTile,
    /// Convex, with the corners clockwise.
    pub(crate) pieces: Vec<Vec<Vec2>>,
    /// Where the ground ends, with the ground at the right hand.
    pub(crate) edges: Vec<[Vec2; 2]>,
    /// The ground along the top, the right, the bottom and the left, which ends there when the tile
    /// beside has none.
    pub(crate) sides: [Vec<[Vec2; 2]>; 4],
}

impl Dug {
    pub(crate) fn new(tile: DugTile, corner: Vec2, size: Vec2) -> Self {
        let place = |[x, y]: [f32; 2]| corner + Vec2::new(x, -y) * size;
        let line = tile.line();
        let pieces = pieces_of(&line).into_iter().map(|it| it.into_iter().map(place).collect());
        let pieces = pieces.collect();
        let edges = |edges: Vec<GroundEdge>| edges.into_iter().map(|it| it.map(place)).collect();
        Self { pieces, edges: edges(line.inside), sides: line.sides.map(edges), tile }
    }
}

/// Whether ground that ends at these edges can push at a place towards `normal`, or nothing when none
/// of them is there. The convex pieces of the ground touch each other, and what goes from one to the
/// next would trip on their corners, which are inside it. `near` is how far an edge may be from the place.
pub(crate) fn can_push(
    edges: impl Iterator<Item = [Vec2; 2]>,
    point: Vec2,
    normal: Vec2,
    near: f32,
) -> Option<bool> {
    /// How much further than its edges a corner may push, as the sine of the angle.
    const LEANS: f32 = 0.01;
    let (mut is_there, mut is_flat, mut is_corner) = (false, false, true);
    for [from, to] in edges {
        let long = from.distance(to);
        let way = (to - from) / long.max(f32::MIN_POSITIVE);
        let along = (point - from).dot(way);
        let out = way.perp();
        if along < -near || along > long + near || (point - from).dot(out).abs() > near {
            continue;
        }
        is_there = true;
        is_flat |= normal.dot(out) > 0.0 && normal.dot(way).abs() < LEANS;
        // The ground goes on from here to each end that is not at the place itself.
        is_corner &= along > long - near || normal.dot(way) < LEANS;
        is_corner &= along < near || normal.dot(way) > -LEANS;
    }
    is_there.then_some(is_flat || is_corner)
}

/// The corners of each piece, clockwise, as shares of the tile to the right and down.
pub(crate) fn pieces_of(line: &GroundLine) -> Vec<Vec<[f32; 2]>> {
    let [top, _, bottom, _] = &line.sides;
    let edges = line.inside.iter().chain(top).chain(bottom);
    let edges: Vec<GroundEdge> =
        edges.filter(|[a, b]| (a[0] - b[0]).abs() > NOTHING).copied().collect();
    let mut cuts: Vec<f32> = edges.iter().flatten().map(|it| it[0]).collect();
    cuts.sort_by(f32::total_cmp);
    cuts.dedup_by(|a, b| *a - *b <= NOTHING);
    let mut found = Vec::new();
    // The edges over and under each piece that may go on, and where it started.
    let mut open: BTreeMap<(usize, usize), f32> = BTreeMap::new();
    let mut close = |(over, under): (usize, usize), left: f32, right: f32| {
        let at = |edge: usize, x: f32| [x, height(&edges[edge], x)];
        let mut corners = vec![at(over, left), at(over, right), at(under, right), at(under, left)];
        let is_same = |a: &mut [f32; 2], b: &mut [f32; 2]| {
            (a[0] - b[0]).abs() + (a[1] - b[1]).abs() <= NOTHING
        };
        corners.dedup_by(is_same);
        if corners.len() > 1
            && is_same(&mut corners[0].clone(), &mut corners[corners.len() - 1].clone())
        {
            corners.pop();
        }
        let area = corners.iter().zip(corners.iter().cycle().skip(1));
        let area: f32 = area.map(|(a, b)| (a[0] * b[1] - a[1] * b[0]) / 2.0).sum();
        if corners.len() > 2 && area > NOTHING / 2.0 {
            found.push(corners);
        }
    };
    let mut last = 0.0;
    for cut in cuts.windows(2) {
        let (left, right) = (cut[0], cut[1]);
        last = right;
        let middle = (left + right) / 2.0;
        let mut here: Vec<(f32, usize)> = (0..edges.len())
            .filter(|it| {
                let [a, b] = edges[*it];
                a[0].min(b[0]) < middle && middle < a[0].max(b[0])
            })
            .map(|it| (height(&edges[it], middle), it))
            .collect();
        here.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut next = BTreeMap::new();
        let mut over = None;
        for (_, edge) in here {
            let goes_right = edges[edge][0][0] < edges[edge][1][0];
            if goes_right {
                over = over.or(Some(edge));
            } else if let Some(over) = over.take() {
                let start = open.remove(&(over, edge)).unwrap_or(left);
                next.insert((over, edge), start);
            }
        }
        for (key, start) in std::mem::replace(&mut open, next) {
            close(key, start, left);
        }
    }
    for (key, start) in open {
        close(key, start, last);
    }
    found
}

fn height([a, b]: &GroundEdge, x: f32) -> f32 {
    let share = ((x - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0);
    a[1] + (b[1] - a[1]) * share
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use forja_schema::{Dig, TileChanges, TileMap};

    use super::*;

    #[test]
    fn the_pieces_have_all_of_the_ground_and_are_convex() {
        let map = TileMap {
            sheet: "rock".to_string(),
            legend: [("#".to_string(), "wall".to_string())].into(),
            rows: vec!["#####".to_string(); 5],
            platforms: String::new(),
            rim: None,
        };
        let mut changes = TileChanges::default();
        let mut taken = 0.0;
        let mut most = 0;
        for step in 0..60_u8 {
            let at = |by: f32| (f32::from(step) * by).rem_euclid(5.0);
            let hole = Dig::Ball { middle: [at(1.37), at(2.91)], radius: 0.2 + at(0.77) / 9.0 };
            taken += changes.dig(("m", &map), [1.0, 1.0], &hole).get(&'#').unwrap_or(&0.0);
            let whole = 25 - changes.of("m").len() - changes.dug("m").count();
            let mut left = whole as f32;
            for (column, row) in changes.dug("m") {
                let pieces = pieces_of(&changes.dug_tile("m", &map, column, row).unwrap().line());
                most = most.max(pieces.len());
                for piece in &pieces {
                    let corner = |at: usize| piece[at % piece.len()];
                    for at in 0..piece.len() {
                        let (a, b, c) = (corner(at), corner(at + 1), corner(at + 2));
                        let turn = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
                        assert!(turn > -1e-4, "{piece:?}");
                    }
                    let next = piece.iter().cycle().skip(1);
                    left += piece
                        .iter()
                        .zip(next)
                        .map(|(a, b)| (a[0] * b[1] - a[1] * b[0]) / 2.0)
                        .sum::<f32>();
                }
            }
            assert!((25.0 - taken - left).abs() < 0.35, "{step}: {left} and {}", 25.0 - taken);
        }
        assert!(most < 30, "{most}");
    }
}
