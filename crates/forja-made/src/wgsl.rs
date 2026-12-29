//! Writes a graph as WGSL.

use crate::graph::{Graph, INPUTS, Id, One, Op, Two};

/// The functions that what [`Writer`] gives needs before it.
pub(crate) const FUNCTIONS: &str = include_str!("made.wgsl");

/// A line for each operation, written the first time that something needs it.
pub(crate) struct Writer<'a> {
    graph: &'a Graph,
    inputs: [&'static str; INPUTS],
    written: Vec<bool>,
    pub(crate) text: String,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(graph: &'a Graph, inputs: [&'static str; INPUTS]) -> Self {
        Self { graph, inputs, written: vec![false; graph.ops.len()], text: String::new() }
    }

    /// Writes what `output` needs, and gives its name.
    pub(crate) fn write(&mut self, output: Id) -> String {
        let (graph, inputs) = (self.graph, self.inputs);
        let wanted = graph.reached(&[output]);
        let name = |id: Id| match graph.ops[id as usize] {
            Op::Const(bits) => number(f32::from_bits(bits)),
            Op::Input(it) => inputs[usize::from(it)].to_string(),
            Op::Part(of, part) => match graph.ops[of as usize] {
                Op::Noise(..) => format!("m{of}.{}", &"xyzw"[usize::from(part)..][..1]),
                _ => {
                    let row = &"abc"[usize::from(part / 4)..][..1];
                    format!("m{of}.{row}.{}", &"xyzw"[usize::from(part % 4)..][..1])
                }
            },
            _ => format!("m{id}"),
        };
        for (index, op) in graph.ops.iter().enumerate().filter(|(index, _)| wanted[*index]) {
            if std::mem::replace(&mut self.written[index], true) {
                continue;
            }
            let value = match *op {
                Op::Const(_) | Op::Input(_) | Op::Part(..) | Op::Smooth(..) => continue,
                Op::One(op, a) => {
                    let a = name(a);
                    match op {
                        One::Neg => format!("-{a}"),
                        One::Abs => format!("abs({a})"),
                        One::Floor => format!("floor({a})"),
                        One::Sqrt => format!("sqrt(max({a}, 0.0))"),
                        One::Sin => format!("sin({a})"),
                        One::Cos => format!("cos({a})"),
                        One::Exp => format!("exp({a})"),
                        One::Log => format!("log(max({a}, 1e-30))"),
                    }
                }
                Op::Two(op, a, b) => {
                    let (a, b) = (name(a), name(b));
                    match op {
                        Two::Add => format!("{a} + {b}"),
                        Two::Sub => format!("{a} - {b}"),
                        Two::Mul => format!("{a} * {b}"),
                        Two::Div => format!("{a} / {b}"),
                        Two::Min => format!("min({a}, {b})"),
                        Two::Max => format!("max({a}, {b})"),
                        Two::Pow => format!("pow(max({a}, 0.0), {b})"),
                        Two::Atan2 => format!("atan2({a}, {b})"),
                        Two::Less => format!("select(0.0, 1.0, {a} < {b})"),
                    }
                }
                Op::Select(c, a, b) => {
                    format!("select({}, {}, {} > 0.5)", name(b), name(a), name(c))
                }
                Op::Noise([x, y, z], left) => {
                    format!(
                        "made_noise(vec3f({}, {}, {}), {})",
                        name(x),
                        name(y),
                        name(z),
                        name(left)
                    )
                }
                Op::Cells([x, y, z], left) => {
                    format!(
                        "made_cells(vec3f({}, {}, {}), {})",
                        name(x),
                        name(y),
                        name(z),
                        name(left)
                    )
                }
                Op::Hash([x, y, z]) => {
                    format!("made_hash(vec3f({}, {}, {}))", name(x), name(y), name(z))
                }
            };
            self.text.push_str(&format!("    let m{index} = {value};\n"));
        }
        name(output)
    }
}

fn number(value: f32) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    // In parentheses, for a number below 0 after a minus.
    format!("({value:?})")
}
