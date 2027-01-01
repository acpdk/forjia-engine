//! Tiles that are only partly there, because something dug them: how deep under the surface each of
//! 16 x 16 points of the tile is,
//! and the line where the ground ends.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, reason = "small fixed grids")]

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Points along each side of a tile. A cell of 16 x 16 pixels has one in the middle of each pixel.
pub const POINTS: usize = 16;
/// The depth from which a point is ground.
pub const SURFACE: u8 = 128;
/// How much deeper each point is than the one before: 4 of them are as deep as it is told.
pub(crate) const STEP: f32 = 32.0;

/// Points along each side, with one more around from the tiles beside it.
const AROUND: usize = POINTS + 2;
const NODES: usize = POINTS + 1;
/// How far the line may be from the points that it follows, in points.
const TOLERANCE: f32 = 0.2;

/// From a corner to another one, as shares of the tile to the right and down. The ground is at the
/// right hand of who walks it.
pub type GroundEdge = [[f32; 2]; 2];

/// How deep each point of a tile is, by rows from the top: 128 is the surface, less is air.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Depths(pub(crate) Arc<[u8; POINTS * POINTS]>);

/// A hole to dig, or a heap to put. Metres to the right and down from the top left corner of a map.
#[derive(Clone, Debug, PartialEq)]
pub enum Dig {
    /// Everything nearer than `radius` to a point.
    Ball {
        /// The point.
        middle: [f32; 2],
        /// How far it goes.
        radius: f32,
    },
    /// Everything nearer than `radius` to a line, such as a tunnel or the cut of a beam.
    Line {
        /// Where the line starts.
        from: [f32; 2],
        /// Where it ends.
        to: [f32; 2],
        /// Half the width of the hole.
        radius: f32,
    },
    /// The inside of a closed line through these corners, which may have any shape.
    Shape(Vec<[f32; 2]>),
}

impl Dig {
    /// The lowest and the highest place of it.
    pub(crate) fn bounds(&self) -> [[f32; 2]; 2] {
        let (points, radius): (&[[f32; 2]], f32) = match self {
            Self::Ball { middle, radius } => (std::slice::from_ref(middle), *radius),
            Self::Line { from, to, radius } => (&[*from, *to], *radius),
            Self::Shape(corners) => (corners, 0.0),
        };
        let mut low = [f32::INFINITY; 2];
        let mut high = [f32::NEG_INFINITY; 2];
        for point in points {
            for axis in 0..2 {
                low[axis] = low[axis].min(point[axis] - radius);
                high[axis] = high[axis].max(point[axis] + radius);
            }
        }
        [low, high]
    }

    /// Whether each number of it is one.
    pub(crate) fn is_finite(&self) -> bool {
        let is = |it: &[f32; 2]| it.iter().all(|it| it.is_finite());
        match self {
            Self::Ball { middle, radius } => is(middle) && radius.is_finite(),
            Self::Line { from, to, radius } => is(from) && is(to) && radius.is_finite(),
            Self::Shape(corners) => corners.iter().all(is),
        }
    }

    /// How far a point is from the hole, less than 0 inside it.
    pub(crate) fn distance(&self, at: [f32; 2]) -> f32 {
        match self {
            Self::Ball { middle, radius } => length(minus(at, *middle)) - radius,
            Self::Line { from, to, radius } => to_line(at, *from, *to) - radius,
            Self::Shape(corners) => {
                let next = corners.iter().cycle().skip(1);
                let (mut nearest, mut is_inside) = (f32::INFINITY, false);
                for (a, b) in corners.iter().zip(next) {
                    nearest = nearest.min(to_line(at, *a, *b));
                    if (a[1] > at[1]) != (b[1] > at[1])
                        && at[0] < (b[0] - a[0]) * (at[1] - a[1]) / (b[1] - a[1]) + a[0]
                    {
                        is_inside = !is_inside;
                    }
                }
                if is_inside { -nearest } else { nearest }
            }
        }
    }
}

fn minus(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn length(a: [f32; 2]) -> f32 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

fn to_line(at: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (along, away) = (minus(b, a), minus(at, a));
    let whole = along[0] * along[0] + along[1] * along[1];
    let share = (away[0] * along[0] + away[1] * along[1]) / whole.max(f32::MIN_POSITIVE);
    let share = share.clamp(0.0, 1.0);
    length([away[0] - along[0] * share, away[1] - along[1] * share])
}

impl Depths {
    pub(crate) fn all(depth: u8) -> Self {
        Self(Arc::new([depth; POINTS * POINTS]))
    }

    /// Which share of the tile is ground.
    pub(crate) fn share(&self) -> f32 {
        self.count() as f32 / (POINTS * POINTS) as f32
    }

    pub(crate) fn at(&self, x: usize, y: usize) -> u8 {
        self.0[y * POINTS + x]
    }

    /// How many points are ground.
    pub(crate) fn count(&self) -> usize {
        self.0.iter().filter(|it| **it >= SURFACE).count()
    }
}

/// Two hexadecimal digits for each point.
impl Serialize for Depths {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let digits = self.0.iter().flat_map(|it| [it >> 4, it & 15]);
        let text: String = digits.map(|it| char::from(DIGITS[usize::from(it)])).collect();
        text.serialize(to)
    }
}

impl<'de> Deserialize<'de> for Depths {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        let digits: Option<Vec<u8>> =
            text.chars().map(|it| u8::try_from(it.to_digit(16)?).ok()).collect();
        let bytes: Vec<u8> = digits
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|it| it[0] * 16 + it[1])
            .collect();
        let points = bytes.try_into().ok().filter(|_| text.len() == POINTS * POINTS * 2);
        let points = points.ok_or_else(|| {
            serde::de::Error::custom("a dug tile has two hexadecimal digits for each of 256 points")
        })?;
        Ok(Self(Arc::new(points)))
    }
}

/// What is beside a tile that was dug.
#[derive(Clone)]
pub(crate) enum Beside {
    /// Nothing was ever there: the ground ends in a straight line.
    Air,
    /// All of it is there, or nothing is left.
    All(u8),
    Dug(Depths),
}

/// A dug tile with the nearest points of the tiles around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DugTile {
    /// Nothing where nothing was ever there.
    points: Vec<Option<u8>>,
}

/// Where the ground of a dug tile ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroundLine {
    /// The edges that were dug.
    pub inside: Vec<GroundEdge>,
    /// The ground along the top, the right, the bottom and the left of the tile.
    pub sides: [Vec<GroundEdge>; 4],
}

impl DugTile {
    /// `beside` says what is a column to the right and a row down.
    pub(crate) fn new(own: &Depths, beside: impl Fn(isize, isize) -> Beside) -> Self {
        let mut points = vec![None; AROUND * AROUND];
        for down in -1..=1_isize {
            for right in -1..=1_isize {
                let tile = if (right, down) == (0, 0) {
                    Beside::Dug(own.clone())
                } else {
                    beside(right, down)
                };
                // The places of this grid, and those of the tile where they are.
                let range = |way: isize| match way {
                    -1 => (0..1, POINTS - 1),
                    0 => (1..POINTS + 1, 0),
                    _ => (POINTS + 1..AROUND, 0),
                };
                let ((columns, left), (rows, top)) = (range(right), range(down));
                for (y, row) in rows.enumerate() {
                    for (x, column) in columns.clone().enumerate() {
                        points[row * AROUND + column] = match &tile {
                            Beside::Air => None,
                            Beside::All(depth) => Some(*depth),
                            Beside::Dug(depths) => Some(depths.at(left + x, top + y)),
                        };
                    }
                }
            }
        }
        Self { points }
    }

    /// How deep each of 18 x 18 points is, by rows: those of the tile and one more around.
    pub fn depths(&self) -> impl Iterator<Item = u8> + '_ {
        let own = |at: usize| at.clamp(1, POINTS);
        (0..AROUND * AROUND).map(move |place| {
            let (x, y) = (place % AROUND, place / AROUND);
            let known = |x: usize, y: usize| self.points[y * AROUND + x];
            let found = known(x, y).or_else(|| known(x, own(y))).or_else(|| known(own(x), y));
            found.or_else(|| known(own(x), own(y))).unwrap_or_default()
        })
    }

    /// Where the ground ends. Two tiles side by side end at the same places of the side between them.
    pub fn line(&self) -> GroundLine {
        let mut nodes = [0.0_f32; NODES * NODES];
        for (place, node) in nodes.iter_mut().enumerate() {
            let (x, y) = (place % NODES, place / NODES);
            let known = |x: usize, y: usize| {
                let is_here = x < AROUND && y < AROUND;
                is_here.then(|| self.points[y * AROUND + x])?.map(f32::from)
            };
            let (mut sum, mut count) = (0.0, 0.0_f32);
            for (right, down) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let Some(own) = known(x + right, y + down) else { continue };
                // Where nothing was ever beside it the depth goes on as it came, or the edge would turn
                // steep right before the side.
                let (across, below) = (x + 1 - right, y + 1 - down);
                let mut depth = own;
                if known(across, y + down).is_none() {
                    let inner = known((x + 3 * right).wrapping_sub(1), y + down);
                    depth += (own - inner.unwrap_or(own)) / 2.0;
                }
                if known(x + right, below).is_none() {
                    let inner = known(x + right, (y + 3 * down).wrapping_sub(1));
                    depth += (own - inner.unwrap_or(own)) / 2.0;
                }
                (sum, count) = (sum + depth, count + 1.0);
            }
            // Never exactly at the surface, so that every line goes between two points.
            let depth = sum / count.max(1.0) - f32::from(SURFACE);
            *node = if depth.abs() < 0.5 { 0.5 } else { depth };
        }
        let inside = lines(&nodes);
        GroundLine { inside, sides: sides(&nodes) }
    }
}

type Nodes = [f32; NODES * NODES];

/// A side between two points that the line goes through: the one more to the left and up, and whether
/// the other one is under it.
type Crossing = (usize, usize, bool);

fn place_of(nodes: &Nodes, (x, y, is_down): Crossing) -> [f32; 2] {
    let one = nodes[y * NODES + x];
    let other = if is_down { nodes[(y + 1) * NODES + x] } else { nodes[y * NODES + x + 1] };
    let share = one / (one - other);
    if is_down { [x as f32, y as f32 + share] } else { [x as f32 + share, y as f32] }
}

fn lines(nodes: &Nodes) -> Vec<GroundEdge> {
    // From each crossing to the next one, with the ground at the right hand.
    let mut next: BTreeMap<Crossing, Crossing> = BTreeMap::new();
    for y in 0..POINTS {
        for x in 0..POINTS {
            let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let depths = corners.map(|(x, y)| nodes[y * NODES + x]);
            let sides = [(x, y, false), (x + 1, y, true), (x, y + 1, false), (x, y, true)];
            // Clockwise, a side goes into the ground or out of it.
            let ways: [i8; 4] = std::array::from_fn(|side| {
                match (depths[side] > 0.0, depths[(side + 1) % 4] > 0.0) {
                    (false, true) => 1,
                    (true, false) => -1,
                    _ => 0,
                }
            });
            // With two pieces of ground in opposite corners, the middle says if they are one.
            let is_joined = depths.iter().sum::<f32>() > 0.0;
            for side in (0..4).filter(|it| ways[*it] == -1) {
                let turns = if is_joined { [1, 2, 3] } else { [3, 2, 1] };
                let to = turns.into_iter().map(|it| (side + it) % 4).find(|it| ways[*it] == 1);
                if let Some(to) = to {
                    next.insert(sides[side], sides[to]);
                }
            }
        }
    }
    let ends: std::collections::BTreeSet<Crossing> = next.values().copied().collect();
    let mut found = Vec::new();
    // First the lines that start at a side of the tile, and then the closed ones.
    while let Some(first) =
        next.keys().find(|it| !ends.contains(it)).or_else(|| next.keys().next()).copied()
    {
        let mut line = vec![place_of(nodes, first)];
        let mut at = first;
        while let Some(to) = next.remove(&at) {
            line.push(place_of(nodes, to));
            at = to;
        }
        let line = simple(&line);
        // What is smaller than a point is not there.
        let size = line.iter().fold([[f32::MAX; 2], [f32::MIN; 2]], |[low, high], it| {
            [[low[0].min(it[0]), low[1].min(it[1])], [high[0].max(it[0]), high[1].max(it[1])]]
        });
        let size = (size[1][0] - size[0][0]).max(size[1][1] - size[0][1]);
        if at == first && size < 1.0 {
            continue;
        }
        let share = |it: [f32; 2]| it.map(|it| it / POINTS as f32);
        found.extend(line.windows(2).map(|it| [share(it[0]), share(it[1])]));
    }
    found
}

/// The corners that matter, as Douglas and Peucker choose them. The first and the last one stay.
fn simple(line: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let last = line.len().saturating_sub(1);
    let mut kept = vec![false; line.len()];
    (kept[0], kept[last]) = (true, true);
    let mut parts = vec![(0, last)];
    if line[0] == line[last] {
        // A closed one is cut in two at its furthest corner.
        let far = |it: &usize| length(minus(line[*it], line[0]));
        let middle = (0..last).max_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0);
        kept[middle] = true;
        parts = vec![(0, middle), (middle, last)];
    }
    while let Some((from, to)) = parts.pop() {
        let away = |it: &usize| to_line(line[*it], line[from], line[to]);
        let furthest = (from + 1..to).max_by(|a, b| away(a).total_cmp(&away(b)));
        if let Some(middle) = furthest.filter(|it| away(it) > TOLERANCE) {
            kept[middle] = true;
            parts.extend([(from, middle), (middle, to)]);
        }
    }
    line.iter().zip(kept).filter(|(_, kept)| *kept).map(|(it, _)| *it).collect()
}

/// The ground along each side of the tile, clockwise.
fn sides(nodes: &Nodes) -> [Vec<GroundEdge>; 4] {
    std::array::from_fn(|side| {
        let is_down = side % 2 == 1;
        let line = if side == 1 || side == 2 { POINTS } else { 0 };
        let node = |at: usize| if is_down { (line, at) } else { (at, line) };
        let depth = |at: usize| {
            let (x, y) = node(at);
            nodes[y * NODES + x]
        };
        let mut runs: Vec<[[f32; 2]; 2]> = Vec::new();
        let corner = |at: usize| {
            let (x, y) = node(at);
            [x as f32, y as f32]
        };
        let mut start = (depth(0) > 0.0).then(|| corner(0));
        for at in 0..POINTS {
            let (x, y) = node(at);
            match (depth(at) > 0.0, depth(at + 1) > 0.0) {
                (false, true) => start = Some(place_of(nodes, (x, y, is_down))),
                (true, false) => {
                    let end = place_of(nodes, (x, y, is_down));
                    runs.extend(start.take().map(|start| [start, end]));
                }
                _ => {}
            }
        }
        runs.extend(start.map(|start| [start, corner(POINTS)]));
        let share = |it: [f32; 2]| it.map(|it| it / POINTS as f32);
        let runs = runs.into_iter().map(|[a, b]| [share(a), share(b)]);
        // The bottom goes to the left, and the left side up.
        if side >= 2 { runs.map(|[a, b]| [b, a]).collect() } else { runs.collect() }
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::{TileChanges, TileMap};

    fn map() -> TileMap {
        TileMap {
            sheet: "rock".to_string(),
            legend: [("#".to_string(), "wall".to_string())].into(),
            rows: vec!["....".to_string(), "####".to_string(), "####".to_string()],
            platforms: String::new(),
            rim: None,
        }
    }

    fn area(changes: &TileChanges, map: &TileMap) -> f32 {
        let areas = changes.dug("m").map(|(column, row)| {
            let line = changes.dug_tile("m", map, column, row).unwrap().line();
            let edges = line.inside.iter().chain(line.sides.iter().flatten());
            edges.map(|[a, b]| (a[0] * b[1] - a[1] * b[0]) / 2.0).sum::<f32>()
        });
        areas.sum::<f32>()
    }

    #[test]
    fn a_ball_takes_its_area_and_the_line_goes_around_what_is_left() {
        let map = map();
        for middle in [[2.0, 1.9], [1.37, 1.0], [2.2, 2.31]] {
            let mut changes = TileChanges::default();
            let hole = Dig::Ball { middle, radius: 0.6 };
            let taken = changes.dig(("m", &map), [1.0, 1.0], &hole)[&'#'];
            let whole = 8 - changes.of("m").len() - changes.dug("m").count();
            let left: f32 = changes.shares("m").map(|it| it.2).sum();
            assert!((8.0 - whole as f32 - left - taken).abs() < 0.001, "{middle:?}: {left}");
            let inside = area(&changes, &map);
            assert!((inside - left).abs() < 0.04, "{middle:?}: {inside} inside the line of {left}");
            assert!(!changes.is_solid("m", &map, middle[0], middle[1] + 0.05));
            assert!(changes.is_solid("m", &map, 3.9, 1.1));
            let text = serde_json::to_string(&changes).unwrap();
            assert_eq!(serde_json::from_str::<TileChanges>(&text).unwrap(), changes);
        }
    }

    #[test]
    fn a_hole_away_from_the_map_or_without_numbers_takes_nothing() {
        let map = map();
        let mut changes = TileChanges::default();
        let holes = [
            Dig::Ball { middle: [-9.0, 1.0], radius: 1.0 },
            Dig::Ball { middle: [2.0, 99.0], radius: 1.0 },
            Dig::Ball { middle: [2.0, 2.0], radius: f32::NAN },
            Dig::Line { from: [f32::NAN, 1.0], to: [2.0, 2.0], radius: 1.0 },
            Dig::Shape(Vec::new()),
        ];
        for hole in holes {
            assert!(changes.dig(("m", &map), [1.0, 1.0], &hole).is_empty(), "{hole:?}");
        }
        assert!(changes.is_empty());
    }

    #[test]
    fn a_hole_takes_a_platform_whole_when_it_reaches_the_middle_of_its_top() {
        let map = TileMap { platforms: "#".to_string(), ..map() };
        let mut changes = TileChanges::default();
        let mut dig = |x: f32| {
            changes.dig(("m", &map), [1.0, 1.0], &Dig::Ball { middle: [x, 1.0], radius: 0.3 })
        };
        assert!(dig(1.9).is_empty(), "between two");
        assert_eq!(dig(1.6)[&'#'], 1.0);
        assert_eq!(changes.tile("m", &map, 1, 1), Some('.'));
        assert_eq!(changes.dug("m").count(), 0);
    }

    #[test]
    fn a_dug_tile_that_is_not_one_is_not_read() {
        let read = |dug: &str| {
            let text = format!(r#"{{"map": "m", "tiles": [], "dug": [{dug}]}}"#);
            serde_json::from_str::<TileChanges>(&text)
        };
        let whole = "80".repeat(256);
        assert!(read(&format!(r#"[1, 2, "{whole}"]"#)).is_ok());
        for wrong in [r#"[1, 2, "80"]"#.to_string(), format!(r#"[1, 2, "{}"]"#, "g0".repeat(256))] {
            assert!(read(&wrong).unwrap_err().to_string().contains("two hexadecimal digits"));
        }
        assert!(
            read(&format!(r#"[1, 2000, "{whole}"]"#)).unwrap_err().to_string().contains("outside")
        );
    }

    #[test]
    fn what_is_dug_and_filled_again_is_whole() {
        let map = map();
        let mut changes = TileChanges::default();
        let hole = Dig::Shape(vec![[1.2, 1.2], [2.8, 1.4], [2.0, 2.7]]);
        let taken = changes.dig(("m", &map), [1.0, 1.0], &hole)[&'#'];
        assert!((taken - 1.12).abs() < 0.05, "{taken}");
        let all = Dig::Ball { middle: [2.0, 2.0], radius: 9.0 };
        assert_eq!(changes.fill(("m", &map), [1.0, 1.0], &all, '#')[&'#'].round(), 5.0);
        assert_eq!(changes.dug("m").count(), 0);
    }
}
