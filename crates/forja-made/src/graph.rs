//! What a program computes, as a list of single operations without repetition. From it come how each
//! value changes from place to place, how much of it is lost when it is seen from afar, and the
//! same work written for the processor and for the graphics card.

use std::collections::BTreeMap;

pub(crate) type Id = u32;

/// What a program is given. The first three are the place.
pub(crate) const WIDTH: u8 = 3;
pub(crate) const NORMAL: u8 = 4;
pub(crate) const OPEN: u8 = 7;
pub(crate) const INPUTS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum One {
    Neg,
    Abs,
    Floor,
    Sqrt,
    Sin,
    Cos,
    Exp,
    Log,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Two {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Pow,
    Atan2,
    /// 1 when the first is smaller, and 0 when not.
    Less,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Op {
    /// The bits of a number.
    Const(u32),
    Input(u8),
    One(One, Id),
    Two(Two, Id, Id),
    /// The second when the first is more than a half, and the third when not.
    Select(Id, Id, Id),
    /// Between two edges, softly. Only before `filter`.
    Smooth(Id, Id, Id),
    /// Place, and how much of it is left: value and its three slopes.
    Noise([Id; 3], Id),
    /// Place, and how much of it is left: the 12 parts of `cells` in `run.rs`.
    Cells([Id; 3], Id),
    /// A number from 0 to 1 for a place.
    Hash([Id; 3]),
    /// One of the values of `Noise` or `Cells`.
    Part(Id, u8),
}

/// How much noise is away from 0, as the root of the mean square: its value and its slopes.
pub(crate) const NOISE_SPREAD: [f32; 4] = [0.287, 0.75, 0.75, 0.75];
/// Mean and spread of each part of `Cells`.
pub(crate) const CELLS_MEAN: [f32; 12] = [0.51, 0.128, 0.5, 0., 0., 0., 0., 0., 0., 0., 0., 0.];
pub(crate) const CELLS_SPREAD: [f32; 12] =
    [0.163, 0.098, 0.288, 0.58, 0.58, 0.58, 0.58, 0.58, 0.58, 0., 0., 0.];
/// Cells of noise in a pixel from which it starts to be left out, and with which nothing is left.
pub(crate) const FADES: [f32; 2] = [0.3, 0.8];

#[derive(Clone, Debug, Default)]
pub(crate) struct Graph {
    pub(crate) ops: Vec<Op>,
    known: BTreeMap<Op, Id>,
    slopes: BTreeMap<(Id, u8, bool), Id>,
    losses: BTreeMap<Id, Id>,
    /// How many cells of each noise there are in a metre.
    dense: BTreeMap<Id, Id>,
}

impl Graph {
    pub(crate) fn push(&mut self, op: Op) -> Id {
        if let Some(id) = self.known.get(&op) {
            return *id;
        }
        let id = self.ops.len() as Id;
        self.ops.push(op);
        self.known.insert(op, id);
        id
    }

    pub(crate) fn num(&mut self, value: f32) -> Id {
        // One zero only.
        self.push(Op::Const((value + 0.0).to_bits()))
    }

    pub(crate) fn input(&mut self, index: u8) -> Id {
        self.push(Op::Input(index))
    }

    pub(crate) fn value(&self, id: Id) -> Option<f32> {
        match self.ops[id as usize] {
            Op::Const(bits) => Some(f32::from_bits(bits)),
            _ => None,
        }
    }

    fn is(&self, id: Id, value: f32) -> bool {
        self.value(id) == Some(value)
    }

    pub(crate) fn one(&mut self, op: One, a: Id) -> Id {
        if let Some(it) = self.value(a) {
            return self.num(crate::run::one(op, it));
        }
        match (op, self.ops[a as usize]) {
            (One::Neg, Op::One(One::Neg, inner)) => inner,
            (One::Abs, Op::One(One::Abs, _) | Op::One(One::Sqrt, _)) => a,
            (One::Abs, Op::One(One::Neg, inner)) => self.one(One::Abs, inner),
            _ => self.push(Op::One(op, a)),
        }
    }

    pub(crate) fn two(&mut self, op: Two, a: Id, b: Id) -> Id {
        if let (Some(x), Some(y)) = (self.value(a), self.value(b)) {
            return self.num(crate::run::two(op, x, y));
        }
        let (a, b) = match op {
            Two::Add | Two::Mul | Two::Min | Two::Max if a > b => (b, a),
            _ => (a, b),
        };
        match op {
            Two::Add if self.is(a, 0.0) => b,
            Two::Add | Two::Sub if self.is(b, 0.0) => a,
            Two::Sub if self.is(a, 0.0) => self.one(One::Neg, b),
            Two::Sub if a == b => self.num(0.0),
            Two::Mul if self.is(a, 0.0) || self.is(b, 0.0) => self.num(0.0),
            Two::Mul if self.is(a, 1.0) => b,
            Two::Mul | Two::Div | Two::Pow if self.is(b, 1.0) => a,
            Two::Mul if self.is(a, -1.0) => self.one(One::Neg, b),
            Two::Mul if self.is(b, -1.0) => self.one(One::Neg, a),
            Two::Div if self.is(a, 0.0) => a,
            Two::Div if self.value(b).is_some_and(|it| it != 0.0) => {
                let part = self.num(1.0 / self.value(b).unwrap_or(1.0));
                self.two(Two::Mul, a, part)
            }
            Two::Mul => {
                // Numbers join, so that how much a place is scaled by is known.
                for (number, other) in [(a, b), (b, a)] {
                    if let (Some(x), Op::Two(Two::Mul, c, d)) =
                        (self.value(number), self.ops[other as usize])
                    {
                        for (inner, rest) in [(c, d), (d, c)] {
                            if let Some(y) = self.value(inner) {
                                let both = self.num(x * y);
                                return self.two(Two::Mul, both, rest);
                            }
                        }
                    }
                }
                self.push(Op::Two(op, a, b))
            }
            Two::Pow if self.is(b, 2.0) => self.two(Two::Mul, a, a),
            Two::Min | Two::Max if a == b => a,
            Two::Less if a == b => self.num(0.0),
            _ => self.push(Op::Two(op, a, b)),
        }
    }

    pub(crate) fn add(&mut self, a: Id, b: Id) -> Id {
        self.two(Two::Add, a, b)
    }
    pub(crate) fn sub(&mut self, a: Id, b: Id) -> Id {
        self.two(Two::Sub, a, b)
    }
    pub(crate) fn mul(&mut self, a: Id, b: Id) -> Id {
        self.two(Two::Mul, a, b)
    }
    pub(crate) fn div(&mut self, a: Id, b: Id) -> Id {
        self.two(Two::Div, a, b)
    }

    pub(crate) fn select(&mut self, condition: Id, yes: Id, no: Id) -> Id {
        if yes == no {
            return yes;
        }
        match self.value(condition) {
            Some(it) if it > 0.5 => yes,
            Some(_) => no,
            None => self.push(Op::Select(condition, yes, no)),
        }
    }

    pub(crate) fn saturate(&mut self, a: Id) -> Id {
        let (zero, one) = (self.num(0.0), self.num(1.0));
        let a = self.two(Two::Max, a, zero);
        self.two(Two::Min, a, one)
    }

    pub(crate) fn part(&mut self, of: Id, index: u8) -> Id {
        self.push(Op::Part(of, index))
    }

    fn length(&mut self, parts: &[Id]) -> Id {
        let mut sum = self.num(0.0);
        for part in parts {
            let square = self.mul(*part, *part);
            sum = self.add(sum, square);
        }
        if let Op::Two(Two::Mul, a, b) = self.ops[sum as usize]
            && a == b
        {
            return self.one(One::Abs, a);
        }
        self.one(One::Sqrt, sum)
    }

    /// From 0 to 1 between two edges, with no slope at either.
    fn curve(&mut self, part: Id) -> Id {
        let (two, three) = (self.num(2.0), self.num(3.0));
        let twice = self.mul(two, part);
        let left = self.sub(three, twice);
        let square = self.mul(part, part);
        self.mul(square, left)
    }

    /// How fast a value changes along an axis. With `is_calm`, as if noise were flat: how much the
    /// place itself is stretched.
    pub(crate) fn slope(&mut self, id: Id, axis: u8, is_calm: bool) -> Id {
        if let Some(known) = self.slopes.get(&(id, axis, is_calm)) {
            return *known;
        }
        let zero = self.num(0.0);
        let one = self.num(1.0);
        let result = match self.ops[id as usize] {
            Op::Const(_) | Op::Noise(..) | Op::Cells(..) | Op::Hash(_) => zero,
            Op::Input(it) if it == axis => one,
            // The surface looks elsewhere little by little; that is not known here.
            Op::Input(_) => zero,
            Op::One(op, a) => {
                let da = self.slope(a, axis, is_calm);
                if da == zero {
                    zero
                } else {
                    match op {
                        One::Floor => zero,
                        One::Neg => self.one(One::Neg, da),
                        One::Abs => {
                            let below = self.two(Two::Less, a, zero);
                            let turned = self.one(One::Neg, da);
                            self.select(below, turned, da)
                        }
                        One::Sqrt => {
                            let small = self.num(1e-6);
                            let safe = self.two(Two::Max, id, small);
                            let half = self.num(0.5);
                            let over = self.div(half, safe);
                            self.mul(over, da)
                        }
                        One::Sin => {
                            let it = self.one(One::Cos, a);
                            self.mul(it, da)
                        }
                        One::Cos => {
                            let it = self.one(One::Sin, a);
                            let it = self.one(One::Neg, it);
                            self.mul(it, da)
                        }
                        One::Exp => self.mul(id, da),
                        One::Log => self.div(da, a),
                    }
                }
            }
            Op::Two(op, a, b) => {
                let da = self.slope(a, axis, is_calm);
                let db = self.slope(b, axis, is_calm);
                if da == zero && db == zero {
                    zero
                } else {
                    match op {
                        Two::Add => self.add(da, db),
                        Two::Sub => self.sub(da, db),
                        Two::Mul => {
                            let (x, y) = (self.mul(da, b), self.mul(a, db));
                            self.add(x, y)
                        }
                        Two::Div => {
                            let y = self.mul(id, db);
                            let top = self.sub(da, y);
                            self.div(top, b)
                        }
                        Two::Min => {
                            let first = self.two(Two::Less, a, b);
                            self.select(first, da, db)
                        }
                        Two::Max => {
                            let first = self.two(Two::Less, b, a);
                            self.select(first, da, db)
                        }
                        Two::Pow => {
                            // The power itself hardly ever changes from place to place.
                            let less = self.sub(b, one);
                            let low = self.two(Two::Pow, a, less);
                            let it = self.mul(b, low);
                            self.mul(it, da)
                        }
                        Two::Atan2 => {
                            let (x, y) = (self.mul(b, da), self.mul(a, db));
                            let top = self.sub(x, y);
                            let (aa, bb) = (self.mul(a, a), self.mul(b, b));
                            let sum = self.add(aa, bb);
                            let small = self.num(1e-9);
                            let sum = self.two(Two::Max, sum, small);
                            self.div(top, sum)
                        }
                        Two::Less => zero,
                    }
                }
            }
            Op::Select(c, a, b) => {
                let da = self.slope(a, axis, is_calm);
                let db = self.slope(b, axis, is_calm);
                self.select(c, da, db)
            }
            Op::Smooth(..) => unreachable!("only a filtered graph has slopes"),
            Op::Part(of, index) => {
                let (place, first) = match (self.ops[of as usize], index) {
                    _ if is_calm => ([zero; 3], None),
                    (Op::Noise(place, _), 0) => (place, Some(1)),
                    (Op::Cells(place, _), 0) => (place, Some(3)),
                    (Op::Cells(place, _), 1) => (place, Some(6)),
                    _ => ([zero; 3], None),
                };
                let mut sum = zero;
                if let Some(first) = first {
                    for (along, input) in (0..).zip(place) {
                        let change = self.slope(input, axis, is_calm);
                        if change != zero {
                            let part = self.part(of, first + along);
                            let it = self.mul(part, change);
                            sum = self.add(sum, it);
                        }
                    }
                }
                sum
            }
        };
        self.slopes.insert((id, axis, is_calm), result);
        result
    }

    /// How far a value is from its mean in a pixel, as the root of the mean square, because of the
    /// noise that was left out. This is the variance of Dorn and others, 2015, for each operation.
    pub(crate) fn loss(&mut self, id: Id) -> Id {
        if let Some(known) = self.losses.get(&id) {
            return *known;
        }
        let zero = self.num(0.0);
        let result = match self.ops[id as usize] {
            Op::One(op, a) => {
                let la = self.loss(a);
                if la == zero {
                    zero
                } else {
                    match op {
                        One::Neg | One::Abs | One::Sin | One::Cos => la,
                        One::Floor => zero,
                        One::Sqrt => {
                            let small = self.num(0.05);
                            let safe = self.two(Two::Max, id, small);
                            let half = self.num(0.5);
                            let over = self.div(half, safe);
                            self.mul(over, la)
                        }
                        One::Exp => self.mul(id, la),
                        One::Log => self.div(la, a),
                    }
                }
            }
            Op::Two(op, a, b) => {
                let (la, lb) = (self.loss(a), self.loss(b));
                if la == zero && lb == zero {
                    zero
                } else {
                    match op {
                        Two::Add | Two::Sub => self.length(&[la, lb]),
                        Two::Mul => {
                            let (x, y) = (self.mul(la, b), self.mul(a, lb));
                            self.length(&[x, y])
                        }
                        Two::Div => {
                            let it = self.div(la, b);
                            self.one(One::Abs, it)
                        }
                        Two::Min | Two::Max => self.two(Two::Max, la, lb),
                        Two::Pow => self.mul(la, b),
                        Two::Atan2 | Two::Less => zero,
                    }
                }
            }
            Op::Select(c, a, b) => {
                let (la, lb) = (self.loss(a), self.loss(b));
                self.select(c, la, lb)
            }
            Op::Part(of, index) => {
                let (left, spread) = match self.ops[of as usize] {
                    Op::Noise(_, left) => (left, NOISE_SPREAD[usize::from(index)]),
                    Op::Cells(_, left) => (left, CELLS_SPREAD[usize::from(index)]),
                    _ => (zero, 0.0),
                };
                let one = self.num(1.0);
                let square = self.mul(left, left);
                let gone = self.sub(one, square);
                let gone = self.one(One::Sqrt, gone);
                let spread = self.num(spread);
                self.mul(spread, gone)
            }
            _ => zero,
        };
        self.losses.insert(id, result);
        result
    }

    /// How much `output` changes with each noise that it uses, all in one walk back from it.
    fn shares(&mut self, output: Id) -> BTreeMap<Id, Id> {
        let wanted = self.reached(&[output]);
        let (zero, one) = (self.num(0.0), self.num(1.0));
        let mut share: BTreeMap<Id, Id> = BTreeMap::from([(output, one)]);
        let mut found = BTreeMap::new();
        for id in (0..=output).rev().filter(|it| wanted[*it as usize]) {
            let Some(own) = share.remove(&id) else { continue };
            let mut give = |g: &mut Self, to: Id, part: Id| {
                let old = share.get(&to).copied().unwrap_or(zero);
                let sum = g.add(old, part);
                share.insert(to, sum);
            };
            match self.ops[id as usize] {
                Op::Part(of, 0 | 1) if self.dense.contains_key(&of) => {
                    let old = found.get(&of).copied().unwrap_or(zero);
                    let sum = self.add(old, own);
                    found.insert(of, sum);
                }
                Op::One(op, a) => {
                    let turn = match op {
                        One::Neg => self.num(-1.0),
                        // The sign does not matter, because the share is squared.
                        One::Abs => one,
                        One::Floor => zero,
                        One::Sqrt => {
                            let small = self.num(0.05);
                            let safe = self.two(Two::Max, id, small);
                            let half = self.num(0.5);
                            self.div(half, safe)
                        }
                        One::Sin => self.one(One::Cos, a),
                        One::Cos => self.one(One::Sin, a),
                        One::Exp => id,
                        One::Log => self.div(one, a),
                    };
                    let part = self.mul(own, turn);
                    give(self, a, part);
                }
                Op::Two(op, a, b) => match op {
                    Two::Add | Two::Sub => {
                        give(self, a, own);
                        let other = if op == Two::Add { own } else { self.one(One::Neg, own) };
                        give(self, b, other);
                    }
                    Two::Mul => {
                        let (x, y) = (self.mul(own, b), self.mul(own, a));
                        give(self, a, x);
                        give(self, b, y);
                    }
                    Two::Div => {
                        let part = self.div(own, b);
                        give(self, a, part);
                    }
                    Two::Min | Two::Max => {
                        let is_first = if op == Two::Min {
                            self.two(Two::Less, a, b)
                        } else {
                            self.two(Two::Less, b, a)
                        };
                        let (x, y) =
                            (self.select(is_first, own, zero), self.select(is_first, zero, own));
                        give(self, a, x);
                        give(self, b, y);
                    }
                    Two::Pow => {
                        let part = self.mul(own, b);
                        give(self, a, part);
                    }
                    Two::Atan2 | Two::Less => {}
                },
                Op::Select(c, a, b) => {
                    let (x, y) = (self.select(c, own, zero), self.select(c, zero, own));
                    give(self, a, x);
                    give(self, b, y);
                }
                _ => {}
            }
        }
        found
    }

    /// How uneven a surface still is inside a pixel, as the mean square of the slopes of the noise
    /// that was left out.
    pub(crate) fn unevenness(&mut self, distance: Id) -> Id {
        let mut sum = self.num(0.0);
        for (noise, share) in self.shares(distance) {
            let (left, steep) = match self.ops[noise as usize] {
                Op::Noise(_, left) => (left, 1.1),
                Op::Cells(_, left) => (left, 0.45),
                _ => continue,
            };
            let Some(dense) = self.dense.get(&noise).copied() else { continue };
            let it = self.mul(share, dense);
            let square = self.mul(it, it);
            let steep = self.num(steep);
            let square = self.mul(square, steep);
            let one = self.num(1.0);
            let kept = self.mul(left, left);
            let gone = self.sub(one, kept);
            let part = self.mul(square, gone);
            sum = self.add(sum, part);
        }
        sum
    }

    /// Between two edges, which move apart to take in all that a pixel covers.
    fn smooth(&mut self, low: Id, high: Id, at: Id, is_soft: bool) -> Id {
        let half = self.num(0.5);
        let across = self.sub(high, low);
        let across = self.mul(across, half);
        let mut wide = across;
        if is_soft {
            let width = self.input(WIDTH);
            let slopes = [0, 1, 2].map(|axis| self.slope(at, axis, false));
            let steep = self.length(&slopes);
            let share = self.num(0.65);
            let covered = self.mul(width, share);
            let covered = self.mul(covered, steep);
            let gone = self.loss(at);
            let share = self.num(2.24);
            let gone = self.mul(gone, share);
            let whole = self.length(&[across, covered, gone]);
            let small = self.num(1e-6);
            let whole = self.two(Two::Max, whole, small);
            // The edges may be the other way round.
            let zero = self.num(0.0);
            let is_back = self.two(Two::Less, across, zero);
            let back = self.one(One::Neg, whole);
            wide = self.select(is_back, back, whole);
        }
        let middle = self.add(low, across);
        let away = self.sub(at, middle);
        let twice = self.add(wide, wide);
        let part = self.div(away, twice);
        let part = self.add(part, half);
        let part = self.saturate(part);
        self.curve(part)
    }

    /// The share of noise that a pixel still shows.
    fn left(&mut self, place: [Id; 3]) -> (Id, Id) {
        let mut most = self.num(0.0);
        for input in place {
            let slopes = [0, 1, 2].map(|axis| self.slope(input, axis, true));
            let along = self.length(&slopes);
            most = self.two(Two::Max, most, along);
        }
        let width = self.input(WIDTH);
        let cells = self.mul(most, width);
        let [first, last] = FADES;
        let scale = self.num(-1.0 / (last - first));
        let part = self.mul(cells, scale);
        let shift = self.num(last / (last - first));
        let part = self.add(part, shift);
        let part = self.saturate(part);
        (self.curve(part), most)
    }

    /// The same program for what a pixel sees, instead of for one point. `is_skin` also softens what
    /// is decided with `<` or `step`: in a colour that is right, and a shape would leave its place.
    pub(crate) fn filter(&self, out: &mut Self, outputs: &[Id], is_skin: bool) -> Vec<Id> {
        let wanted = self.reached(outputs);
        let mut new = vec![0; self.ops.len()];
        for (old, op) in self.ops.iter().enumerate().filter(|(old, _)| wanted[*old]) {
            let at = |id: Id| new[id as usize];
            new[old] = match *op {
                Op::Const(_) | Op::Input(_) => out.push(*op),
                Op::One(op, a) => out.one(op, at(a)),
                Op::Two(Two::Less, a, b) if is_skin => {
                    let (a, b) = (at(a), at(b));
                    let away = out.sub(b, a);
                    let zero = out.num(0.0);
                    let slopes = [0, 1, 2].map(|axis| out.slope(away, axis, false));
                    if slopes == [zero; 3] && out.loss(away) == zero {
                        out.two(Two::Less, a, b)
                    } else {
                        out.smooth(zero, zero, away, true)
                    }
                }
                Op::Two(op, a, b) => out.two(op, at(a), at(b)),
                Op::Select(c, a, b) => {
                    let (c, a, b) = (at(c), at(a), at(b));
                    let is_hard = matches!(out.ops[c as usize], Op::Two(Two::Less, ..));
                    if is_skin && !is_hard && out.value(c).is_none() {
                        let across = out.sub(a, b);
                        let part = out.mul(c, across);
                        out.add(b, part)
                    } else {
                        out.select(c, a, b)
                    }
                }
                Op::Smooth(low, high, x) => out.smooth(at(low), at(high), at(x), true),
                Op::Noise(place, _) => {
                    let place = place.map(at);
                    let (left, dense) = out.left(place);
                    let id = out.push(Op::Noise(place, left));
                    out.dense.insert(id, dense);
                    id
                }
                Op::Cells(place, _) => {
                    let place = place.map(at);
                    let (left, dense) = out.left(place);
                    let id = out.push(Op::Cells(place, left));
                    out.dense.insert(id, dense);
                    id
                }
                Op::Hash(place) => out.push(Op::Hash(place.map(at))),
                Op::Part(of, index) => out.part(at(of), index),
            };
        }
        outputs.iter().map(|it| new[*it as usize]).collect()
    }

    /// The same work for the places of a box, seen with pixels of one width: without what is the same in
    /// all of it, such as noise too fine to be seen or the sides of a choice that nobody takes.
    pub(crate) fn within(
        &self,
        outputs: &[Id],
        width: f32,
        space: [[f32; 2]; 3],
    ) -> (Self, Vec<Id>) {
        let mut out = Self::default();
        let wanted = self.reached(outputs);
        let mut new = vec![0; self.ops.len()];
        let mut ranges = vec![[f32::NEG_INFINITY, f32::INFINITY]; self.ops.len()];
        for (old, op) in self.ops.iter().enumerate().filter(|(old, _)| wanted[*old]) {
            let range = range_of(*op, &ranges, &self.ops, (width, space));
            ranges[old] = range;
            let at = |id: Id| new[id as usize];
            let [low, high] = range;
            new[old] = match *op {
                _ if low == high && low.is_finite() => out.num(low),
                Op::Const(_) => out.push(*op),
                Op::Input(it) => out.push(Op::Input(it)),
                Op::One(op, a) => out.one(op, at(a)),
                Op::Two(op, a, b) => {
                    let ([al, ah], [bl, bh]) = (ranges[a as usize], ranges[b as usize]);
                    match op {
                        Two::Min if ah <= bl => at(a),
                        Two::Min if bh <= al => at(b),
                        Two::Max if al >= bh => at(a),
                        Two::Max if bl >= ah => at(b),
                        _ => out.two(op, at(a), at(b)),
                    }
                }
                Op::Select(c, a, b) => {
                    let [low, high] = ranges[c as usize];
                    if low > 0.5 {
                        at(a)
                    } else if high <= 0.5 {
                        at(b)
                    } else {
                        out.select(at(c), at(a), at(b))
                    }
                }
                Op::Smooth(a, b, c) => out.push(Op::Smooth(at(a), at(b), at(c))),
                Op::Noise(place, left) => out.push(Op::Noise(place.map(at), at(left))),
                Op::Cells(place, left) => out.push(Op::Cells(place.map(at), at(left))),
                Op::Hash(place) => out.push(Op::Hash(place.map(at))),
                Op::Part(of, index) => match out.ops[at(of) as usize] {
                    // Nothing is left of it.
                    Op::Noise(_, left) if out.is(left, 0.0) => out.num(0.0),
                    Op::Cells(_, left) if out.is(left, 0.0) && index < 9 => {
                        out.num(CELLS_MEAN[usize::from(index)])
                    }
                    _ => out.part(at(of), index),
                },
            };
        }
        let outputs = outputs.iter().map(|it| new[*it as usize]).collect();
        (out, outputs)
    }

    pub(crate) fn inputs_of(op: Op) -> impl Iterator<Item = Id> {
        let found = match op {
            Op::Const(_) | Op::Input(_) => [None; 4],
            Op::One(_, a) | Op::Part(a, _) => [Some(a), None, None, None],
            Op::Two(_, a, b) => [Some(a), Some(b), None, None],
            Op::Select(a, b, c) | Op::Smooth(a, b, c) | Op::Hash([a, b, c]) => {
                [Some(a), Some(b), Some(c), None]
            }
            Op::Noise([a, b, c], d) | Op::Cells([a, b, c], d) => {
                [Some(a), Some(b), Some(c), Some(d)]
            }
        };
        found.into_iter().flatten()
    }

    /// Which operations the outputs need.
    pub(crate) fn reached(&self, outputs: &[Id]) -> Vec<bool> {
        let mut wanted = vec![false; self.ops.len()];
        for output in outputs {
            wanted[*output as usize] = true;
        }
        for index in (0..self.ops.len()).rev() {
            if wanted[index] {
                for input in Self::inputs_of(self.ops[index]) {
                    wanted[input as usize] = true;
                }
            }
        }
        wanted
    }

    /// How many times it asks for noise.
    pub(crate) fn noises(&self, outputs: &[Id]) -> u32 {
        let wanted = self.reached(outputs);
        let found =
            self.ops.iter().zip(wanted).filter(|(op, it)| *it && matches!(op, Op::Noise(..)));
        found.count() as u32
    }

    /// About how many sums and products it takes besides noise.
    pub(crate) fn work(&self, outputs: &[Id]) -> u32 {
        let wanted = self.reached(outputs);
        let work = |op: &Op| match op {
            Op::Const(_) | Op::Input(_) | Op::Part(..) => 0,
            Op::One(One::Sqrt, _) => 2,
            Op::One(One::Sin | One::Cos | One::Exp | One::Log, _) => 4,
            Op::Two(Two::Pow | Two::Atan2, ..) => 8,
            Op::Hash(_) => 12,
            Op::Noise(..) => 0,
            Op::Cells(..) => 900,
            _ => 1,
        };
        self.ops.iter().zip(wanted).filter(|(_, it)| *it).map(|(op, _)| work(op)).sum()
    }
}

/// Between which numbers an operation stays while its place is in a box.
fn range_of(
    op: Op,
    ranges: &[[f32; 2]],
    ops: &[Op],
    (width, space): (f32, [[f32; 2]; 3]),
) -> [f32; 2] {
    const ANY: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];
    let at = |id: Id| ranges[id as usize];
    let both = |all: [f32; 4]| {
        if all.iter().any(|it| it.is_nan()) {
            return ANY;
        }
        [
            all.into_iter().fold(f32::INFINITY, f32::min),
            all.into_iter().fold(f32::NEG_INFINITY, f32::max),
        ]
    };
    // A little wider, because each sum is rounded.
    let wider = |[low, high]: [f32; 2]| {
        if low == high {
            return [low, high];
        }
        let more = (low.abs().max(high.abs())) * 1e-6;
        [low - more, high + more]
    };
    match op {
        Op::Const(bits) => [f32::from_bits(bits); 2],
        Op::Input(it) if it < WIDTH => space[usize::from(it)],
        Op::Input(WIDTH) => [width; 2],
        Op::Input(OPEN) => [0.0, 1.0],
        Op::Input(_) => [-1.0, 1.0],
        Op::One(op, a) => {
            let [low, high] = at(a);
            match op {
                One::Neg => [-high, -low],
                One::Abs if low >= 0.0 => [low, high],
                One::Abs if high <= 0.0 => [-high, -low],
                One::Abs => [0.0, high.max(-low)],
                One::Sin | One::Cos if low < high => [-1.0, 1.0],
                _ => wider([crate::run::one(op, low), crate::run::one(op, high)]),
            }
        }
        Op::Two(op, a, b) => {
            let ([al, ah], [bl, bh]) = (at(a), at(b));
            match op {
                Two::Add => wider([al + bl, ah + bh]),
                Two::Sub => wider([al - bh, ah - bl]),
                Two::Mul if a == b => {
                    let far = al.abs().max(ah.abs());
                    let near = if al <= 0.0 && ah >= 0.0 { 0.0 } else { al.abs().min(ah.abs()) };
                    wider([near * near, far * far])
                }
                Two::Mul => wider(both([al * bl, al * bh, ah * bl, ah * bh])),
                Two::Div if bl > 0.0 || bh < 0.0 => {
                    wider(both([al / bl, al / bh, ah / bl, ah / bh]))
                }
                Two::Div => ANY,
                Two::Min => [al.min(bl), ah.min(bh)],
                Two::Max => [al.max(bl), ah.max(bh)],
                Two::Pow if bl == bh && bl > 0.0 => {
                    wider([crate::run::two(op, al, bl), crate::run::two(op, ah, bl)])
                }
                Two::Pow => [0.0, f32::INFINITY],
                Two::Atan2 => [-3.2, 3.2],
                Two::Less if ah < bl => [1.0; 2],
                Two::Less if al >= bh => [0.0; 2],
                Two::Less => [0.0, 1.0],
            }
        }
        Op::Select(c, a, b) => {
            let ([low, high], [al, ah], [bl, bh]) = (at(c), at(a), at(b));
            if low > 0.5 {
                [al, ah]
            } else if high <= 0.5 {
                [bl, bh]
            } else {
                [al.min(bl), ah.max(bh)]
            }
        }
        Op::Hash(_) => [0.0, 1.0],
        Op::Part(of, index) => match ops[of as usize] {
            Op::Noise(place, left) => {
                let [least, most] = at(left);
                // No slope of the noise is steeper than this.
                let limit = if index == 0 { 1.3 } else { 4.5 };
                if index > 0 || most <= 0.0 {
                    return [-limit * most.max(0.0), limit * most.max(0.0)];
                }
                let place = place.map(at);
                let half = place.map(|[low, high]| (high - low) * 0.5);
                let far = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
                if far.is_nan() || far >= 0.5 {
                    return [-limit * most, limit * most];
                }
                let middle = crate::run::noise(place.map(|[low, high]| (low + high) * 0.5))[0];
                let low = (middle - far * 4.5).max(-limit);
                let high = (middle + far * 4.5).min(limit);
                both([low * least, low * most, high * least, high * most])
            }
            Op::Cells(place, left) => {
                if at(left)[1] <= 0.0 && index < 9 {
                    return [CELLS_MEAN[usize::from(index)]; 2];
                }
                match index {
                    0 => [0.0, 1.8],
                    1 => [0.0, 1.2],
                    2 => [0.0, 1.0],
                    3..9 => [-1.0, 1.0],
                    _ => {
                        let [low, high] = at(place[usize::from(index) - 9]);
                        [low - 1.8, high + 1.8]
                    }
                }
            }
            _ => ANY,
        },
        Op::Noise(..) | Op::Cells(..) | Op::Smooth(..) => ANY,
    }
}
