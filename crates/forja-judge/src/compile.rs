use std::collections::BTreeMap;

use forja_render::naga::{
    AddressSpace, ArraySize, BinaryOperator as Binary, Block, DerivativeAxis, Expression, Function,
    GlobalVariable, Handle, Literal, MathFunction as Math, Module, RelationalFunction, ScalarKind,
    Statement, SwitchValue, TypeInner, UnaryOperator, valid::ModuleInfo,
};

use crate::machine::{Act, Formula, Step};

/// The functions of `at.wgsl` that read an image, whatever its size in the picture: as many rays go through
/// each pixel as it needs. Whether it is one of colours.
const IMAGES: [(&str, bool); 4] = [
    ("image_at", true),
    ("image_at_level", true),
    ("numbers_at", false),
    ("numbers_at_level", false),
];
/// How `coat_images.rs` calls what reads the exact pixels of an image.
const EXACT: &str = "pixelated";

/// Something that a formula cannot do.
pub(crate) type Refused = String;

/// Turns a function of a shader into steps for the processor. Every number has its own place, because no
/// function of a shader calls itself.
pub(crate) struct Compiler<'a> {
    module: &'a Module,
    info: &'a ModuleInfo,
    steps: Vec<Step>,
    places: Vec<u32>,
    functions: BTreeMap<Handle<Function>, Placed>,
    globals: BTreeMap<Handle<GlobalVariable>, u32>,
    has_changes: bool,
}

/// A function that is ready to be called.
#[derive(Clone)]
struct Placed {
    first: u32,
    back: u32,
    arguments: Vec<u32>,
    answer: u32,
}

/// Where the value of an expression is.
#[derive(Clone, Copy)]
enum Value {
    At(u32),
    /// A pointer to a place, plus the number that is at another one.
    To(u32, Option<u32>),
}

/// The function that is being turned.
struct Work<'a> {
    of: &'a Function,
    handle: Handle<Function>,
    values: Vec<Option<Value>>,
    locals: Vec<u32>,
    placed: Placed,
    /// The jumps out of each loop or choice around, and those to the end of a turn, which a choice has not.
    around: Vec<(Vec<usize>, Option<Vec<usize>>)>,
}

impl<'a> Compiler<'a> {
    /// The steps of the function with that name, or nothing if there is none.
    pub(crate) fn formula(
        (module, info): (&'a Module, &'a ModuleInfo),
        name: &str,
    ) -> Result<Option<Formula>, Refused> {
        let named = |it: &(Handle<Function>, &Function)| it.1.name.as_deref() == Some(name);
        let Some((wanted, _)) = module.functions.iter().find(named) else { return Ok(None) };
        let mut compiler = Self {
            module,
            info,
            steps: Vec::new(),
            // A pointer that is known adds this 0.
            places: vec![0],
            functions: BTreeMap::new(),
            globals: BTreeMap::new(),
            has_changes: false,
        };
        let placed = compiler.function(wanted)?;
        // Coming back from it is the end.
        compiler.places[placed.back as usize] = u32::MAX;
        Ok(Some(Formula {
            steps: compiler.steps,
            places: compiler.places,
            first: placed.first,
            arguments: placed.arguments,
            answer: placed.answer,
            has_changes: compiler.has_changes,
        }))
    }

    fn function(&mut self, handle: Handle<Function>) -> Result<Placed, Refused> {
        if let Some(placed) = self.functions.get(&handle) {
            return Ok(placed.clone());
        }
        let of = &self.module.functions[handle];
        let mut called = Vec::new();
        calls(&of.body, &mut called);
        for it in called {
            if self.image_read_by(it).is_none() {
                self.function(it)?;
            }
        }
        let mut arguments = Vec::new();
        for argument in &of.arguments {
            let room = self.width(&self.module.types[argument.ty].inner)?;
            arguments.push(self.room(room));
        }
        let width = match &of.result {
            Some(result) => self.width(&self.module.types[result.ty].inner)?,
            None => 0,
        };
        let placed = Placed {
            first: self.steps.len() as u32,
            back: self.room(1),
            arguments,
            answer: self.room(width),
        };
        let values = vec![None; of.expressions.len()];
        let mut work =
            Work { of, handle, values, locals: Vec::new(), placed: placed.clone(), around: vec![] };
        for (_, local) in of.local_variables.iter() {
            let width = self.width(&self.module.types[local.ty].inner)?;
            let place = self.room(width);
            work.locals.push(place);
            let start = match local.init {
                Some(init) => self.at(&mut work, init)?,
                None => self.room(width),
            };
            self.step(Act::Copy, place, [start, width, 0]);
        }
        self.block(&mut work, &of.body)?;
        self.step(Act::Return, 0, [placed.back, 0, 0]);
        self.functions.insert(handle, placed.clone());
        Ok(placed)
    }

    /// Whether a function reads an image of colours, or of numbers.
    fn image_read_by(&self, function: Handle<Function>) -> Option<bool> {
        let name = self.module.functions[function].name.as_deref()?;
        IMAGES.iter().find(|it| it.0 == name).map(|it| it.1)
    }

    fn step(&mut self, act: Act, to: u32, [a, b, c]: [u32; 3]) {
        self.steps.push(Step { act, to, a, b, c });
    }

    /// New places, with 0.
    fn room(&mut self, count: u32) -> u32 {
        let first = self.places.len();
        self.places.resize(first + count as usize, 0);
        first as u32
    }

    fn known(&mut self, bits: u32) -> u32 {
        let place = self.room(1);
        self.places[place as usize] = bits;
        place
    }

    fn number(&mut self, number: f32) -> u32 {
        self.known(number.to_bits())
    }

    /// How many places a value takes.
    fn width(&self, inner: &TypeInner) -> Result<u32, Refused> {
        Ok(match inner {
            TypeInner::Scalar(_) | TypeInner::Pointer { .. } | TypeInner::ValuePointer { .. } => 1,
            TypeInner::Sampler { .. } => 1,
            TypeInner::Vector { size, .. } => *size as u32,
            TypeInner::Matrix { columns, rows, .. } => *columns as u32 * *rows as u32,
            TypeInner::Array { base, size: ArraySize::Constant(count), .. } => {
                self.width(&self.module.types[*base].inner)? * count.get()
            }
            TypeInner::Struct { members, .. } => {
                let widths = members.iter().map(|it| self.width(&self.module.types[it.ty].inner));
                widths.sum::<Result<u32, _>>()?
            }
            other => return Err(format!("{other:?}")),
        })
    }

    /// Where a part of a value begins and how many places it takes.
    fn part(&self, inner: &TypeInner, index: u32) -> Result<(u32, u32), Refused> {
        Ok(match inner {
            TypeInner::Matrix { rows, .. } => (index * *rows as u32, *rows as u32),
            TypeInner::Array { base, .. } => {
                let width = self.width(&self.module.types[*base].inner)?;
                (index * width, width)
            }
            TypeInner::Struct { members, .. } => {
                let width = |at: usize| self.width(&self.module.types[members[at].ty].inner);
                let first = (0..index as usize).map(width).sum::<Result<u32, _>>()?;
                (first, width(index as usize)?)
            }
            _ => (index, 1),
        })
    }

    /// What a pointer leads to, or the type itself.
    fn behind(&self, inner: &TypeInner) -> TypeInner {
        match inner {
            TypeInner::Pointer { base, .. } => self.module.types[*base].inner.clone(),
            TypeInner::ValuePointer { size: Some(size), scalar, .. } => {
                TypeInner::Vector { size: *size, scalar: *scalar }
            }
            TypeInner::ValuePointer { size: None, scalar, .. } => TypeInner::Scalar(*scalar),
            other => other.clone(),
        }
    }

    fn type_of(&self, work: &Work<'_>, it: Handle<Expression>) -> TypeInner {
        self.info[work.handle][it].ty.inner_with(&self.module.types).clone()
    }

    fn kind_and_width(
        &self,
        work: &Work<'_>,
        it: Handle<Expression>,
    ) -> Result<(ScalarKind, u32), Refused> {
        let inner = self.type_of(work, it);
        let kind = inner.scalar_kind().ok_or_else(|| format!("{inner:?}"))?;
        Ok((kind, self.width(&inner)?))
    }

    /// The first place of a value that is not a pointer.
    fn at(&mut self, work: &mut Work<'a>, it: Handle<Expression>) -> Result<u32, Refused> {
        match self.value(work, it)? {
            Value::At(place) => Ok(place),
            Value::To(..) => Err("a pointer as a number".to_string()),
        }
    }

    fn value(&mut self, work: &mut Work<'a>, it: Handle<Expression>) -> Result<Value, Refused> {
        if let Some(value) = work.values[it.index()] {
            return Ok(value);
        }
        let value = self.new_value(work, it)?;
        work.values[it.index()] = Some(value);
        Ok(value)
    }

    fn new_value(&mut self, work: &mut Work<'a>, it: Handle<Expression>) -> Result<Value, Refused> {
        let of = work.of;
        let width = |own: &Self| own.width(&own.type_of(work, it));
        Ok(Value::At(match &of.expressions[it] {
            Expression::Literal(literal) => self.literal(*literal)?,
            Expression::Constant(constant) => {
                self.constant(self.module.constants[*constant].init)?
            }
            Expression::ZeroValue(ty) => {
                let width = self.width(&self.module.types[*ty].inner)?;
                self.room(width)
            }
            Expression::Compose { components, .. } => {
                let to = width(self)?;
                let to = self.room(to);
                let mut next = to;
                for part in components {
                    let count = self.width(&self.type_of(work, *part))?;
                    let from = self.at(work, *part)?;
                    self.step(Act::Copy, next, [from, count, 0]);
                    next += count;
                }
                to
            }
            Expression::Splat { size, value } => {
                let from = self.at(work, *value)?;
                self.each(*size as u32, |own, to, _| own.step(Act::Copy, to, [from, 1, 0]))
            }
            Expression::Swizzle { size, vector, pattern } => {
                let from = self.at(work, *vector)?;
                let taken = pattern[..*size as usize].iter().map(|it| *it as u32);
                if taken.clone().eq((0..*size as u32).map(|it| pattern[0] as u32 + it)) {
                    return Ok(Value::At(from + pattern[0] as u32));
                }
                self.each(*size as u32, |own, to, index| {
                    own.step(Act::Copy, to, [from + pattern[index as usize] as u32, 1, 0]);
                })
            }
            Expression::FunctionArgument(index) => {
                let place = work.placed.arguments[*index as usize];
                if matches!(self.type_of(work, it), TypeInner::Pointer { .. }) {
                    return Ok(Value::To(0, Some(place)));
                }
                place
            }
            Expression::GlobalVariable(global) => return self.global(*global),
            Expression::LocalVariable(local) => {
                return Ok(Value::To(work.locals[local.index()], None));
            }
            Expression::Load { pointer } => {
                let count = width(self)?;
                let to = self.room(count);
                match self.value(work, *pointer)? {
                    Value::To(from, None) => self.step(Act::Copy, to, [from, count, 0]),
                    Value::To(from, Some(more)) => self.step(Act::Load, to, [from, more, count]),
                    Value::At(_) => return Err("a number as a pointer".to_string()),
                }
                to
            }
            Expression::AccessIndex { base, index } => {
                let inner = self.behind(&self.type_of(work, *base));
                let (first, _) = self.part(&inner, *index)?;
                return Ok(match self.value(work, *base)? {
                    Value::At(place) => Value::At(place + first),
                    Value::To(place, more) => Value::To(place + first, more),
                });
            }
            Expression::Access { base, index } => return self.access(work, it, (*base, *index)),
            Expression::Unary { op, expr } => {
                let (kind, count) = self.kind_and_width(work, *expr)?;
                let from = self.at(work, *expr)?;
                let act = match (op, kind) {
                    (UnaryOperator::Negate, ScalarKind::Float) => Act::Negative,
                    (UnaryOperator::Negate, _) => Act::NegativeWhole,
                    (UnaryOperator::LogicalNot, _) => Act::Not,
                    (UnaryOperator::BitwiseNot, _) => Act::NotBits,
                };
                self.map(act, count, from)
            }
            Expression::Binary { op, left, right } => self.binary(work, *op, (*left, *right))?,
            Expression::Select { condition, accept, reject } => {
                let (_, count) = self.kind_and_width(work, *accept)?;
                let (_, conditions) = self.kind_and_width(work, *condition)?;
                let asked = self.at(work, *condition)?;
                let (yes, no) = (self.at(work, *accept)?, self.at(work, *reject)?);
                let along = u32::from(conditions > 1);
                self.each(count, |own, to, at| {
                    own.step(Act::Choose, to, [asked + at * along, yes + at, no + at]);
                })
            }
            Expression::Derivative { axis, expr, .. } => {
                self.has_changes = true;
                let (_, count) = self.kind_and_width(work, *expr)?;
                let from = self.at(work, *expr)?;
                match axis {
                    DerivativeAxis::X => self.map(Act::ChangeAcross, count, from),
                    DerivativeAxis::Y => self.map(Act::ChangeDown, count, from),
                    DerivativeAxis::Width => {
                        let both = [Act::ChangeAcross, Act::ChangeDown];
                        let [across, down] = both.map(|act| {
                            let change = self.map(act, count, from);
                            self.map(Act::Absolute, count, change)
                        });
                        self.pairs(Act::Add, count, (across, down))
                    }
                }
            }
            Expression::Relational { fun, argument } => {
                let act = match fun {
                    RelationalFunction::All => Act::And,
                    RelationalFunction::Any => Act::Or,
                    other => return Err(format!("{other:?}")),
                };
                let (_, count) = self.kind_and_width(work, *argument)?;
                let from = self.at(work, *argument)?;
                self.join(act, count, from)
            }
            Expression::Math { fun, arg, arg1, arg2, arg3: None } => {
                let kind = self.kind_and_width(work, *arg)?;
                let mut places = [self.at(work, *arg)?, 0, 0];
                let mut last = 1;
                for (place, more) in places[1..].iter_mut().zip([arg1, arg2]) {
                    if let Some(more) = more {
                        last = self.kind_and_width(work, *more)?.1;
                        *place = self.at(work, *more)?;
                    }
                }
                self.math(*fun, kind, places, last)?
            }
            Expression::As { expr, target } => {
                let (kind, count) = self.kind_and_width(work, *expr)?;
                let from = self.at(work, *expr)?;
                let act = match (kind, target.kind) {
                    (a, b) if a == b => return Ok(Value::At(from)),
                    (ScalarKind::Float, ScalarKind::Sint) => Act::ToWhole,
                    (ScalarKind::Float, ScalarKind::Uint) => Act::ToNatural,
                    (ScalarKind::Float, ScalarKind::Bool) => Act::IsNotZero,
                    (ScalarKind::Sint, ScalarKind::Float) => Act::FromWhole,
                    (ScalarKind::Uint | ScalarKind::Bool, ScalarKind::Float) => Act::FromNatural,
                    (_, ScalarKind::Bool) => {
                        let zero = self.known(0);
                        return Ok(Value::At(self.each(count, |own, to, at| {
                            own.step(Act::DifferentBits, to, [from + at, zero, 0]);
                        })));
                    }
                    // Whole and natural numbers keep their bits, and true is 1.
                    _ => return Ok(Value::At(from)),
                };
                self.map(act, count, from)
            }
            Expression::Bitcast { expr, .. } => self.at(work, *expr)?,
            other => return Err(format!("{other:?}")),
        }))
    }

    /// A part of something with a number that is not known before.
    fn access(
        &mut self,
        work: &mut Work<'a>,
        it: Handle<Expression>,
        (base, index): (Handle<Expression>, Handle<Expression>),
    ) -> Result<Value, Refused> {
        let inner = self.behind(&self.type_of(work, base));
        let (_, stride) = self.part(&inner, 0)?;
        let count = self.width(&inner)? / stride.max(1);
        let index = self.at(work, index)?;
        let (last, stride_at) = (self.known(count.saturating_sub(1)), self.known(stride));
        let inside = self.room(2);
        // One that is less than 0 is a very large natural number.
        self.step(Act::LeastNatural, inside, [index, last, 0]);
        self.step(Act::MultiplyWhole, inside + 1, [inside, stride_at, 0]);
        Ok(match self.value(work, base)? {
            Value::To(place, None) => Value::To(place, Some(inside + 1)),
            Value::To(place, Some(more)) => {
                let sum = self.room(1);
                self.step(Act::AddWhole, sum, [inside + 1, more, 0]);
                Value::To(place, Some(sum))
            }
            Value::At(place) => {
                let count = self.width(&self.type_of(work, it))?;
                let to = self.room(count);
                self.step(Act::Load, to, [place, inside + 1, count]);
                Value::At(to)
            }
        })
    }

    fn global(&mut self, handle: Handle<GlobalVariable>) -> Result<Value, Refused> {
        let global = &self.module.global_variables[handle];
        let name = global.name.as_deref().unwrap_or_default();
        if matches!(self.module.types[global.ty].inner, TypeInner::Sampler { .. }) {
            return Ok(Value::At(self.known(u32::from(name == EXACT))));
        }
        if global.space != AddressSpace::Private {
            return Err(name.to_string());
        }
        if let Some(place) = self.globals.get(&handle) {
            return Ok(Value::To(*place, None));
        }
        let place = match global.init {
            Some(init) => self.constant(init)?,
            None => {
                let width = self.width(&self.module.types[global.ty].inner)?;
                self.room(width)
            }
        };
        self.globals.insert(handle, place);
        Ok(Value::To(place, None))
    }

    fn literal(&mut self, literal: Literal) -> Result<u32, Refused> {
        let bits = match literal {
            Literal::F32(it) => it.to_bits(),
            Literal::U32(it) => it,
            Literal::I32(it) => it as u32,
            Literal::Bool(it) => u32::from(it),
            other => return Err(format!("{other:?}")),
        };
        Ok(self.known(bits))
    }

    /// Something outside the functions, in new places.
    fn constant(&mut self, it: Handle<Expression>) -> Result<u32, Refused> {
        Ok(match &self.module.global_expressions[it] {
            Expression::Literal(literal) => self.literal(*literal)?,
            Expression::Constant(other) => self.constant(self.module.constants[*other].init)?,
            Expression::ZeroValue(ty) => {
                let width = self.width(&self.module.types[*ty].inner)?;
                self.room(width)
            }
            Expression::Compose { components, .. } => {
                let parts = components.iter().map(|part| {
                    let from = self.constant(*part)? as usize;
                    let width = self.width(self.info[*part].inner_with(&self.module.types))?;
                    Ok(self.places[from..from + width as usize].to_vec())
                });
                let parts = parts.collect::<Result<Vec<_>, Refused>>()?.concat();
                let first = self.places.len() as u32;
                self.places.extend(parts);
                first
            }
            Expression::Splat { size, value } => {
                let from = self.constant(*value)? as usize;
                let first = self.places.len();
                self.places.resize(first + *size as usize, self.places[from]);
                first as u32
            }
            other => return Err(format!("{other:?}")),
        })
    }

    /// New places that `fill` fills one by one.
    fn each(&mut self, count: u32, mut fill: impl FnMut(&mut Self, u32, u32)) -> u32 {
        let to = self.room(count);
        (0..count).for_each(|at| fill(self, to + at, at));
        to
    }

    fn map(&mut self, act: Act, count: u32, from: u32) -> u32 {
        self.each(count, |own, to, at| own.step(act, to, [from + at, 0, 0]))
    }

    fn pairs(&mut self, act: Act, count: u32, (a, b): (u32, u32)) -> u32 {
        self.each(count, |own, to, at| own.step(act, to, [a + at, b + at, 0]))
    }

    /// The same with one number for all on the right.
    fn with_one(&mut self, act: Act, count: u32, (a, one): (u32, u32)) -> u32 {
        self.each(count, |own, to, at| own.step(act, to, [a + at, one, 0]))
    }

    /// All the numbers from a place in one.
    fn join(&mut self, act: Act, count: u32, from: u32) -> u32 {
        (1..count)
            .fold(from, |sum, at| self.each(1, |own, to, _| own.step(act, to, [sum, from + at, 0])))
    }

    fn dot(&mut self, count: u32, both: (u32, u32)) -> u32 {
        let products = self.pairs(Act::Multiply, count, both);
        self.join(Act::Add, count, products)
    }

    fn length(&mut self, count: u32, from: u32) -> u32 {
        let square = self.dot(count, (from, from));
        self.map(Act::Root, 1, square)
    }

    fn binary(
        &mut self,
        work: &mut Work<'a>,
        op: Binary,
        (left, right): (Handle<Expression>, Handle<Expression>),
    ) -> Result<u32, Refused> {
        let types = [self.type_of(work, left), self.type_of(work, right)];
        let (kind, a_count) = self.kind_and_width(work, left)?;
        let (_, b_count) = self.kind_and_width(work, right)?;
        let (a, b) = (self.at(work, left)?, self.at(work, right)?);
        if op == Binary::Multiply && a_count > 1 && b_count > 1 {
            let matrix = |it: &TypeInner| match it {
                TypeInner::Matrix { columns, rows, .. } => Some((*columns as u32, *rows as u32)),
                _ => None,
            };
            match [matrix(&types[0]), matrix(&types[1])] {
                [None, None] => {}
                [Some(sizes), _] => return Ok(self.matrix_by(sizes, a, (b, b_count))),
                [None, Some((columns, rows))] => {
                    return Ok(self.each(columns, |own, to, column| {
                        let sum = own.dot(rows, (a, b + column * rows));
                        own.step(Act::Copy, to, [sum, 1, 0]);
                    }));
                }
            }
        }
        let is_float = kind == ScalarKind::Float;
        let is_signed = kind == ScalarKind::Sint;
        let of = |float: Act, whole: Act, natural: Act| match kind {
            ScalarKind::Float => float,
            ScalarKind::Sint => whole,
            _ => natural,
        };
        let less = of(Act::Less, Act::LessWhole, Act::LessNatural);
        let less_or_equal = of(Act::LessOrEqual, Act::LessOrEqualWhole, Act::LessOrEqualNatural);
        let act = match op {
            Binary::Add => of(Act::Add, Act::AddWhole, Act::AddWhole),
            Binary::Subtract => of(Act::Subtract, Act::SubtractWhole, Act::SubtractWhole),
            Binary::Multiply => of(Act::Multiply, Act::MultiplyWhole, Act::MultiplyWhole),
            Binary::Divide => of(Act::Divide, Act::DivideWhole, Act::DivideNatural),
            Binary::Modulo => of(Act::Remainder, Act::RemainderWhole, Act::RemainderNatural),
            Binary::Equal if is_float => Act::Equal,
            Binary::Equal => Act::EqualBits,
            Binary::NotEqual if is_float => Act::Different,
            Binary::NotEqual => Act::DifferentBits,
            Binary::Less | Binary::Greater => less,
            Binary::LessEqual | Binary::GreaterEqual => less_or_equal,
            Binary::And | Binary::LogicalAnd => Act::And,
            Binary::InclusiveOr | Binary::LogicalOr => Act::Or,
            Binary::ExclusiveOr => Act::Exclusive,
            Binary::ShiftLeft => Act::ShiftLeft,
            Binary::ShiftRight if is_signed => Act::ShiftWhole,
            Binary::ShiftRight => Act::ShiftNatural,
        };
        let turns = matches!(op, Binary::Greater | Binary::GreaterEqual);
        let (a_along, b_along) = (u32::from(a_count > 1), u32::from(b_count > 1));
        Ok(self.each(a_count.max(b_count), |own, to, at| {
            let (a, b) = (a + at * a_along, b + at * b_along);
            let (a, b) = if turns { (b, a) } else { (a, b) };
            own.step(act, to, [a, b, 0]);
        }))
    }

    /// A matrix by a vector, or by another matrix, which is a vector for each of its columns.
    fn matrix_by(&mut self, (columns, rows): (u32, u32), a: u32, (b, count): (u32, u32)) -> u32 {
        self.each(count / columns * rows, |own, to, at| {
            let (column, row) = (at / rows, at % rows);
            let mut sum = own.known(0);
            for middle in 0..columns {
                let both = [a + middle * rows + row, b + column * columns + middle, sum];
                sum = own.each(1, |own, to, _| own.step(Act::AddProduct, to, both));
            }
            own.step(Act::Copy, to, [sum, 1, 0]);
        })
    }

    /// `last` is how many numbers the last of the values has.
    fn math(
        &mut self,
        fun: Math,
        (kind, count): (ScalarKind, u32),
        [a, b, c]: [u32; 3],
        last: u32,
    ) -> Result<u32, Refused> {
        let of = |float: Act, whole: Act, natural: Act| match kind {
            ScalarKind::Float => float,
            ScalarKind::Sint => whole,
            _ => natural,
        };
        let least = of(Act::Least, Act::LeastWhole, Act::LeastNatural);
        let most = of(Act::Most, Act::MostWhole, Act::MostNatural);
        let simple = match fun {
            Math::Cos => Some(Act::Cosine),
            Math::Cosh => Some(Act::HyperbolicCosine),
            Math::Sin => Some(Act::Sine),
            Math::Sinh => Some(Act::HyperbolicSine),
            Math::Tan => Some(Act::Tangent),
            Math::Tanh => Some(Act::HyperbolicTangent),
            Math::Acos => Some(Act::ArcCosine),
            Math::Asin => Some(Act::ArcSine),
            Math::Atan => Some(Act::ArcTangent),
            Math::Ceil => Some(Act::Ceiling),
            Math::Floor => Some(Act::Floor),
            Math::Round => Some(Act::Round),
            Math::Fract => Some(Act::Fraction),
            Math::Trunc => Some(Act::Truncate),
            Math::Exp => Some(Act::Exponential),
            Math::Exp2 => Some(Act::ExponentialOfTwo),
            Math::Log => Some(Act::Logarithm),
            Math::Log2 => Some(Act::LogarithmOfTwo),
            Math::Sqrt => Some(Act::Root),
            Math::Sign if kind == ScalarKind::Float => Some(Act::Sign),
            Math::Abs if kind != ScalarKind::Uint => {
                Some(of(Act::Absolute, Act::AbsoluteWhole, Act::Copy))
            }
            _ => None,
        };
        if let Some(act) = simple {
            return Ok(self.map(act, count, a));
        }
        let one = self.number(1.0);
        Ok(match fun {
            Math::Abs => a,
            Math::Min => self.pairs(least, count, (a, b)),
            Math::Max => self.pairs(most, count, (a, b)),
            Math::Clamp => {
                let low = self.pairs(most, count, (a, b));
                self.pairs(least, count, (low, c))
            }
            Math::Saturate => {
                let zero = self.known(0);
                let low = self.with_one(Act::Most, count, (a, zero));
                self.with_one(Act::Least, count, (low, one))
            }
            Math::Pow => self.pairs(Act::Power, count, (a, b)),
            Math::Atan2 => self.pairs(Act::Angle, count, (a, b)),
            Math::Radians | Math::Degrees => {
                let turn = 1.0_f32.to_radians();
                let turn = self.number(if fun == Math::Radians { turn } else { turn.recip() });
                self.with_one(Act::Multiply, count, (a, turn))
            }
            Math::InverseSqrt => {
                let root = self.map(Act::Root, count, a);
                self.each(count, |own, to, at| own.step(Act::Divide, to, [one, root + at, 0]))
            }
            Math::Dot if kind == ScalarKind::Float => self.dot(count, (a, b)),
            Math::Dot => {
                let products = self.pairs(Act::MultiplyWhole, count, (a, b));
                self.join(Act::AddWhole, count, products)
            }
            Math::Length => self.length(count, a),
            Math::Distance => {
                let apart = self.pairs(Act::Subtract, count, (a, b));
                self.length(count, apart)
            }
            Math::Normalize => {
                let length = self.length(count, a);
                self.with_one(Act::Divide, count, (a, length))
            }
            Math::Cross => self.each(3, |own, to, at| {
                let (next, after) = ((at + 1) % 3, (at + 2) % 3);
                let first = own.each(1, |own, to, _| {
                    own.step(Act::Multiply, to, [a + next, b + after, 0]);
                });
                let second = own.each(1, |own, to, _| {
                    own.step(Act::Multiply, to, [a + after, b + next, 0]);
                });
                own.step(Act::Subtract, to, [first, second, 0]);
            }),
            Math::Fma => self
                .each(count, |own, to, at| own.step(Act::AddProduct, to, [a + at, b + at, c + at])),
            Math::Mix => {
                let along = u32::from(last > 1);
                let rest = self.each(last, |own, to, at| {
                    own.step(Act::Subtract, to, [one, c + at, 0]);
                });
                let first = self.each(count, |own, to, at| {
                    own.step(Act::Multiply, to, [a + at, rest + at * along, 0]);
                });
                self.each(count, |own, to, at| {
                    own.step(Act::AddProduct, to, [b + at, c + at * along, first + at]);
                })
            }
            Math::Step => self.each(count, |own, to, at| {
                let is_past = own.pairs(Act::LessOrEqual, 1, (a + at, b + at));
                own.step(Act::FromNatural, to, [is_past, 0, 0]);
            }),
            Math::SmoothStep => {
                let far = self.pairs(Act::Subtract, count, (c, a));
                let wide = self.pairs(Act::Subtract, count, (b, a));
                let part = self.pairs(Act::Divide, count, (far, wide));
                let part = self.math(Math::Saturate, (kind, count), [part, 0, 0], 1)?;
                let (three, less_two) = (self.number(3.0), self.number(-2.0));
                self.each(count, |own, to, at| {
                    let part = part + at;
                    let bend = own.each(1, |own, to, _| {
                        own.step(Act::AddProduct, to, [part, less_two, three])
                    });
                    let square = own.pairs(Act::Multiply, 1, (part, part));
                    own.step(Act::Multiply, to, [square, bend, 0]);
                })
            }
            Math::Reflect => {
                let dot = self.dot(count, (a, b));
                let less_two = self.number(-2.0);
                let twice = self.pairs(Act::Multiply, 1, (dot, less_two));
                self.each(count, |own, to, at| {
                    own.step(Act::AddProduct, to, [b + at, twice, a + at]);
                })
            }
            Math::Transpose | Math::Determinant | Math::Inverse => return Err(format!("{fun:?}")),
            Math::Refract => {
                // k = 1 - eta² (1 - dot²), and nothing where it is less than 0.
                let dot = self.dot(count, (a, b));
                let (zero, minus) = (self.known(0), self.number(-1.0));
                let square = self.pairs(Act::Multiply, 1, (dot, dot));
                let rest = self.pairs(Act::Subtract, 1, (square, one));
                let eta = self.pairs(Act::Multiply, 1, (c, c));
                let k = self.each(1, |own, to, _| own.step(Act::AddProduct, to, [eta, rest, one]));
                let is_out = self.pairs(Act::Less, 1, (k, zero));
                let root = self.map(Act::Root, 1, k);
                let bent = self.each(1, |own, to, _| own.step(Act::AddProduct, to, [c, dot, root]));
                let bent = self.pairs(Act::Multiply, 1, (bent, minus));
                self.each(count, |own, to, at| {
                    let turned = own.pairs(Act::Multiply, 1, (b + at, bent));
                    let found = own
                        .each(1, |own, to, _| own.step(Act::AddProduct, to, [a + at, c, turned]));
                    own.step(Act::Choose, to, [is_out, zero, found]);
                })
            }
            other => return Err(format!("{other:?}")),
        })
    }

    fn block(&mut self, work: &mut Work<'a>, block: &'a Block) -> Result<(), Refused> {
        block.iter().try_for_each(|it| self.statement(work, it))
    }

    /// Leaves a jump whose end is not known yet.
    fn jump(&mut self, act: Act, asked: u32) -> usize {
        self.step(act, 0, [asked, 0, 0]);
        self.steps.len() - 1
    }

    /// Those jumps come here.
    fn land(&mut self, jumps: impl IntoIterator<Item = usize>) {
        let here = self.steps.len() as u32;
        jumps.into_iter().for_each(|it| self.steps[it].to = here);
    }

    fn statement(&mut self, work: &mut Work<'a>, statement: &'a Statement) -> Result<(), Refused> {
        match statement {
            Statement::Emit(range) => {
                for it in range.clone() {
                    // Inside a loop it is computed again, in the same place.
                    self.value(work, it)?;
                }
            }
            Statement::Block(block) => self.block(work, block)?,
            Statement::If { condition, accept, reject } => {
                let asked = self.at(work, *condition)?;
                let otherwise = self.jump(Act::JumpUnless, asked);
                self.block(work, accept)?;
                let end = self.jump(Act::Jump, 0);
                self.land([otherwise]);
                self.block(work, reject)?;
                self.land([end]);
            }
            Statement::Switch { selector, cases } => {
                let asked = self.at(work, *selector)?;
                let mut starts = Vec::new();
                let mut usual = None;
                for (index, case) in cases.iter().enumerate() {
                    let bits = match case.value {
                        SwitchValue::I32(it) => it as u32,
                        SwitchValue::U32(it) => it,
                        SwitchValue::Default => {
                            usual = Some(index);
                            continue;
                        }
                    };
                    let known = self.known(bits);
                    let is_other = self.pairs(Act::DifferentBits, 1, (asked, known));
                    starts.push((index, self.jump(Act::JumpUnless, is_other)));
                }
                let otherwise = self.jump(Act::Jump, 0);
                work.around.push((Vec::new(), None));
                for (index, case) in cases.iter().enumerate() {
                    self.land(
                        starts.iter().filter(|it| it.0 == index).map(|it| it.1).collect::<Vec<_>>(),
                    );
                    if usual == Some(index) {
                        self.land([otherwise]);
                    }
                    self.block(work, &case.body)?;
                    if !case.fall_through {
                        let end = self.jump(Act::Jump, 0);
                        work.around.last_mut().ok_or("a choice")?.0.push(end);
                    }
                }
                let (ends, _) = work.around.pop().ok_or("a choice")?;
                self.land(ends);
                if usual.is_none() {
                    self.land([otherwise]);
                }
            }
            Statement::Loop { body, continuing, break_if } => {
                let start = self.steps.len() as u32;
                work.around.push((Vec::new(), Some(Vec::new())));
                self.block(work, body)?;
                let turns = work.around.last_mut().and_then(|it| it.1.take()).unwrap_or_default();
                self.land(turns);
                self.block(work, continuing)?;
                if let Some(ends) = break_if {
                    let ends = self.at(work, *ends)?;
                    self.step(Act::JumpUnless, start, [ends, 0, 0]);
                } else {
                    self.step(Act::Jump, start, [0; 3]);
                }
                let (ends, _) = work.around.pop().ok_or("a loop")?;
                self.land(ends);
            }
            Statement::Break => {
                let jump = self.jump(Act::Jump, 0);
                work.around.last_mut().ok_or("a break")?.0.push(jump);
            }
            Statement::Continue => {
                let jump = self.jump(Act::Jump, 0);
                let turns = work.around.iter_mut().rev().find_map(|it| it.1.as_mut());
                turns.ok_or("a continue")?.push(jump);
            }
            Statement::Return { value } => {
                if let Some(value) = value {
                    let from = self.at(work, *value)?;
                    let count = self.width(&self.type_of(work, *value))?;
                    self.step(Act::Copy, work.placed.answer, [from, count, 0]);
                }
                self.step(Act::Return, 0, [work.placed.back, 0, 0]);
            }
            Statement::Store { pointer, value } => {
                let from = self.at(work, *value)?;
                let count = self.width(&self.type_of(work, *value))?;
                match self.value(work, *pointer)? {
                    Value::To(to, None) => self.step(Act::Copy, to, [from, count, 0]),
                    Value::To(to, Some(more)) => self.step(Act::Store, to, [from, more, count]),
                    Value::At(_) => return Err("a number as a pointer".to_string()),
                }
            }
            Statement::Call { function, arguments, result } => {
                let answer = self.call(work, *function, arguments)?;
                if let Some(result) = result {
                    // Another call would change the answer.
                    let count = self.width(&self.type_of(work, *result))?;
                    let own = self.room(count);
                    self.step(Act::Copy, own, [answer, count, 0]);
                    work.values[result.index()] = Some(Value::At(own));
                }
            }
            other => return Err(format!("{other:?}")),
        }
        Ok(())
    }

    fn call(
        &mut self,
        work: &mut Work<'a>,
        function: Handle<Function>,
        arguments: &[Handle<Expression>],
    ) -> Result<u32, Refused> {
        let mut values = Vec::new();
        for it in arguments {
            values.push((self.value(work, *it)?, self.width(&self.type_of(work, *it))?));
        }
        let places = match self.image_read_by(function) {
            Some(_) => {
                let first = self.room(values.iter().map(|it| it.1).sum::<u32>());
                let starts = values.iter().scan(first, |next, it| {
                    *next += it.1;
                    Some(*next - it.1)
                });
                starts.collect()
            }
            None => self.function(function)?.arguments,
        };
        for ((value, count), to) in values.into_iter().zip(&places) {
            match value {
                Value::At(from) => self.step(Act::Copy, *to, [from, count, 0]),
                Value::To(place, more) => {
                    let place = self.known(place);
                    self.step(Act::AddWhole, *to, [place, more.unwrap_or(0), 0]);
                }
            }
        }
        if let Some(is_color) = self.image_read_by(function) {
            let to = self.room(4);
            let act = if is_color { Act::ImageOfColors } else { Act::ImageOfNumbers };
            self.step(act, to, [places[0], 0, 0]);
            return Ok(to);
        }
        let placed = self.function(function)?;
        self.step(Act::Call, placed.first, [placed.back, 0, 0]);
        Ok(placed.answer)
    }
}

/// The functions that a block calls.
fn calls(block: &Block, found: &mut Vec<Handle<Function>>) {
    for statement in block {
        match statement {
            Statement::Call { function, .. } => found.push(*function),
            Statement::Block(block) => calls(block, found),
            Statement::If { accept, reject, .. } => {
                calls(accept, found);
                calls(reject, found);
            }
            Statement::Switch { cases, .. } => cases.iter().for_each(|it| calls(&it.body, found)),
            Statement::Loop { body, continuing, .. } => {
                calls(body, found);
                calls(continuing, found);
            }
            _ => {}
        }
    }
}
