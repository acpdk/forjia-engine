//! Many copies of a model that do not move, such as the trees of a forest. What does not change is
//! made once, and each picture only copies it for those that are large enough to be seen.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::models::{BYTES_PER_PLACE, Loaded, place_bytes, place_of};
use crate::sight::{Ball, Eye, mark_of};
use crate::{Item, PlacedGroup, PlacedModel};

/// Side of the squares whose copies are chosen together, in metres.
const SQUARE: f32 = 32.0;
/// Side of the smaller squares that each of those has. Near the camera they are chosen apart.
const SMALL_SQUARE: f32 = 4.0;
/// Smallest radius of a copy that is drawn, in pixels.
const SMALLEST: f32 = 0.75;
/// How much more wrong a copy with too many triangles may be each time.
const COARSER: f32 = 1.25;
/// The most that it may be, next to one with few triangles.
const COARSEST: f32 = 8.0;
/// The same for what is thin.
const COARSEST_THIN: f32 = 4.0;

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
    /// The numbers of the material of every copy, and what they were made for.
    coats: Mutex<(u64, Vec<u8>)>,
}

/// Copies that are about as far away, and so have the same detail.
#[derive(Default)]
pub(crate) struct Seen {
    /// Pixels that a metre of the model takes at most.
    pub(crate) pixels: f32,
    /// Pixels that a metre of the scene takes where the nearest one is.
    pub(crate) nearest: f32,
    /// How much the largest one grows the model.
    pub(crate) scale: f32,
    /// Radius of the one that takes most of the picture, in pixels.
    pub(crate) radius: f32,
    pub(crate) copies: Vec<Range<usize>>,
}

impl Seen {
    /// How wrong its copies may be where `mistake` pixels are not seen. It is more when they would
    /// have more triangles than their pixels can show.
    pub(crate) fn unseen(&self, loaded: &Loaded, mistake: f32) -> Unseen {
        let most = PI * self.radius * self.radius;
        let with = |coarser| Unseen { mistake: mistake / (2.0 * self.pixels), coarser };
        let fits = |it: &Unseen| loaded.triangles_with(*it) as f32 <= most;
        let coarser = std::iter::successors(Some(1.0), |it| Some(it * COARSER));
        let found = coarser.take_while(|it| *it < COARSEST).map(with).find(fits);
        found.unwrap_or(with(COARSEST))
    }

    pub(crate) fn count(&self) -> u64 {
        self.copies.iter().map(|it| it.len() as u64).fold(0, u64::saturating_add)
    }
}

/// How wrong a model may be, in metres of the model.
#[derive(Clone, Copy)]
pub(crate) struct Unseen {
    pub(crate) mistake: f32,
    /// How many times as much, because it is so small that its triangles are not seen.
    coarser: f32,
}

impl Unseen {
    pub(crate) fn only(mistake: f32) -> Self {
        Self { mistake, coarser: 1.0 }
    }

    /// The same for a part. In what is thin, as leaves, it is seen sooner, because what is behind shows.
    pub(crate) fn of_part(self, is_thin: bool) -> f32 {
        self.mistake * if is_thin { self.coarser.min(COARSEST_THIN) } else { self.coarser }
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
    /// The same copies in smaller squares, or nothing when it is already small.
    small: Vec<Square>,
}

type Part<'a> = (&'a [u8], &'a [(Ball, u64)], &'a [Mat4]);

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
        let square_of = |item: &Item, side: f32| {
            [item.position[0], item.position[2]].map(|it| (it / side).floor() as i32)
        };
        // Those of about the same size are together, because they need the same detail.
        let kind = |it: &Item| (square_of(it, SQUARE), steps_of(loaded.scale_in(it.size)));
        items.sort_by_key(|it| (kind(it), square_of(it, SMALL_SQUARE)));
        let mut ready = Self {
            mark,
            items: Vec::new(),
            rows: Vec::new(),
            things: Vec::new(),
            matrices: Vec::new(),
            squares: Vec::new(),
            coats: Mutex::default(),
        };
        for together in items.chunk_by(|a, b| kind(a) == kind(b)) {
            let is_same =
                |a: &Item, b: &Item| square_of(a, SMALL_SQUARE) == square_of(b, SMALL_SQUARE);
            let small = together.chunk_by(is_same);
            let small = small.map(|it| ready.add(it, (group, loaded))).collect();
            ready.squares.extend(Square::around(small));
        }
        ready.items = items;
        ready
    }

    /// Adds the copies of a small square.
    fn add(&mut self, together: &[Item], (group, loaded): (&PlacedGroup, &Loaded)) -> Square {
        let start = self.things.len();
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let (mut largest, mut scale) = (0.0_f32, 0.0_f32);
        for item in together {
            let placed = PlacedModel { item: *item, ..group.model.clone() };
            let mut bytes = place_bytes(&placed, loaded);
            bytes.extend(1_u32.to_le_bytes());
            let ball = loaded.ball_at_rest(&placed);
            (low, high) = (low.min(ball.middle - ball.radius), high.max(ball.middle + ball.radius));
            largest = largest.max(ball.radius);
            scale = scale.max(loaded.scale_in(item.size));
            self.things.push((ball, mark_of((self.mark, &bytes))));
            self.rows.extend(bytes);
            self.matrices.push(place_of(&placed, loaded));
        }
        let ball = Ball { middle: low.midpoint(high), radius: low.distance(high) / 2.0 };
        let copies = start..self.things.len();
        Square { copies, ball, size: high - low, largest, scale, small: Vec::new() }
    }

    /// The bytes of some copies, what they are, their places and the things that they draw.
    pub(crate) fn part(&self, copies: &Range<usize>) -> Option<Part<'_>> {
        let bytes = BYTES_PER_PLACE as usize;
        let rows = copies.start.checked_mul(bytes)?..copies.end.checked_mul(bytes)?;
        let copies = || copies.clone();
        Some((self.rows.get(rows)?, self.things.get(copies())?, self.matrices.get(copies())?))
    }

    /// Adds to `all` the numbers of the material of some copies. `of` makes those of one, and they are the
    /// same while `mark` is.
    pub(crate) fn add_coats(
        &self,
        copies: &Range<usize>,
        mark: u64,
        of: impl Fn(&Item) -> Vec<u8>,
        all: &mut Vec<u8>,
    ) {
        let mut coats = self.coats.lock().unwrap_or_else(PoisonError::into_inner);
        if coats.1.is_empty() || coats.0 != mark {
            *coats = (mark, self.items.iter().flat_map(of).collect());
        }
        let each = coats.1.len().checked_div(self.items.len()).unwrap_or(0);
        let places = copies.start.saturating_mul(each)..copies.end.saturating_mul(each);
        all.extend(coats.1.get(places).unwrap_or_default());
    }

    /// How much the largest copy grows the model.
    pub(crate) fn scale(&self) -> f32 {
        self.squares.iter().map(|it| it.scale).fold(0.0, f32::max)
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
        let pixels_at = |ball: Ball| {
            let away = eye.position.distance(ball.middle) - ball.radius;
            if eye.has_perspective { eye.pixels / away.max(0.1) } else { eye.pixels }
        };
        let mut add = |copies: Range<usize>, (pixels, largest, scale): (f32, f32, f32)| {
            if largest * pixels < SMALLEST {
                return;
            }
            let seen = found.entry(steps_of(pixels * scale)).or_default();
            seen.pixels = seen.pixels.max(pixels * scale);
            seen.nearest = seen.nearest.max(pixels);
            seen.scale = seen.scale.max(scale);
            seen.radius = seen.radius.max(largest * pixels);
            match seen.copies.last_mut() {
                Some(last) if last.end == copies.start => last.end = copies.end,
                _ => seen.copies.push(copies),
            }
        };
        // Its nearest copy needs more than twice the detail of the farthest one.
        let is_wide = |ball: Ball| {
            eye.has_perspective && eye.position.distance(ball.middle) < 3.0 * ball.radius
        };
        for square in &self.squares {
            if !is_wide(square.ball) {
                add(square.copies.clone(), (pixels_at(square.ball), square.largest, square.scale));
                continue;
            }
            for small in &square.small {
                if !is_wide(small.ball) {
                    add(small.copies.clone(), (pixels_at(small.ball), small.largest, small.scale));
                    continue;
                }
                let balls = self.things.get(small.copies.clone()).into_iter().flatten();
                for (copy, (ball, _)) in small.copies.clone().zip(balls) {
                    // All of them are the same model, larger or smaller.
                    let scale = small.scale * ball.radius / small.largest;
                    let after = copy.saturating_add(1);
                    add(copy..after, (pixels_at(*ball), ball.radius, scale));
                }
            }
        }
        found.into_values().collect()
    }
}

impl Square {
    /// One with all that some smaller ones have, which follow each other.
    fn around(small: Vec<Self>) -> Option<Self> {
        let copies = small.first()?.copies.start..small.last()?.copies.end;
        let half = |it: &Self| it.size / 2.0;
        let low = small.iter().map(|it| it.ball.middle - half(it)).reduce(Vec3::min)?;
        let high = small.iter().map(|it| it.ball.middle + half(it)).reduce(Vec3::max)?;
        let ball = Ball { middle: low.midpoint(high), radius: low.distance(high) / 2.0 };
        let largest = small.iter().map(|it| it.largest).fold(0.0, f32::max);
        let scale = small.iter().map(|it| it.scale).fold(0.0, f32::max);
        Some(Self { copies, ball, size: high - low, largest, scale, small })
    }
}

/// The exponent of a number and its first digit, so that it changes at 1, 1.5, 2, 3, 4, 6...
fn steps_of(number: f32) -> u32 {
    number.to_bits() >> 22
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
