use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Ground made of heights, such as a valley or a mountain.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Land {
    /// A grey PNG, best of 16 bits. Black is the bottom of the entity that shows it and white its top.
    /// The first row is at -z and the first column at -x.
    pub heights: String,
    /// A PNG with the colour of the ground from above, stretched over all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<String>,
    /// What `heights` has, once somebody read it.
    #[serde(skip)]
    pub read: Option<Arc<Heights>>,
}

/// The heights of a [`Land`], in rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heights {
    /// How many there are in a row.
    pub columns: usize,
    /// From 0 at the bottom to 65535 at the top.
    pub values: Vec<u16>,
}

impl Heights {
    /// How many rows there are.
    pub fn rows(&self) -> usize {
        self.values.len().checked_div(self.columns).unwrap_or_default()
    }

    /// The height and the slopes along x and z at a place, all as shares of the box of the ground
    /// from its middle. Nothing outside of it.
    pub fn under(&self, x: f32, z: f32) -> Option<[f32; 3]> {
        let count = [self.columns, self.rows()].map(|it| it.saturating_sub(1));
        let [across, down] = [(x + 0.5) * count[0] as f32, (z + 0.5) * count[1] as f32];
        let is_inside = |at: f32, count: usize| at >= 0.0 && at < count as f32;
        if !is_inside(across, count[0]) || !is_inside(down, count[1]) {
            return None;
        }
        let (column, row) = (across as usize, down as usize);
        let (more, less) = (across.fract(), down.fract());
        let of = |right: usize, below: usize| {
            self.at(row.saturating_add(below), column.saturating_add(right))
        };
        // Each square is cut from its top right to its bottom left.
        let (corner, east, south) = if more + less <= 1.0 {
            (of(0, 0), of(1, 0) - of(0, 0), of(0, 1) - of(0, 0))
        } else {
            let (east, south) = (of(1, 1) - of(0, 1), of(1, 1) - of(1, 0));
            (of(1, 1) - east - south, east, south)
        };
        let height = corner + east * more + south * less;
        Some([height, east * count[0] as f32, south * count[1] as f32])
    }

    /// The height at a row and a column, from -0.5 to 0.5; the nearest one when there is none.
    pub fn at(&self, row: usize, column: usize) -> f32 {
        let row = row.min(self.rows().saturating_sub(1));
        let column = column.min(self.columns.saturating_sub(1));
        let place = row.saturating_mul(self.columns).saturating_add(column);
        self.values.get(place).map_or(0.0, |it| f32::from(*it) / 65_535.0 - 0.5)
    }
}

/// Many copies of a model that stand still, such as the trees of a forest.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Copies {
    /// A JSON file with a list for each copy: `[x, y, z, turn, size]`. The first three are the middle
    /// of its bottom, in metres from the entity that shows them; then the degrees that it is turned
    /// around y, and its size, where 1 is that of the entity.
    pub file: String,
    /// What `file` has, once somebody read it.
    #[serde(skip)]
    pub read: Option<Arc<Vec<[f32; 5]>>>,
}
