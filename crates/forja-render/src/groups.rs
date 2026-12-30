//! Many copies of a model that do not move, such as the trees of a forest. What does not change is
//! made once, and each picture only copies it for those that are large enough to be seen.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::models::{Loaded, place_bytes, place_of};
use crate::sight::{Ball, mark_of};
use crate::{Item, PlacedGroup, PlacedModel};

/// Side of the squares whose copies are chosen together, in metres.
const SQUARE: f32 = 32.0;
/// Smallest radius of a copy that is drawn, in pixels.
const SMALLEST: f32 = 0.75;
/// How many times farther one distance is than the one before.
const FARTHER: f32 = 1.5;

/// From where the copies are seen.
#[derive(Clone, Copy, Default)]
pub(crate) struct Eye {
    pub(crate) position: Vec3,
    /// Pixels of one metre that is 1 away.
    pub(crate) pixels: f32,
    pub(crate) has_perspective: bool,
}

/// What is ready of each group, by its number.
#[derive(Default)]
pub(crate) struct Groups {
    ready: RefCell<BTreeMap<u64, Arc<Ready>>>,
}

/// The copies of a group, those of each square together.
pub(crate) struct Ready {
    mark: u64,
    pub(crate) items: Vec<Item>,
    pub(crate) rows: Vec<u8>,
    pub(crate) things: Vec<(Ball, u64)>,
    pub(crate) matrices: Vec<Mat4>,
    squares: Vec<Square>,
}

struct Square {
    copies: std::ops::Range<usize>,
    ball: Ball,
    /// Radius of its largest copy.
    largest: f32,
    /// How much its largest copy grows the model.
    scale: f32,
}

impl Groups {
    /// The copies of `group`, that are made again only when it changed.
    pub(crate) fn of(&self, group: &PlacedGroup, loaded: &Loaded) -> Arc<Ready> {
        let item = &group.model.item;
        let numbers = [&item.position[..], &item.rotation, &item.size, &item.color].concat();
        let bits: Vec<u32> = numbers.iter().map(|it| it.to_bits()).collect();
        let mark = mark_of((&group.model.model, Arc::as_ptr(&group.copies) as usize, bits));
        let mut ready = self.ready.borrow_mut();
        if let Some(found) = ready.get(&item.id).filter(|it| it.mark == mark) {
            return found.clone();
        }
        let new = Arc::new(Ready::new(group, loaded, mark));
        ready.insert(item.id, new.clone());
        new
    }
}

impl Ready {
    fn new(group: &PlacedGroup, loaded: &Loaded, mark: u64) -> Self {
        let mut items: Vec<Item> =
            group.copies.iter().map(|it| copy_of(&group.model, it)).collect();
        let square = |item: &Item| {
            [item.position[0], item.position[2]].map(|it| (it / SQUARE).floor() as i32)
        };
        items.sort_by_key(square);
        let mut ready = Self {
            mark,
            items: Vec::new(),
            rows: Vec::new(),
            things: Vec::new(),
            matrices: Vec::new(),
            squares: Vec::new(),
        };
        for together in items.chunk_by(|a, b| square(a) == square(b)) {
            let start = ready.things.len();
            let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            let (mut largest, mut scale) = (0.0_f32, 0.0_f32);
            for item in together {
                let placed = PlacedModel { item: *item, ..group.model.clone() };
                let mut bytes = place_bytes(&placed, loaded);
                bytes.extend(1_u32.to_le_bytes());
                let ball = loaded.ball_at_rest(&placed);
                (low, high) =
                    (low.min(ball.middle - ball.radius), high.max(ball.middle + ball.radius));
                largest = largest.max(ball.radius);
                scale = scale.max(loaded.scale_in(item.size));
                ready.things.push((ball, mark_of((mark, &bytes))));
                ready.rows.extend(bytes);
                ready.matrices.push(place_of(&placed, loaded));
            }
            let ball = Ball { middle: low.midpoint(high), radius: low.distance(high) / 2.0 };
            ready.squares.push(Square { copies: start..ready.things.len(), ball, largest, scale });
        }
        ready.items = items;
        ready
    }

    /// The copies that `eye` may see, with those at about the same distance together, and how many
    /// pixels a metre of the model takes at most in each.
    pub(crate) fn seen_from(&self, eye: Eye) -> Vec<(f32, f32, Vec<std::ops::Range<usize>>)> {
        let mut found: BTreeMap<i32, (f32, f32, Vec<std::ops::Range<usize>>)> = BTreeMap::new();
        for square in &self.squares {
            let away = eye.position.distance(square.ball.middle) - square.ball.radius;
            let pixels = if eye.has_perspective { eye.pixels / away.max(0.1) } else { eye.pixels };
            if square.largest * pixels < SMALLEST {
                continue;
            }
            let far = pixels.log(FARTHER).floor() as i32;
            let (most, scale, ranges) = found.entry(far).or_default();
            *most = most.max(pixels * square.scale);
            *scale = scale.max(square.scale);
            match ranges.last_mut() {
                Some(last) if last.end == square.copies.start => last.end = square.copies.end,
                _ => ranges.push(square.copies.clone()),
            }
        }
        found.into_values().collect()
    }
}

/// Where a copy is: `x`, `y` and `z` of the middle of its bottom, degrees that it is turned around y
/// and how large it is.
fn copy_of(model: &PlacedModel, [x, y, z, turn, scale]: &[f32; 5]) -> Item {
    let whole = Quat::from_array(model.item.rotation);
    let size = Vec3::from(model.item.size) * *scale;
    let place = Vec3::new(*x, *y + size.y / 2.0, *z);
    let turn = whole * Quat::from_euler(EulerRot::XYZ, 0.0, turn.to_radians(), 0.0);
    Item {
        id: 0,
        position: (Vec3::from(model.item.position) + whole * place).into(),
        rotation: turn.to_array(),
        size: size.into(),
        ..model.item
    }
}
