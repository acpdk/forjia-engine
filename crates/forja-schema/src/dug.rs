//! Tiles that are only partly there, because something dug them: how deep under the surface each of
//! 16 x 16 points of the tile is.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, reason = "small fixed grids")]

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Points along each side of a tile. A cell of 16 x 16 pixels has one in the middle of each pixel.
pub const POINTS: usize = 16;
/// The depth from which a point is ground.
pub const SURFACE: u8 = 128;
/// How much deeper each point is than the one before: 4 of them are as deep as it is told.
pub(crate) const STEP: f32 = 32.0;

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
        }
    }

    #[test]
    fn a_ball_takes_its_area_and_leaves_the_rest() {
        let map = map();
        for middle in [[2.0, 1.9], [1.37, 1.0], [2.2, 2.31]] {
            let mut changes = TileChanges::default();
            let hole = Dig::Ball { middle, radius: 0.6 };
            let taken = changes.dig(("m", &map), [1.0, 1.0], &hole)[&'#'];
            let whole = 8 - changes.of("m").len() - changes.dug("m").count();
            let left: f32 = changes.shares("m").map(|it| it.2).sum();
            assert!((8.0 - whole as f32 - left - taken).abs() < 0.001, "{middle:?}: {left}");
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
