use std::fmt::Write;

/// Steps of a formula; those that no output needs cost nothing and may be useful after a change.
const STEPS: usize = 22;
/// Every formula says two numbers.
pub(crate) const OUTPUTS: usize = 2;

/// Numbers at random, the same for the same seed.
pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub(crate) fn below(&mut self, limit: usize) -> usize {
        ((self.part() * limit as f32) as usize).min(limit - 1)
    }

    pub(crate) fn part(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1_u64 << 24) as f32
    }

    fn around_zero(&mut self) -> f32 {
        (self.part() + self.part() + self.part() - 1.5) * 1.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Input(usize),
    Step(usize),
    Number(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    Add,
    Subtract,
    Multiply,
    /// `a * b + c`, one instruction in every card.
    MultiplyAdd,
    Least,
    Most,
    Divide,
    Root,
    Power2,
}

const ALL: [Does; 9] = [
    Does::Add,
    Does::Subtract,
    Does::Multiply,
    Does::MultiplyAdd,
    Does::Least,
    Does::Most,
    Does::Divide,
    Does::Root,
    Does::Power2,
];

impl Does {
    fn takes(self) -> usize {
        match self {
            Self::Root | Self::Power2 => 1,
            Self::MultiplyAdd => 3,
            _ => 2,
        }
    }

    /// Instructions of a card, counting that it does a root, a power or a reciprocal four times slower.
    fn cost(self) -> usize {
        match self {
            Self::Root | Self::Power2 => 4,
            Self::Divide => 5,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug)]
struct Step {
    does: Does,
    from: [From; 3],
}

#[derive(Clone, Debug)]
pub(crate) struct Program {
    steps: Vec<Step>,
    outputs: [From; OUTPUTS],
}

impl Program {
    pub(crate) fn random(inputs: usize, random: &mut Random) -> Self {
        let steps = (0..STEPS).map(|at| Step {
            does: ALL[random.below(ALL.len())],
            from: std::array::from_fn(|_| any(at, inputs, random)),
        });
        let steps = steps.collect();
        Self { steps, outputs: std::array::from_fn(|_| From::Step(random.below(STEPS))) }
    }

    /// The form that Karis and Lazarov use, with their numbers for a start: four lines on the roughness.
    pub(crate) fn of_people() -> Self {
        let number = From::Number;
        let line = |by, plus| (Does::MultiplyAdd, [From::Input(0), number(by), number(plus)]);
        let steps = [
            line(-1.0, 1.0),
            line(-0.0275, 0.0425),
            line(-0.572, 1.04),
            line(-1.0, 1.0),
            (Does::Multiply, [From::Input(1), number(-9.28), number(0.0)]),
            (Does::Power2, [From::Step(4), number(0.0), number(0.0)]),
            (Does::Least, [From::Step(3), From::Step(5), number(0.0)]),
            (Does::MultiplyAdd, [From::Step(6), From::Step(0), From::Step(1)]),
            (Does::Subtract, [From::Step(2), From::Step(7), number(0.0)]),
        ];
        let mut all: Vec<Step> = steps.map(|(does, from)| Step { does, from }).into();
        all.resize(STEPS, all[0].clone());
        Self { steps: all, outputs: [From::Step(8), From::Step(7)] }
    }

    pub(crate) fn cross(&mut self, other: &Self, random: &mut Random) {
        let cut = random.below(STEPS);
        self.steps[cut..].clone_from_slice(&other.steps[cut..]);
        if random.below(2) == 0 {
            self.outputs[random.below(OUTPUTS)] = other.outputs[random.below(OUTPUTS)];
        }
    }

    pub(crate) fn change(&mut self, inputs: usize, random: &mut Random) {
        if random.below(12) == 0 {
            self.outputs[random.below(OUTPUTS)] = From::Step(random.below(STEPS));
            return;
        }
        // Mostly a step that counts.
        let used = self.used();
        let live: Vec<usize> = (0..STEPS).filter(|it| used[*it]).collect();
        let at = if live.is_empty() || random.below(4) == 0 {
            random.below(STEPS)
        } else {
            live[random.below(live.len())]
        };
        let step = &mut self.steps[at];
        if random.below(3) == 0 {
            step.does = ALL[random.below(ALL.len())];
        } else {
            step.from[random.below(step.does.takes())] = any(at, inputs, random);
        }
    }

    fn used(&self) -> [bool; STEPS] {
        let mut used = [false; STEPS];
        for output in self.outputs {
            if let From::Step(at) = output {
                used[at] = true;
            }
        }
        for at in (0..STEPS).rev() {
            if used[at] {
                let step = &self.steps[at];
                for from in &step.from[..step.does.takes()] {
                    if let From::Step(before) = from {
                        used[*before] = true;
                    }
                }
            }
        }
        used
    }

    pub(crate) fn cost(&self) -> usize {
        let used = self.used();
        self.steps.iter().zip(used).filter(|it| it.1).map(|it| it.0.does.cost()).sum()
    }

    /// The numbers of the steps that count.
    pub(crate) fn numbers(&mut self) -> Vec<&mut f32> {
        let used = self.used();
        let steps = self.steps.iter_mut().zip(used).filter(|it| it.1);
        let from = steps.flat_map(|(step, _)| {
            let takes = step.does.takes();
            step.from[..takes].iter_mut()
        });
        from.filter_map(|it| if let From::Number(it) = it { Some(it) } else { None }).collect()
    }

    /// What it says for each place, whose inputs are given one after another.
    pub(crate) fn run(&self, inputs: &[Vec<f32>]) -> [Vec<f32>; OUTPUTS] {
        const LANES: usize = 64;
        let count = inputs[0].len();
        let used = self.used();
        let mut out: [Vec<f32>; OUTPUTS] = std::array::from_fn(|_| Vec::with_capacity(count));
        let mut kept = [[0.0_f32; LANES]; STEPS];
        for start in (0..count).step_by(LANES) {
            let many = LANES.min(count - start);
            let read = |from: From, kept: &[[f32; LANES]; STEPS]| match from {
                From::Step(at) => kept[at],
                From::Number(it) => [it; LANES],
                From::Input(at) => {
                    let mut lanes = [0.0; LANES];
                    lanes[..many].copy_from_slice(&inputs[at][start..start + many]);
                    lanes
                }
            };
            for at in (0..STEPS).filter(|it| used[*it]) {
                let step = &self.steps[at];
                let [a, b, c] = step.from.map(|it| match it {
                    // A step may name a later one only in a place that it does not take.
                    From::Step(before) if before >= at => [0.0; LANES],
                    it => read(it, &kept),
                });
                kept[at] = match step.does {
                    Does::Add => each(&a, &b, &c, |a, b, _| a + b),
                    Does::Subtract => each(&a, &b, &c, |a, b, _| a - b),
                    Does::Multiply => each(&a, &b, &c, |a, b, _| a * b),
                    Does::MultiplyAdd => each(&a, &b, &c, |a, b, c| a * b + c),
                    Does::Least => each(&a, &b, &c, |a, b, _| a.min(b)),
                    Does::Most => each(&a, &b, &c, |a, b, _| a.max(b)),
                    Does::Divide => each(&a, &b, &c, |a, b, _| a / b),
                    Does::Root => each(&a, &b, &c, |a, _, _| a.sqrt()),
                    Does::Power2 => each(&a, &b, &c, |a, _, _| power2(a)),
                };
            }
            for (out, from) in out.iter_mut().zip(self.outputs) {
                out.extend_from_slice(&read(from, &kept)[..many]);
            }
        }
        out
    }

    pub(crate) fn to_wgsl(&self, names: &[&str]) -> String {
        let used = self.used();
        let name = |from: &From| match from {
            From::Input(at) => names[*at].to_string(),
            From::Step(at) => format!("s{at}"),
            From::Number(it) => format!("{it:.4}"),
        };
        let mut text = String::new();
        for (at, step) in self.steps.iter().enumerate().filter(|it| used[it.0]) {
            let [a, b, c] = step.from.each_ref().map(name);
            let says = match step.does {
                Does::Add => format!("{a} + {b}"),
                Does::Subtract => format!("{a} - {b}"),
                Does::Multiply => format!("{a} * {b}"),
                Does::MultiplyAdd => format!("{a} * {b} + {c}"),
                Does::Least => format!("min({a}, {b})"),
                Does::Most => format!("max({a}, {b})"),
                Does::Divide => format!("{a} / {b}"),
                Does::Root => format!("sqrt({a})"),
                Does::Power2 => format!("exp2({a})"),
            };
            writeln!(text, "    let s{at} = {says};").unwrap();
        }
        let [a, b] = self.outputs.each_ref().map(name);
        write!(text, "    return vec2f({a}, {b});").unwrap();
        text
    }
}

/// Not a pointer to a function, so that several places are computed at once.
#[inline(always)]
fn each<const N: usize>(
    a: &[f32; N],
    b: &[f32; N],
    c: &[f32; N],
    does: impl Fn(f32, f32, f32) -> f32,
) -> [f32; N] {
    let mut found = [0.0; N];
    for lane in 0..N {
        found[lane] = does(a[lane], b[lane], c[lane]);
    }
    found
}

/// Two to a power, right to 1 part in 100000, without a call that would stop `each`.
#[inline(always)]
fn power2(it: f32) -> f32 {
    let it = it.clamp(-120.0, 120.0) + 128.0;
    let whole = it as i32;
    let part = it - whole as f32;
    let rest = 0.009_618_13 * part + 0.055_504_1;
    let rest = ((rest * part + 0.240_226_5) * part + std::f32::consts::LN_2) * part + 1.0;
    let rest = rest + 0.001_48 * part * part * part * part * part;
    f32::from_bits(((whole - 1) << 23) as u32) * rest
}

fn any(before: usize, inputs: usize, random: &mut Random) -> From {
    match random.below(10) {
        0..4 if before > 0 => From::Step(random.below(before)),
        4..7 => From::Number(random.around_zero()),
        _ => From::Input(random.below(inputs)),
    }
}
