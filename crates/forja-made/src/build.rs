//! Follows a program once and writes down every operation that it does, as a [`Graph`]. Functions,
//! loops and choices are gone after it.

use std::collections::BTreeMap;

use crate::MadeError;
use crate::graph::{Graph, Id, One, Op, Two};
use crate::syntax::{Expr, File, Function, Line, Statement, parse};

/// Most operations of a file, so that none keeps the computer busy for too long.
const MAX_OPS: usize = 60_000;
const MAX_TURNS: usize = 256;
const MAX_CALLS: usize = 32;

#[derive(Clone, Debug)]
pub(crate) enum Value {
    /// From 1 to 4 numbers.
    Numbers(Vec<Id>),
    Parts(Vec<(&'static str, Value)>),
}

type Read<T> = Result<T, MadeError>;
type Names = Vec<(String, Value)>;

pub(crate) struct Builder {
    pub(crate) graph: Graph,
    functions: BTreeMap<(String, usize), Function>,
    constants: Names,
    calls: usize,
}

/// What a function has given so far, and whether it has.
struct Given {
    value: Option<Value>,
    done: Id,
}

impl Builder {
    pub(crate) fn new(text: &str, seed: f32) -> Read<Self> {
        let prelude = parse(include_str!("prelude.made"))?;
        let file = parse(text)?;
        let mut graph = Graph::default();
        let (seed, pi) = (graph.num(seed), graph.num(std::f32::consts::PI));
        let constants = vec![
            ("seed".to_string(), Value::Numbers(vec![seed])),
            ("PI".to_string(), Value::Numbers(vec![pi])),
        ];
        let mut builder = Self { graph, functions: BTreeMap::new(), constants, calls: 0 };
        for it in prelude.functions {
            builder.functions.insert((it.name.clone(), it.inputs.len()), it);
        }
        builder.add(file)?;
        Ok(builder)
    }

    fn add(&mut self, file: File) -> Read<()> {
        for it in file.functions {
            self.functions.insert((it.name.clone(), it.inputs.len()), it);
        }
        for (name, value, _) in file.constants {
            let value = self.expr(&value, &mut Vec::new())?;
            self.constants.push((name, value));
        }
        Ok(())
    }

    /// The line and how many inputs a function of the file takes.
    pub(crate) fn find(&self, name: &str) -> Option<(Line, usize)> {
        let mut found = self.functions.iter().filter(|((it, _), _)| it == name);
        found.next().map(|((_, count), it)| (it.line, *count))
    }

    pub(crate) fn call(&mut self, name: &str, inputs: Vec<Value>, line: Line) -> Read<Value> {
        let Some(function) = self.functions.get(&(name.to_string(), inputs.len())) else {
            let known = self.functions.keys().filter(|it| it.0 == name).map(|it| it.1);
            let known: Vec<_> = known.map(|it| it.to_string()).collect();
            let (what, fix) = if known.is_empty() {
                (format!("`{name}` does not exist"), "Write it as a `fn`, or use another.")
            } else {
                let known = known.join(" or ");
                (format!("`{name}` takes {known} inputs"), "Give it as many as it takes.")
            };
            return Err(MadeError::at(line, what, fix));
        };
        let function = function.clone();
        self.calls += 1;
        if self.calls > MAX_CALLS {
            return Err(MadeError::at(line, format!("`{name}` calls itself"), "Use a `for`."));
        }
        let mut names: Names = function.inputs.into_iter().zip(inputs).collect();
        let done = self.graph.num(0.0);
        let mut given = Given { value: None, done };
        self.body(&function.body, &mut names, &mut given)?;
        self.calls -= 1;
        given.value.ok_or_else(|| {
            MadeError::at(function.line, format!("`{name}` returns nothing"), "Add a `return`.")
        })
    }

    fn body(&mut self, body: &[Statement], names: &mut Names, given: &mut Given) -> Read<()> {
        let outside = names.len();
        for statement in body {
            if self.graph.value(given.done) == Some(1.0) {
                break;
            }
            self.statement(statement, names, given)?;
        }
        names.truncate(outside);
        Ok(())
    }

    fn statement(&mut self, it: &Statement, names: &mut Names, given: &mut Given) -> Read<()> {
        match it {
            Statement::Let(name, value) => {
                let value = self.expr(value, names)?;
                names.push((name.clone(), value));
            }
            Statement::Set(name, part, how, value, line) => {
                let mut value = self.expr(value, names)?;
                let index = names.iter().rposition(|it| it.0 == *name).ok_or_else(|| {
                    MadeError::at(*line, format!("`{name}` does not exist"), "Add `var` to it.")
                })?;
                let mut whole = names[index].1.clone();
                if let Some(part) = part {
                    let old = self.part(&whole, part, *line)?;
                    if let Some(how) = how {
                        value = self.binary(how, old, value, *line)?;
                    }
                    let places = places(part, *line)?;
                    let (Value::Numbers(whole), Value::Numbers(numbers)) = (&mut whole, &value)
                    else {
                        let fix = "Use a number or a vector.";
                        return Err(MadeError::at(*line, "a part must be a number", fix));
                    };
                    for (turn, place) in places.iter().enumerate() {
                        whole[*place] = numbers[turn.min(numbers.len() - 1)];
                    }
                    value = Value::Numbers(whole.clone());
                } else if let Some(how) = how {
                    value = self.binary(how, whole, value, *line)?;
                }
                names[index].1 = value;
            }
            Statement::Return(value) => {
                let value = self.expr(value, names)?;
                let value = match given.value.take() {
                    Some(old) => self.choose(given.done, old, value)?,
                    None => value,
                };
                given.value = Some(value);
                given.done = self.graph.num(1.0);
            }
            Statement::If(condition, then, other, line) => {
                let condition = self.number(condition, names)?;
                if let Some(known) = self.graph.value(condition) {
                    let body = if known > 0.5 { then } else { other };
                    return self.body(body, names, given);
                }
                let mut other_names = names.clone();
                let mut other_given = Given { value: given.value.clone(), done: given.done };
                self.body(then, names, given)?;
                self.body(other, &mut other_names, &mut other_given)?;
                for (it, other) in names.iter_mut().zip(other_names) {
                    if !same(&it.1, &other.1) {
                        it.1 =
                            self.choose(condition, it.1.clone(), other.1).map_err(|mut it| {
                                it.line.get_or_insert(*line);
                                it
                            })?;
                    }
                }
                given.value = match (given.value.take(), other_given.value) {
                    (Some(a), Some(b)) => Some(self.choose(condition, a, b)?),
                    (a, b) => a.or(b),
                };
                given.done = self.graph.select(condition, given.done, other_given.done);
            }
            Statement::For(first, condition, step, body, line) => {
                let outside = names.len();
                self.statement(first, names, given)?;
                for turn in 0.. {
                    let goes_on = self.number(condition, names)?;
                    let Some(goes_on) = self.graph.value(goes_on) else {
                        return Err(MadeError::at(
                            *line,
                            "the number of turns of this `for` depends on the place",
                            "Use a fixed number of turns, and `select` inside.",
                        ));
                    };
                    if goes_on < 0.5 {
                        break;
                    }
                    if turn >= MAX_TURNS {
                        let what = format!("this `for` takes more than {MAX_TURNS} turns");
                        let fix = "Repeat space with `floor` or `cells`, not with a loop.";
                        return Err(MadeError::at(*line, what, fix));
                    }
                    self.body(body, names, given)?;
                    self.statement(step, names, given)?;
                }
                names.truncate(outside);
            }
        }
        Ok(())
    }

    fn choose(&mut self, condition: Id, yes: Value, no: Value) -> Read<Value> {
        match (yes, no) {
            (Value::Numbers(a), Value::Numbers(b)) if a.len() == b.len() => {
                let pairs = a.into_iter().zip(b);
                Ok(Value::Numbers(pairs.map(|(a, b)| self.graph.select(condition, a, b)).collect()))
            }
            (Value::Parts(a), Value::Parts(b)) if a.len() == b.len() => {
                let pairs = a.into_iter().zip(b);
                let parts =
                    pairs.map(|((name, a), (_, b))| Ok((name, self.choose(condition, a, b)?)));
                Ok(Value::Parts(parts.collect::<Read<_>>()?))
            }
            _ => Err(MadeError {
                line: None,
                message: "both sides of a choice have to be of the same type".into(),
                fix: "Make both a number, or both a vector of the same size.".into(),
            }),
        }
    }

    fn number(&mut self, expr: &Expr, names: &mut Names) -> Read<Id> {
        match self.expr(expr, names)? {
            Value::Numbers(it) if it.len() == 1 => Ok(it[0]),
            _ => Err(MadeError {
                line: None,
                message: "expected one number, and found a vector".into(),
                fix: "Take one of its parts, as in `v.x`.".into(),
            }),
        }
    }

    fn expr(&mut self, expr: &Expr, names: &mut Names) -> Read<Value> {
        if self.graph.ops.len() > MAX_OPS {
            return Err(MadeError {
                line: None,
                message: format!("the file does more than {MAX_OPS} operations"),
                fix: "Use fewer turns in its loops, and `floor` or `cells` to repeat things."
                    .into(),
            });
        }
        match expr {
            Expr::Number(it) => Ok(Value::Numbers(vec![self.graph.num(*it)])),
            Expr::Name(name, line) => {
                if matches!(name.as_str(), "true" | "false") {
                    let it = f32::from(u8::from(name == "true"));
                    return Ok(Value::Numbers(vec![self.graph.num(it)]));
                }
                let found = names.iter().rev().chain(self.constants.iter().rev());
                let found = found.into_iter().find(|it| it.0 == *name).map(|it| it.1.clone());
                found.ok_or_else(|| {
                    let fix = "Give it a value before, with `let`.";
                    MadeError::at(*line, format!("`{name}` does not exist"), fix)
                })
            }
            Expr::Part(of, part, line) => {
                let of = self.expr(of, names)?;
                self.part(&of, part, *line)
            }
            Expr::Unary(sign, it, line) => {
                let Value::Numbers(it) = self.expr(it, names)? else {
                    return Err(MadeError::at(*line, "this has no opposite", "Use a number."));
                };
                let one = self.graph.num(1.0);
                let each = it.into_iter().map(|it| match sign {
                    '-' => self.graph.one(One::Neg, it),
                    _ => self.graph.sub(one, it),
                });
                Ok(Value::Numbers(each.collect()))
            }
            Expr::Binary(sign, a, b, line) => {
                let a = self.expr(a, names)?;
                let b = self.expr(b, names)?;
                self.binary(sign, a, b, *line)
            }
            Expr::Call(name, inputs, line) => {
                let inputs =
                    inputs.iter().map(|it| self.expr(it, names)).collect::<Read<Vec<_>>>()?;
                let is_own = self.functions.contains_key(&(name.clone(), inputs.len()));
                let result = if is_own {
                    self.call(name, inputs, *line)
                } else {
                    self.given(name, inputs, *line)
                };
                result.map_err(|mut it| {
                    it.line.get_or_insert(*line);
                    it
                })
            }
        }
    }

    fn part(&mut self, of: &Value, part: &str, line: Line) -> Read<Value> {
        match of {
            Value::Parts(parts) => {
                let found = parts.iter().find(|it| it.0 == part).map(|it| it.1.clone());
                found.ok_or_else(|| {
                    let names: Vec<_> = parts.iter().map(|it| it.0).collect();
                    let fix = format!("It has {}.", names.join(", "));
                    MadeError::at(line, format!("there is no `.{part}`"), fix)
                })
            }
            Value::Numbers(it) => {
                let places = places(part, line)?;
                let found = places.iter().map(|at| it.get(*at).copied()).collect::<Option<_>>();
                found.map(Value::Numbers).ok_or_else(|| {
                    let what = format!("`.{part}` of something with {} numbers", it.len());
                    MadeError::at(line, what, "Use the parts that it has.")
                })
            }
        }
    }

    fn binary(&mut self, sign: &str, a: Value, b: Value, line: Line) -> Read<Value> {
        let (Value::Numbers(a), Value::Numbers(b)) = (a, b) else {
            return Err(MadeError::at(line, "this is not a number", "Take one of its parts."));
        };
        let g = &mut self.graph;
        let each = |a, b| match sign {
            "+" => g.add(a, b),
            "-" => g.sub(a, b),
            "*" => g.mul(a, b),
            "/" => g.div(a, b),
            "%" => {
                // As WGSL: the sign of the first.
                let part = g.div(a, b);
                let whole = trunc(g, part);
                let whole = g.mul(whole, b);
                g.sub(a, whole)
            }
            "<" => g.two(Two::Less, a, b),
            ">" => g.two(Two::Less, b, a),
            "<=" => {
                let more = g.two(Two::Less, b, a);
                not(g, more)
            }
            ">=" => {
                let less = g.two(Two::Less, a, b);
                not(g, less)
            }
            "==" | "!=" => {
                let (less, more) = (g.two(Two::Less, a, b), g.two(Two::Less, b, a));
                let differ = g.two(Two::Max, less, more);
                if sign == "==" { not(g, differ) } else { differ }
            }
            "&&" => g.two(Two::Min, a, b),
            _ => g.two(Two::Max, a, b),
        };
        zip(&a, &b, each).ok_or_else(|| {
            let what = format!("`{sign}` between {} and {} numbers", a.len(), b.len());
            MadeError::at(line, what, "Use two of the same size, or one number.")
        })
    }

    /// The functions that are not written in the language.
    fn given(&mut self, name: &str, inputs: Vec<Value>, line: Line) -> Read<Value> {
        let count = inputs.len();
        let numbers = |it: Value| match it {
            Value::Numbers(it) => Ok(it),
            Value::Parts(_) => {
                let fix = "Take one of its parts.";
                Err(MadeError::at(line, format!("`{name}` needs numbers"), fix))
            }
        };
        if name == "Skin" {
            let mut inputs = inputs.into_iter();
            let all = (inputs.next(), inputs.next(), inputs.next());
            let (Some(color), Some(roughness), metal) = all else {
                let fix = "Write `Skin(color, roughness)` or `Skin(color, roughness, metal)`.";
                return Err(MadeError::at(line, "`Skin` needs a colour and a roughness", fix));
            };
            let metal = metal.unwrap_or(Value::Numbers(vec![self.graph.num(0.0)]));
            return Ok(Value::Parts(vec![
                ("color", color),
                ("roughness", roughness),
                ("metal", metal),
            ]));
        }
        let mut inputs = inputs.into_iter().map(numbers).collect::<Read<Vec<_>>>()?;
        let wrong = || {
            let fix = "Look at the guide for what it takes.";
            MadeError::at(line, format!("`{name}` cannot take these inputs"), fix)
        };
        if let Some(size) =
            name.strip_prefix("vec").and_then(|it| it.trim_end_matches('f').parse::<usize>().ok())
        {
            let mut all: Vec<Id> = inputs.into_iter().flatten().collect();
            if all.is_empty() {
                all.push(self.graph.num(0.0));
            }
            if all.len() == 1 {
                all = vec![all[0]; size];
            }
            return if all.len() == size && size <= 4 {
                Ok(Value::Numbers(all))
            } else {
                let what = format!("`{name}` with {} numbers", all.len());
                Err(MadeError::at(line, what, "Give it as many as it has, or one for all."))
            };
        }
        let g = &mut self.graph;
        let zero = g.num(0.0);
        let one = g.num(1.0);
        if matches!(name, "noise" | "cells" | "hash") {
            let place = inputs.pop().filter(|_| count == 1).ok_or_else(wrong)?;
            let part = |at: usize| place.get(at).copied().unwrap_or(zero);
            let place = [part(0), part(1), part(2)];
            if name == "hash" {
                let known = place.map(|it| g.value(it));
                let it = match known {
                    [Some(x), Some(y), Some(z)] => g.num(crate::run::hash([x, y, z])),
                    _ => g.push(Op::Hash(place)),
                };
                return Ok(Value::Numbers(vec![it]));
            }
            if name == "noise" {
                let noise = g.push(Op::Noise(place, one));
                return Ok(Value::Numbers(vec![g.part(noise, 0)]));
            }
            let cells = g.push(Op::Cells(place, one));
            let mut part = |at| g.part(cells, at);
            return Ok(Value::Parts(vec![
                ("dist", Value::Numbers(vec![part(0)])),
                ("edge", Value::Numbers(vec![part(1)])),
                ("id", Value::Numbers(vec![part(2)])),
                ("at", Value::Numbers(vec![part(9), part(10), part(11)])),
            ]));
        }
        if name == "rgb" {
            let code = inputs.first().and_then(|it| g.value(it[0])).ok_or_else(wrong)? as u32;
            let channel = |from: u32| ((code >> from) & 255) as f32 / 255.0;
            return Ok(Value::Numbers([16, 8, 0].map(|it| g.num(channel(it))).to_vec()));
        }
        if name == "outline" {
            let is_flat = inputs.iter().all(|it| it.len() == 2);
            let [at, points @ ..] = &inputs[..] else { return Err(wrong()) };
            if !is_flat || points.len() < 3 {
                let fix = "Write `outline(q, a, b, c, ...)`, with `vec2f` in all of them.";
                return Err(MadeError::at(
                    line,
                    "`outline` needs a place and 3 points or more",
                    fix,
                ));
            }
            return Ok(Value::Numbers(vec![outline(g, at, points)]));
        }
        if name == "tube" {
            // The last one is how thick it is, and all the others are where it goes.
            let [at, points @ .., thick] = &inputs[..] else { return Err(wrong()) };
            let is_solid = at.len() == 3 && points.iter().all(|it| it.len() == 3);
            if !is_solid || points.len() < 2 || thick.len() != 1 {
                let fix =
                    "Write `tube(p, a, b, c, ..., radius)`, with `vec3f` in all but the last.";
                return Err(MadeError::at(line, "`tube` needs a place, points and a radius", fix));
            }
            return Ok(Value::Numbers(vec![tube(g, at, points, thick[0])]));
        }
        match (name, &inputs[..]) {
            ("f32" | "i32" | "u32", [a]) if a.len() == 1 => {
                let it = if name == "f32" { a[0] } else { trunc(g, a[0]) };
                return Ok(Value::Numbers(vec![it]));
            }
            ("length", [a]) => return Ok(Value::Numbers(vec![length(g, a)])),
            ("distance", [a, b]) if a.len() == b.len() => {
                let away: Vec<_> = a.iter().zip(b).map(|(a, b)| g.sub(*a, *b)).collect();
                return Ok(Value::Numbers(vec![length(g, &away)]));
            }
            ("dot", [a, b]) if a.len() == b.len() => {
                return Ok(Value::Numbers(vec![dot(g, a, b)]));
            }
            ("normalize", [a]) => {
                let long = length(g, a);
                let small = g.num(1e-9);
                let long = g.two(Two::Max, long, small);
                return Ok(Value::Numbers(a.iter().map(|it| g.div(*it, long)).collect()));
            }
            ("cross", [a, b]) if a.len() == 3 && b.len() == 3 => {
                let mut part = |i: usize, j: usize| {
                    let (x, y) = (g.mul(a[i], b[j]), g.mul(a[j], b[i]));
                    g.sub(x, y)
                };
                return Ok(Value::Numbers(vec![part(1, 2), part(2, 0), part(0, 1)]));
            }
            ("any" | "all", [a]) => {
                let op = if name == "any" { Two::Max } else { Two::Min };
                let mut it = a[0];
                for other in &a[1..] {
                    it = g.two(op, it, *other);
                }
                return Ok(Value::Numbers(vec![it]));
            }
            _ => {}
        }
        let size = inputs.iter().map(Vec::len).max().unwrap_or(0);
        if size == 0 || inputs.iter().any(|it| it.len() != 1 && it.len() != size) {
            return Err(wrong());
        }
        let mut out = Vec::new();
        for lane in 0..size {
            let it = |index: usize| inputs[index][lane.min(inputs[index].len() - 1)];
            let made = match (name, count) {
                ("abs", 1) => g.one(One::Abs, it(0)),
                ("floor", 1) => g.one(One::Floor, it(0)),
                ("ceil", 1) => {
                    let it = g.one(One::Neg, it(0));
                    let it = g.one(One::Floor, it);
                    g.one(One::Neg, it)
                }
                ("round", 1) => {
                    let half = g.num(0.5);
                    let it = g.add(it(0), half);
                    g.one(One::Floor, it)
                }
                ("trunc", 1) => trunc(g, it(0)),
                ("fract", 1) => {
                    let whole = g.one(One::Floor, it(0));
                    g.sub(it(0), whole)
                }
                ("sqrt", 1) => g.one(One::Sqrt, it(0)),
                ("inverseSqrt", 1) => {
                    let it = g.one(One::Sqrt, it(0));
                    g.div(one, it)
                }
                ("sin", 1) => g.one(One::Sin, it(0)),
                ("cos", 1) => g.one(One::Cos, it(0)),
                ("tan", 1) => {
                    let (s, c) = (g.one(One::Sin, it(0)), g.one(One::Cos, it(0)));
                    g.div(s, c)
                }
                ("atan", 1) => g.two(Two::Atan2, it(0), one),
                ("exp", 1) => g.one(One::Exp, it(0)),
                ("exp2", 1) => {
                    let two = g.num(std::f32::consts::LN_2);
                    let it = g.mul(it(0), two);
                    g.one(One::Exp, it)
                }
                ("log", 1) => g.one(One::Log, it(0)),
                ("log2", 1) => {
                    let it = g.one(One::Log, it(0));
                    let two = g.num(std::f32::consts::LOG2_E);
                    g.mul(it, two)
                }
                ("sign", 1) => {
                    let (more, less) =
                        (g.two(Two::Less, zero, it(0)), g.two(Two::Less, it(0), zero));
                    g.sub(more, less)
                }
                ("saturate", 1) => g.saturate(it(0)),
                ("radians", 1) => {
                    let part = g.num(std::f32::consts::PI / 180.0);
                    g.mul(it(0), part)
                }
                ("degrees", 1) => {
                    let part = g.num(180.0 / std::f32::consts::PI);
                    g.mul(it(0), part)
                }
                ("min", 2) => g.two(Two::Min, it(0), it(1)),
                ("max", 2) => g.two(Two::Max, it(0), it(1)),
                ("pow", 2) => g.two(Two::Pow, it(0), it(1)),
                ("atan2", 2) => g.two(Two::Atan2, it(0), it(1)),
                ("step", 2) => {
                    let less = g.two(Two::Less, it(1), it(0));
                    not(g, less)
                }
                ("mod", 2) => {
                    let part = g.div(it(0), it(1));
                    let whole = g.one(One::Floor, part);
                    let whole = g.mul(whole, it(1));
                    g.sub(it(0), whole)
                }
                ("clamp", 3) => {
                    let it0 = g.two(Two::Max, it(0), it(1));
                    g.two(Two::Min, it0, it(2))
                }
                ("mix", 3) => {
                    let away = g.sub(it(1), it(0));
                    let part = g.mul(away, it(2));
                    g.add(it(0), part)
                }
                ("smoothstep", 3) => g.push(Op::Smooth(it(0), it(1), it(2))),
                ("select", 3) => g.select(it(2), it(1), it(0)),
                _ => {
                    let what = format!("`{name}` does not exist, or takes other inputs");
                    let fix = "Write it as a `fn`, or use another.";
                    return Err(MadeError::at(line, what, fix));
                }
            };
            out.push(made);
        }
        Ok(Value::Numbers(out))
    }
}

/// Metres to the border of a flat shape with these corners, negative inside.
fn outline(g: &mut Graph, at: &[Id], points: &[Vec<Id>]) -> Id {
    let (zero, one) = (g.num(0.0), g.num(1.0));
    let mut nearest = g.num(1e12);
    let mut side = one;
    let mut before = &points[points.len() - 1];
    for point in points {
        let edge = [g.sub(before[0], point[0]), g.sub(before[1], point[1])];
        let away = [g.sub(at[0], point[0]), g.sub(at[1], point[1])];
        let long = dot(g, &edge, &edge);
        let along = dot(g, &away, &edge);
        let part = g.div(along, long);
        let part = g.saturate(part);
        let off = [0, 1].map(|axis| {
            let it = g.mul(edge[axis], part);
            g.sub(away[axis], it)
        });
        let far = dot(g, &off, &off);
        nearest = g.two(Two::Min, nearest, far);
        // Each edge that a line to one side crosses goes in or out.
        let above = g.two(Two::Less, at[1], point[1]);
        let above_before = g.two(Two::Less, at[1], before[1]);
        let (x, y) = (g.mul(edge[0], away[1]), g.mul(edge[1], away[0]));
        let is_left = g.two(Two::Less, y, x);
        let goes_down = not(g, above);
        let down = g.two(Two::Min, goes_down, above_before);
        let is_right = not(g, is_left);
        let down = g.two(Two::Min, down, is_right);
        let goes_up = not(g, above_before);
        let up = g.two(Two::Min, above, goes_up);
        let up = g.two(Two::Min, up, is_left);
        let crosses = g.two(Two::Max, down, up);
        let turned = g.one(One::Neg, side);
        side = g.select(crosses, turned, side);
        before = point;
    }
    let far = g.one(One::Sqrt, nearest);
    let is_in = g.two(Two::Less, side, zero);
    let inside = g.one(One::Neg, far);
    g.select(is_in, inside, far)
}

/// Pieces of each curve between two points of a tube.
const TUBE_PIECES: usize = 5;

/// Metres to a round tube that goes smoothly through these points.
fn tube(g: &mut Graph, at: &[Id], points: &[Vec<Id>], thick: Id) -> Id {
    let known = |g: &Graph, it: &Vec<Id>| -> Option<Vec<f32>> {
        it.iter().map(|it| g.value(*it)).collect()
    };
    let numbers: Option<Vec<_>> = points.iter().map(|it| known(g, it)).collect();
    // The curve of Catmull and Rom, when the points are known while the file is read.
    let path: Vec<Vec<Id>> = match numbers {
        Some(numbers) => {
            let last = numbers.len() - 1;
            let mut path = Vec::new();
            for index in 0..last {
                let around = [index.saturating_sub(1), index, index + 1, (index + 2).min(last)];
                let around = around.map(|it| &numbers[it]);
                for piece in 0..TUBE_PIECES {
                    let t = piece as f32 / TUBE_PIECES as f32;
                    let of_axis = |axis: usize| {
                        let [a, b, c, d] = around.map(|it| it[axis]);
                        let (first, second) =
                            (2.0 * a - 5.0 * b + 4.0 * c - d, 3.0 * b - a - 3.0 * c + d);
                        b + 0.5 * t * (c - a + t * (first + t * second))
                    };
                    path.push((0..3).map(|axis| g.num(of_axis(axis))).collect());
                }
            }
            path.push(points[last].clone());
            path
        }
        None => points.to_vec(),
    };
    let mut nearest = g.num(1e12);
    for pair in path.windows(2) {
        let edge: Vec<_> = (0..3).map(|axis| g.sub(pair[1][axis], pair[0][axis])).collect();
        let away: Vec<_> = (0..3).map(|axis| g.sub(at[axis], pair[0][axis])).collect();
        let (long, along) = (dot(g, &edge, &edge), dot(g, &away, &edge));
        let part = g.div(along, long);
        let part = g.saturate(part);
        let off: Vec<_> = (0..3)
            .map(|axis| {
                let it = g.mul(edge[axis], part);
                g.sub(away[axis], it)
            })
            .collect();
        let far = dot(g, &off, &off);
        nearest = g.two(Two::Min, nearest, far);
    }
    let far = g.one(One::Sqrt, nearest);
    g.sub(far, thick)
}

fn not(g: &mut Graph, it: Id) -> Id {
    let one = g.num(1.0);
    g.sub(one, it)
}

fn trunc(g: &mut Graph, it: Id) -> Id {
    let zero = g.num(0.0);
    let below = g.two(Two::Less, it, zero);
    let size = g.one(One::Abs, it);
    let size = g.one(One::Floor, size);
    let turned = g.one(One::Neg, size);
    g.select(below, turned, size)
}

fn dot(g: &mut Graph, a: &[Id], b: &[Id]) -> Id {
    let mut sum = g.num(0.0);
    for (a, b) in a.iter().zip(b) {
        let it = g.mul(*a, *b);
        sum = g.add(sum, it);
    }
    sum
}

fn length(g: &mut Graph, a: &[Id]) -> Id {
    let it = dot(g, a, a);
    g.one(One::Sqrt, it)
}

fn zip(a: &[Id], b: &[Id], mut each: impl FnMut(Id, Id) -> Id) -> Option<Value> {
    if a.len() != b.len() && a.len() != 1 && b.len() != 1 {
        return None;
    }
    let size = a.len().max(b.len());
    let it = (0..size).map(|it| each(a[it.min(a.len() - 1)], b[it.min(b.len() - 1)]));
    Some(Value::Numbers(it.collect()))
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Numbers(a), Value::Numbers(b)) => a == b,
        (Value::Parts(a), Value::Parts(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(&a.1, &b.1))
        }
        _ => false,
    }
}

/// The numbers that `.xy` or `.rgb` names.
fn places(part: &str, line: Line) -> Read<Vec<usize>> {
    let place = |it| "xyzw".find(it).or("rgba".find(it));
    let found: Option<Vec<_>> = part.chars().map(place).collect();
    found.filter(|it| (1..=4).contains(&it.len())).ok_or_else(|| {
        MadeError::at(line, format!("a vector has no `.{part}`"), "Use x, y, z, w or r, g, b, a.")
    })
}
