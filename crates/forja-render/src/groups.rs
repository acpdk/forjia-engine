//! Many copies of a model that do not move, such as the trees of a forest. What does not change is
//! made once, and each picture only copies it for those that are large enough to be seen.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::models::{BYTES_PER_PLACE, Loaded, place_bytes, place_of};
use crate::sight::{Ball, Eye, mark_of};
use crate::{Item, PlacedGroup, PlacedModel};

/// Side of the squares whose copies are chosen together, in metres.
const SQUARE: f32 = 32.0;
/// Smallest radius of a copy that is drawn, in pixels.
const SMALLEST: f32 = 0.75;

/// What is ready of each group, by its number.
#[derive(Default)]
pub(crate) struct Groups {
    ready: RefCell<BTreeMap<u64, Arc<Ready>>>,
}

/// The copies of a group, those of each square together.
pub(crate) struct Ready {
    pub(crate) mark: u64,
    items: Vec<Item>,
    rows: Vec<u8>,
    things: Vec<(Ball, u64)>,
    matrices: Vec<Mat4>,
    squares: Vec<Square>,
}

/// Copies that are about as far away, and so have the same detail.
#[derive(Default)]
pub(crate) struct Seen {
    /// Pixels that a metre of the model takes at most.
    pub(crate) pixels: f32,
    /// How much the largest one grows the model.
    pub(crate) scale: f32,
    pub(crate) copies: Vec<Range<usize>>,
}

impl Seen {
    pub(crate) fn count(&self) -> u64 {
        self.copies.iter().map(|it| it.len() as u64).fold(0, u64::saturating_add)
    }
}

struct Square {
    copies: Range<usize>,
    ball: Ball,
    /// Sides of the box with the same middle as `ball` and all its copies inside.
    size: Vec3,
    /// Radius of its largest copy.
    largest: f32,
    /// How much its largest copy grows the model.
    scale: f32,
}

type Part<'a> = (&'a [u8], &'a [(Ball, u64)], &'a [Mat4], &'a [Item]);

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
            let copies = start..ready.things.len();
            ready.squares.push(Square { copies, ball, size: high - low, largest, scale });
        }
        ready.items = items;
        ready
    }

    /// The bytes of some copies, what they are, their places and the things that they draw.
    pub(crate) fn part(&self, copies: &Range<usize>) -> Option<Part<'_>> {
        let bytes = BYTES_PER_PLACE as usize;
        let rows = copies.start.checked_mul(bytes)?..copies.end.checked_mul(bytes)?;
        let copies = || copies.clone();
        Some((
            self.rows.get(rows)?,
            self.things.get(copies())?,
            self.matrices.get(copies())?,
            self.items.get(copies())?,
        ))
    }

    /// The places of the copies that are near, and how large each one is for its distance.
    pub(crate) fn near(&self, eye: Vec3, reach: f32) -> Vec<(f32, Mat4)> {
        let near = |ball: &Ball| ball.middle.distance(eye) - ball.radius < reach;
        let squares = self.squares.iter().filter(|it| near(&it.ball));
        let copies = squares.flat_map(|it| it.copies.clone());
        let copies =
            copies.filter_map(|it| Some((self.things.get(it)?.0, *self.matrices.get(it)?)));
        let seen = |ball: Ball| ball.radius / ball.middle.distance(eye).max(1.0);
        copies.filter(|it| near(&it.0)).map(|(ball, place)| (seen(ball), place)).collect()
    }

    /// The box around each square.
    pub(crate) fn boxes(&self) -> impl Iterator<Item = Item> {
        self.squares.iter().map(|square| Item {
            id: 0,
            shape: forja_schema::Shape::Box,
            position: square.ball.middle.into(),
            rotation: Quat::IDENTITY.to_array(),
            size: square.size.into(),
            color: [1.0; 3],
        })
    }

    /// The copies that `eye` may see, wherever it looks, those at about the same distance together.
    pub(crate) fn seen_from(&self, eye: Eye) -> Vec<Seen> {
        let mut found: BTreeMap<u32, Seen> = BTreeMap::new();
        for square in &self.squares {
            let away = eye.position.distance(square.ball.middle) - square.ball.radius;
            let pixels = if eye.has_perspective { eye.pixels / away.max(0.1) } else { eye.pixels };
            if square.largest * pixels < SMALLEST {
                continue;
            }
            // The exponent of the number and its first digit: 1, 1.5, 2, 3, 4, 6...
            let seen = found.entry(pixels.to_bits() >> 22).or_default();
            seen.pixels = seen.pixels.max(pixels * square.scale);
            seen.scale = seen.scale.max(square.scale);
            match seen.copies.last_mut() {
                Some(last) if last.end == square.copies.start => last.end = square.copies.end,
                _ => seen.copies.push(square.copies.clone()),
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
