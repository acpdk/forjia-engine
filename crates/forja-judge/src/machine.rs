use std::cell::RefCell;

/// Steps back in loops after which a formula stops, so that one that never ends does not stop the judge.
const MOST_TURNS: u32 = 1_000_000;

/// What a step does with the numbers at `a`, `b` and `c`. It leaves the answer at `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Least,
    Most,
    Power,
    Angle,
    Equal,
    Different,
    Less,
    LessOrEqual,
    AddWhole,
    SubtractWhole,
    MultiplyWhole,
    DivideWhole,
    DivideNatural,
    RemainderWhole,
    RemainderNatural,
    LeastWhole,
    LeastNatural,
    MostWhole,
    MostNatural,
    EqualBits,
    DifferentBits,
    LessWhole,
    LessNatural,
    LessOrEqualWhole,
    LessOrEqualNatural,
    And,
    Or,
    Exclusive,
    ShiftLeft,
    ShiftWhole,
    ShiftNatural,
    Negative,
    NegativeWhole,
    Absolute,
    AbsoluteWhole,
    Not,
    NotBits,
    Floor,
    Ceiling,
    Round,
    Truncate,
    Fraction,
    Root,
    Exponential,
    ExponentialOfTwo,
    Logarithm,
    LogarithmOfTwo,
    Sine,
    Cosine,
    Tangent,
    ArcSine,
    ArcCosine,
    ArcTangent,
    HyperbolicSine,
    HyperbolicCosine,
    HyperbolicTangent,
    Sign,
    ToWhole,
    ToNatural,
    FromWhole,
    FromNatural,
    IsNotZero,
    /// `a * b + c`.
    AddProduct,
    /// `b` if `a`, and `c` if not.
    Choose,
    /// Copies `b` numbers from `a`.
    Copy,
    /// Copies `c` numbers from `a` plus what is at `b`.
    Load,
    /// Copies `c` numbers from `a` to `to` plus what is at `b`.
    Store,
    /// Goes on at the step `to`.
    Jump,
    /// The same, if there is 0 at `a`.
    JumpUnless,
    /// The same, and leaves at `a` the step to come back to.
    Call,
    /// Goes on at the step that is at `a`.
    Return,
    /// How `a` changes from a pixel to the one on its right.
    ChangeAcross,
    /// The same to the one below.
    ChangeDown,
    /// Four numbers of an image: `a` has which one, whether it has exact pixels and where to look.
    ImageOfColors,
    ImageOfNumbers,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Step {
    pub(crate) act: Act,
    pub(crate) to: u32,
    pub(crate) a: u32,
    pub(crate) b: u32,
    pub(crate) c: u32,
}

/// Gives the four numbers of an image: whether it is one of colours, which one of them, whether it is read
/// with its exact pixels, and where.
pub(crate) type Images<'a> = &'a dyn Fn(bool, u32, bool, [f32; 2]) -> [f32; 4];

/// The steps of a function, and all the numbers that they use, each one in its own place.
#[derive(Debug)]
pub(crate) struct Formula {
    pub(crate) steps: Vec<Step>,
    /// All the places at the start, with what never changes.
    pub(crate) places: Vec<u32>,
    pub(crate) first: u32,
    /// Where each argument goes.
    pub(crate) arguments: Vec<u32>,
    pub(crate) answer: u32,
    /// Whether it asks how something changes between pixels.
    pub(crate) has_changes: bool,
}

/// What is known of the pixels beside: the numbers that [`Act::ChangeAcross`] and [`Act::ChangeDown`] asked
/// about, in order.
enum Pass<'a> {
    Beside(&'a mut Vec<f32>),
    Last(&'a [Vec<f32>; 2]),
}

thread_local! {
    static PLACES: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

impl Formula {
    /// Fills `answer` with what the function gives. `arguments` has them for a pixel, for the one on its right
    /// and for the one below; the last two are asked for only when they count.
    pub(crate) fn run(
        &self,
        arguments: impl Fn(usize) -> Vec<Vec<f32>>,
        images: Images<'_>,
        answer: &mut [f32],
    ) {
        PLACES.with_borrow_mut(|places| {
            let mut fill = |pixel: usize| {
                places.clear();
                places.extend_from_slice(&self.places);
                for (first, numbers) in self.arguments.iter().zip(arguments(pixel)) {
                    let room = &mut places[*first as usize..];
                    room.iter_mut().zip(numbers).for_each(|(place, it)| *place = it.to_bits());
                }
                std::mem::take(places)
            };
            let mut beside = [Vec::new(), Vec::new()];
            if self.has_changes {
                for (pixel, asked) in beside.iter_mut().enumerate() {
                    let mut own = fill(pixel + 1);
                    self.follow(&mut own, images, Pass::Beside(asked));
                }
            }
            let mut own = fill(0);
            self.follow(&mut own, images, Pass::Last(&beside));
            let found = &own[self.answer as usize..];
            answer.iter_mut().zip(found).for_each(|(to, it)| *to = f32::from_bits(*it));
            *places = own;
        });
    }

    fn follow(&self, places: &mut [u32], images: Images<'_>, mut pass: Pass<'_>) {
        let (mut next, mut turns, mut changes) = (self.first as usize, 0, 0_usize);
        while let Some(step) = self.steps.get(next) {
            next += 1;
            let Step { act, to, a, b, c } = *step;
            let [to, from] = [to as usize, a as usize];
            match act {
                Act::Copy => places.copy_within(from..from + b as usize, to),
                Act::Load => {
                    let from = from + places[b as usize] as usize;
                    places.copy_within(from..from + c as usize, to);
                }
                Act::Store => {
                    let to = to + places[b as usize] as usize;
                    places.copy_within(from..from + c as usize, to);
                }
                Act::Jump | Act::JumpUnless => {
                    if act == Act::Jump || places[from] == 0 {
                        turns += u32::from(to < next);
                        if turns > MOST_TURNS {
                            return;
                        }
                        next = to;
                    }
                }
                Act::Call => {
                    places[from] = next as u32;
                    next = to;
                }
                Act::Return => next = places[from] as usize,
                Act::ChangeAcross | Act::ChangeDown => {
                    let own = f32::from_bits(places[from]);
                    let change = match &mut pass {
                        Pass::Beside(asked) => {
                            asked.push(own);
                            0.0
                        }
                        Pass::Last(beside) => {
                            let beside = &beside[usize::from(act == Act::ChangeDown)];
                            beside.get(changes).map_or(0.0, |it| it - own)
                        }
                    };
                    changes += 1;
                    places[to] = change.to_bits();
                }
                Act::ImageOfColors | Act::ImageOfNumbers => {
                    let [image, is_exact, x, y] = std::array::from_fn(|it| places[from + it]);
                    let at = [x, y].map(f32::from_bits);
                    let found = images(act == Act::ImageOfColors, image, is_exact != 0, at);
                    places[to..to + 4].copy_from_slice(&found.map(f32::to_bits));
                }
                _ => {
                    // Those that need fewer numbers ask for the first place in the rest.
                    let from = [a, b, c].map(|it| places[it as usize]);
                    places[to] = compute(act, from);
                }
            }
        }
    }
}

// So that the choice of what to do is made only once for each step.
#[inline(always)]
fn compute(act: Act, [a, b, c]: [u32; 3]) -> u32 {
    let [x, y, z] = [a, b, c].map(f32::from_bits);
    let [i, j] = [a, b].map(|it| it as i32);
    let whole = |it: i32| it as u32;
    let number = match act {
        Act::Add => x + y,
        Act::Subtract => x - y,
        Act::Multiply => x * y,
        Act::Divide => x / y,
        Act::Remainder => x % y,
        Act::Least => x.min(y),
        Act::Most => x.max(y),
        Act::Power => x.powf(y),
        Act::Angle => x.atan2(y),
        Act::Negative => -x,
        Act::Absolute => x.abs(),
        Act::Floor => x.floor(),
        Act::Ceiling => x.ceil(),
        Act::Round => x.round_ties_even(),
        Act::Truncate => x.trunc(),
        Act::Fraction => x - x.floor(),
        Act::Root => x.sqrt(),
        Act::Exponential => x.exp(),
        Act::ExponentialOfTwo => x.exp2(),
        Act::Logarithm => x.ln(),
        Act::LogarithmOfTwo => x.log2(),
        Act::Sine => x.sin(),
        Act::Cosine => x.cos(),
        Act::Tangent => x.tan(),
        Act::ArcSine => x.asin(),
        Act::ArcCosine => x.acos(),
        Act::ArcTangent => x.atan(),
        Act::HyperbolicSine => x.sinh(),
        Act::HyperbolicCosine => x.cosh(),
        Act::HyperbolicTangent => x.tanh(),
        Act::Sign => f32::from(i8::from(x > 0.0) - i8::from(x < 0.0)),
        Act::FromWhole => i as f32,
        Act::FromNatural => a as f32,
        Act::AddProduct => x * y + z,
        Act::Equal => return u32::from(x == y),
        Act::Different => return u32::from(x != y),
        Act::Less => return u32::from(x < y),
        Act::LessOrEqual => return u32::from(x <= y),
        Act::ToWhole => return whole(x as i32),
        Act::ToNatural => return x as u32,
        Act::AddWhole => return a.wrapping_add(b),
        Act::SubtractWhole => return a.wrapping_sub(b),
        Act::MultiplyWhole => return a.wrapping_mul(b),
        // As WGSL says: what cannot be divided stays, and nothing remains.
        Act::DivideWhole => return whole(i.checked_div(j).unwrap_or(i)),
        Act::DivideNatural => return a.checked_div(b).unwrap_or(a),
        Act::RemainderWhole => return whole(i.checked_rem(j).unwrap_or(0)),
        Act::RemainderNatural => return a.checked_rem(b).unwrap_or(0),
        Act::LeastWhole => return whole(i.min(j)),
        Act::LeastNatural => return a.min(b),
        Act::MostWhole => return whole(i.max(j)),
        Act::MostNatural => return a.max(b),
        Act::EqualBits => return u32::from(a == b),
        Act::DifferentBits => return u32::from(a != b),
        Act::LessWhole => return u32::from(i < j),
        Act::LessNatural => return u32::from(a < b),
        Act::LessOrEqualWhole => return u32::from(i <= j),
        Act::LessOrEqualNatural => return u32::from(a <= b),
        Act::And => return a & b,
        Act::Or => return a | b,
        Act::Exclusive => return a ^ b,
        Act::ShiftLeft => return a.wrapping_shl(b),
        Act::ShiftWhole => return whole(i.wrapping_shr(b)),
        Act::ShiftNatural => return a.wrapping_shr(b),
        Act::NegativeWhole => return whole(i.wrapping_neg()),
        Act::AbsoluteWhole => return whole(i.wrapping_abs()),
        Act::Not => return u32::from(a == 0),
        Act::NotBits => return !a,
        Act::IsNotZero => return u32::from(x != 0.0),
        Act::Choose => return if a != 0 { b } else { c },
        Act::Copy
        | Act::Load
        | Act::Store
        | Act::Jump
        | Act::JumpUnless
        | Act::Call
        | Act::Return
        | Act::ChangeAcross
        | Act::ChangeDown
        | Act::ImageOfColors
        | Act::ImageOfNumbers => return a,
    };
    number.to_bits()
}
