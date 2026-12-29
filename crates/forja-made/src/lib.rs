//! Things described by a short program instead of by triangles and images.
//!
//! A `.made` file says, for any place, how far the surface is (`shape`) and how it looks (`skin`). From
//! that one text come the triangles, the relief and the colour of each pixel, and what the thing
//! collides with. How much of it can be seen is found by looking at the program itself, so nobody
//! writes levels of detail, and no image is kept.
//!
//! This is an experiment: see `docs/made.md`.
#![forbid(unsafe_code)]
// An experiment: limits on what a file asks for are checked, and overflow stops the program.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::expect_used)]

mod build;
mod graph;
mod mesh;
mod run;
mod syntax;
mod wgsl;

use forja_assets::{Model, in_parallel};
use glam::Vec3;

pub use mesh::Solid;

use crate::build::{Builder, Value};
use crate::graph::{Graph, INPUTS, Id};
use crate::run::{LANES, Lane, Tape};

/// A mistake in a `.made` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeError {
    /// Where it is, from 1.
    pub line: Option<u32>,
    /// What is wrong.
    pub message: String,
    /// What to do.
    pub fix: String,
}

impl MadeError {
    fn at(line: u32, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self { line: Some(line), message: message.into(), fix: fix.into() }
    }

    fn whole(message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self { line: None, message: message.into(), fix: fix.into() }
    }
}

/// A program that was read, ready to give its shape at any detail.
#[derive(Clone, Debug)]
pub struct Made {
    graph: Graph,
    /// The distance and its slopes.
    slopes: [Id; 4],
    /// Colour, roughness and metal.
    skin: Vec<Id>,
    wgsl: String,
    work: [u32; 3],
}

/// The program for the places of a box, seen with pixels of one width: far less work than all of it.
struct Near {
    width: f32,
    shape: Tape,
    slopes: Tape,
}

/// All the space there is.
const EVERYWHERE: [Vec3; 2] = [Vec3::NEG_INFINITY, Vec3::INFINITY];

/// What a point of the surface looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// sRGB, from 0 to 1.
    pub color: Vec3,
    /// 0 is a mirror and 1 is chalk.
    pub roughness: f32,
    /// 1 is metal.
    pub metal: f32,
}

/// Pixels of a side of [`noises`].
pub const NOISE_SIDE: u32 = 64;

/// The noise of 16 x 16 x 16 cells, after which it starts again: its value and its three slopes, for
/// the graphics card. All the programs share it.
pub fn noises() -> Vec<[f32; 4]> {
    let scale = run::PERIOD as f32 / NOISE_SIDE as f32;
    let at = |it: u32| (it as f32 + 0.5) * scale;
    let layers: Vec<u32> = (0..NOISE_SIDE).collect();
    let layers = in_parallel(&layers, |z| {
        let rows = (0..NOISE_SIDE).flat_map(|y| (0..NOISE_SIDE).map(move |x| (x, y)));
        rows.map(|(x, y)| run::noise([at(x), at(y), at(*z)])).collect::<Vec<_>>()
    });
    layers.concat()
}

impl Made {
    /// Reads a program. Each `seed` gives another thing of the same kind.
    ///
    /// # Errors
    /// When the text is not a program of this language, or has no `shape` or `skin`.
    pub fn read(text: &str, seed: f32) -> Result<Self, MadeError> {
        let mut builder = Builder::new(text, seed)?;
        let place: Vec<Id> = (0..3).map(|it| builder.graph.input(it)).collect();
        let normal: Vec<Id> = (0..3).map(|it| builder.graph.input(graph::NORMAL + it)).collect();
        let open = builder.graph.input(graph::OPEN);
        let inputs = [Value::Numbers(place), Value::Numbers(normal), Value::Numbers(vec![open])];
        let mut call = |name: &str, most: usize, example: &str| {
            let (line, count) = builder
                .find(name)
                .ok_or_else(|| MadeError::whole(format!("the file has no `fn {name}`"), example))?;
            if count == 0 || count > most {
                let what = format!("`{name}` takes {count} inputs");
                return Err(MadeError::at(line, what, example));
            }
            Ok((builder.call(name, inputs[..count].to_vec(), line)?, line))
        };
        let example = "Write `fn shape(p: vec3f) -> f32 { return ball(p, 0.5); }`.";
        let (shape, line) = call("shape", 1, example)?;
        let Value::Numbers(shape) = shape else {
            return Err(MadeError::at(line, "`shape` has to return one number", example));
        };
        let [shape] = shape[..] else {
            return Err(MadeError::at(line, "`shape` has to return one number", example));
        };
        let example = "Write `fn skin(p: vec3f, n: vec3f, open: f32) -> Skin { return Skin(rgb(0x8a8578), 0.9); }`.";
        let (skin, line) = call("skin", 3, example)?;
        let mut parts = Vec::new();
        if let Value::Parts(skin) = skin {
            for (_, value) in skin {
                if let Value::Numbers(it) = value {
                    parts.extend(it);
                }
            }
        }
        if parts.len() != 5 {
            let what = "`skin` has to return a `Skin` with a colour of 3 numbers";
            return Err(MadeError::at(line, what, example));
        }

        let raw = builder.graph;
        let mut out = Graph::default();
        let shape = raw.filter(&mut out, &[shape], false);
        let slopes = [0, 1, 2].map(|axis| out.slope(shape[0], axis, false));
        let uneven = out.unevenness(shape[0]);
        let skin = raw.filter(&mut out, &parts, true);
        let seen: Vec<Id> = slopes.iter().chain(&[uneven]).chain(&skin).copied().collect();
        let of_shape = [shape[0], slopes[0], slopes[1], slopes[2]];
        Ok(Self {
            slopes: of_shape,
            wgsl: in_shader(&out, &seen),
            work: [out.work(&shape), out.work(&seen), out.noises(&seen)],
            skin,
            graph: out,
        })
    }

    /// The functions `made_slopes` and `made_skin` for the graphics card.
    pub fn wgsl(&self) -> &str {
        &self.wgsl
    }

    /// About how many sums and products take the distance of a place and all that a pixel shows, and
    /// how many times a pixel asks for noise.
    pub fn work(&self) -> [u32; 3] {
        self.work
    }

    fn near(&self, [low, high]: [Vec3; 2], width: f32) -> Near {
        let space = [0, 1, 2].map(|axis| [low[axis], high[axis]]);
        let (graph, slopes) = self.graph.within(&self.slopes, width, space);
        Near { width, shape: Tape::new(&graph, &slopes[..1]), slopes: Tape::new(&graph, &slopes) }
    }

    /// Metres from each place to the surface, as seen with pixels `width` metres wide.
    pub fn distances(&self, places: &[Vec3], width: f32) -> Vec<f32> {
        self.near(EVERYWHERE, width).distances(places)
    }

    /// How places of the surface look. Each one has where it looks and how open it is.
    pub fn looks(&self, places: &[Vec3], around: &[(Vec3, f32)], width: f32) -> Vec<Look> {
        let mut out = Vec::with_capacity(places.len());
        let given = |index: usize| (width, around[index].0, around[index].1);
        let mut keep = |it: &[f32]| {
            out.push(Look {
                color: Vec3::new(it[0], it[1], it[2]),
                roughness: it[3],
                metal: it[4],
            });
        };
        let space = [0, 1, 2].map(|axis| [EVERYWHERE[0][axis], EVERYWHERE[1][axis]]);
        let (graph, skin) = self.graph.within(&self.skin, width, space);
        run(&Tape::new(&graph, &skin), places, given, &mut keep, 5);
        out
    }

    /// The triangles: a quarter of `triangles` or more, and hardly ever above it.
    ///
    /// # Errors
    /// When there is nothing, or it does not end.
    pub fn model(&self, triangles: usize) -> Result<Model, MadeError> {
        mesh::model(self, triangles)
    }

    /// The same surface without how it looks, to collide with it. Its triangles are
    /// small only where it bends, and stay about 15 millimetres near, or a two hundredth of its longest
    /// side when that is less. `drawn` is how many triangles [`model`](Self::model) got for the picture,
    /// to be as large.
    ///
    /// # Errors
    /// The same as [`model`](Self::model).
    pub fn solid(&self, drawn: usize) -> Result<Solid, MadeError> {
        mesh::solid(self, drawn)
    }
}

impl Near {
    fn distances(&self, places: &[Vec3]) -> Vec<f32> {
        let mut out = Vec::with_capacity(places.len());
        run(&self.shape, places, |_| (self.width, Vec3::Y, 1.0), |it| out.push(it[0]), 1);
        out
    }

    /// Distance and slopes.
    fn slopes(&self, places: &[Vec3]) -> Vec<(f32, Vec3)> {
        let mut out = Vec::with_capacity(places.len());
        let keep = |it: &[f32]| out.push((it[0], Vec3::new(it[1], it[2], it[3])));
        run(&self.slopes, places, |_| (self.width, Vec3::Y, 1.0), keep, 4);
        out
    }
}

fn run(
    tape: &Tape,
    places: &[Vec3],
    given: impl Fn(usize) -> (f32, Vec3, f32),
    mut keep: impl FnMut(&[f32]),
    count: usize,
) {
    let mut slots = Vec::new();
    let mut inputs = [[0.0; LANES]; INPUTS];
    let mut numbers = [0.0; 8];
    for (turn, places) in places.chunks(LANES).enumerate() {
        for lane in 0..LANES {
            // The lanes that are not used repeat the last one.
            let index = lane.min(places.len() - 1);
            let (width, normal, open) = given(turn * LANES + index);
            let (at, normal) = (places[index].to_array(), normal.to_array());
            for axis in 0..3 {
                inputs[axis][lane] = at[axis];
                inputs[usize::from(graph::NORMAL) + axis][lane] = normal[axis];
            }
            inputs[usize::from(graph::WIDTH)][lane] = width;
            inputs[usize::from(graph::OPEN)][lane] = open;
        }
        tape.run(&inputs, &mut slots);
        let outputs: Vec<&Lane> = (0..count).map(|it| tape.output(&slots, it)).collect();
        for lane in 0..places.len() {
            for (number, output) in numbers.iter_mut().zip(&outputs) {
                *number = output[lane];
            }
            keep(&numbers[..count]);
        }
    }
}

/// The shape and the skin repeat nothing between them, because both are written at once.
fn in_shader(graph: &Graph, seen: &[Id]) -> String {
    let inputs = ["p.x", "p.y", "p.z", "w", "n.x", "n.y", "n.z", "open"];
    let mut writer = wgsl::Writer::new(graph, inputs);
    let [x, y, z] = [seen[0], seen[1], seen[2]].map(|it| writer.write(it));
    writer
        .text
        .push_str(&format!("    let n = normalize(vec3f({x}, {y}, {z}) + vec3f(0, 1e-9, 0));\n"));
    let names: Vec<_> = seen[3..].iter().map(|it| writer.write(*it)).collect();
    let [uneven, r, g, b, rough, metal] = &names[..] else { return String::new() };
    format!(
        "{}
fn made_look(p: vec3f, open: f32, w: f32) -> MadeLook {{
{}    return MadeLook(n, {uneven}, vec3f({r}, {g}, {b}), {rough}, {metal});
}}
",
        wgsl::FUNCTIONS,
        writer.text
    )
}
