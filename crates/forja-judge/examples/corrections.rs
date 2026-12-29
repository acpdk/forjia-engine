//! Tries whether small corrections, kept for each zone of a level, bring the light of the engine near the
//! right one: with cameras that were not used to find them, and after something changed.
//!
//!     cargo run --profile optimized -p forja-judge --example corrections -- SCENE.json room|yard
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "an experiment, not a part of the engine"
)]

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use forja_assets::Model;
use forja_judge::{Judge, Reference, compare, engine_light};
use forja_render::{Art, Frame, Item, PlacedLamp, PlacedModel, Renderer};
use forja_schema::{Camera, Look, Projection, Scene, Shape};
use glam::{EulerRot, Quat, Vec3};

const SIZE: (u32, u32) = (256, 144);
const PATHS: u32 = 48;
/// Bytes of a colour in the graphics card (RGB9E5), and of the place of a cell in a table.
const BYTES_OF_COLOR: usize = 4;
const BYTES_OF_PLACE: usize = 4;

/// What is kept in each zone.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// The light that lacks or is too much.
    Added,
    /// By how much to multiply the one of the engine.
    Times,
    /// The right light itself, instead of the one of the engine: baked light.
    Baked,
}

/// Six colours in each corner of a grid, one for each way that a surface looks.
struct Grid {
    side: f32,
    cells: HashMap<Cell, [[f32; 3]; 6]>,
}

type Cell = [i32; 3];

struct Sample {
    place: Vec3,
    normal: Vec3,
    right: Vec3,
    engine: Vec3,
}

impl Grid {
    /// The corners that a point of a surface reads, and how much of each one.
    fn reads(&self, place: Vec3, normal: Vec3) -> impl Iterator<Item = (Cell, usize, f32)> + use<> {
        // A little away from the surface, not to read what is behind it.
        let at = (place + normal * self.side * 0.3) / self.side;
        let first = at.floor();
        let part = at - first;
        (0..8).flat_map(move |index| {
            let corner = [index & 1, (index >> 1) & 1, index >> 2];
            let near = (0..3).map(|it| if corner[it] == 1 { part[it] } else { 1.0 - part[it] });
            let near: f32 = near.product();
            let cell: Cell = std::array::from_fn(|it| first[it] as i32 + corner[it]);
            (0..3).map(move |axis| {
                let face = axis * 2 + usize::from(normal[axis] < 0.0);
                (cell, face, near * normal[axis] * normal[axis])
            })
        })
    }

    fn read(&self, place: Vec3, normal: Vec3, nothing: f32) -> Vec3 {
        let (mut sum, mut all) = (Vec3::ZERO, 0.0);
        for (cell, face, share) in self.reads(place, normal) {
            if let Some(found) =
                self.cells.get(&cell).map(|it| it[face]).filter(|it| it[0].is_finite())
            {
                sum += Vec3::from(found) * share;
                all += share;
            }
        }
        // Where no camera was, the engine stays as it is.
        if all < 0.05 { Vec3::splat(nothing) } else { sum / all }
    }

    /// The numbers with which reading gives the nearest to `values`, by small steps.
    fn fit(side: f32, samples: &[Sample], value: impl Fn(&Sample) -> (Vec3, f32)) -> Self {
        let mut grid = Self { side, cells: HashMap::new() };
        for step in 0..12 {
            let mut sums: HashMap<(Cell, usize), (Vec3, f32)> = HashMap::new();
            for sample in samples {
                let (value, counts) = value(sample);
                let now = if step == 0 {
                    Vec3::ZERO
                } else {
                    grid.read(sample.place, sample.normal, 0.0)
                };
                for (cell, face, share) in grid.reads(sample.place, sample.normal) {
                    let sum = sums.entry((cell, face)).or_default();
                    sum.0 += (value - now) * (share * counts);
                    sum.1 += share * counts;
                }
            }
            for ((cell, face), (sum, all)) in sums {
                if all > 0.02 {
                    let kept = &mut grid.cells.entry(cell).or_insert([[f32::NAN; 3]; 6])[face];
                    let before = if kept[0].is_finite() { Vec3::from(*kept) } else { Vec3::ZERO };
                    *kept = (before + sum / all).into();
                }
            }
        }
        grid
    }

    fn bytes(&self) -> usize {
        self.cells.len() * (6 * BYTES_OF_COLOR + BYTES_OF_PLACE)
    }
}

/// A picture of the engine and the right one.
struct Shot {
    right: Reference,
    engine: [Vec<Vec3>; 2],
}

struct Lab {
    renderer: Renderer,
    models: std::collections::BTreeMap<String, Model>,
}

impl Lab {
    fn shoot(&self, frame: &Frame, camera: &Camera) -> Shot {
        let frame = Frame { camera: camera.clone(), ..frame.clone() };
        let right = Judge::new(&frame, &self.models).picture(SIZE.0, SIZE.1, PATHS);
        let engine = engine_light(&self.renderer, &frame, SIZE).unwrap();
        Shot { right, engine }
    }
}

impl Shot {
    /// The light from all sides that arrives at each pixel, by what its surface would send of it.
    fn samples(&self) -> Vec<Sample> {
        let points = self.right.points.iter().enumerate();
        let found = points.filter_map(|(at, point)| {
            let point = point.as_ref()?;
            let sends = point.matt + point.reflection;
            // At an edge the pixel of the engine may show another thing.
            let is_dark = sends.min_element() < 0.02;
            (!is_dark).then(|| Sample {
                place: point.place,
                normal: point.normal,
                right: (self.right.light[at] - self.right.direct[at]) / sends,
                engine: (self.engine[0][at] - self.engine[1][at]).max(Vec3::ZERO) / sends,
            })
        });
        found.collect()
    }

    /// How many levels the picture is off with a correction.
    fn levels(&self, look: Option<&Look>, correct: impl Fn(Vec3, Vec3, Vec3, Vec3) -> Vec3) -> f32 {
        let mut whole = self.engine[0].clone();
        for (at, light) in whole.iter_mut().enumerate() {
            let Some(point) = &self.right.points[at] else { continue };
            let direct = self.engine[1][at];
            let around = (*light - direct).max(Vec3::ZERO);
            let sends = point.matt + point.reflection;
            *light = direct + correct(around, sends, point.place, point.normal).max(Vec3::ZERO);
        }
        compare(&self.right, [&whole, &self.engine[1]], look, 12).tiles
    }
}

fn apply(grid: &Grid, kind: Kind) -> impl Fn(Vec3, Vec3, Vec3, Vec3) -> Vec3 {
    move |around, sends, place, normal| {
        let nothing = if kind == Kind::Times { 1.0 } else { 0.0 };
        let kept = grid.read(place, normal, nothing);
        match kind {
            Kind::Added => around + kept * sends,
            Kind::Times => around * kept,
            Kind::Baked => kept * sends,
        }
    }
}

fn frame_of(scene: &Scene) -> Frame {
    let mut frame = Frame::new(scene.camera.clone(), scene.background);
    frame.sun = scene.sun.clone().unwrap_or_default();
    (frame.sky, frame.look) = (scene.sky.clone(), scene.look.clone());
    (frame.tick, frame.tick_seconds) = (3, 1.0 / 120.0);
    for (id, entity) in (1..).zip(&scene.entities) {
        let [x, y, z] = entity.rotation.map(f32::to_radians);
        let item = Item {
            id,
            shape: entity.shape,
            position: entity.position,
            rotation: Quat::from_euler(EulerRot::ZYX, z, y, x).to_array(),
            size: entity.size,
            color: entity.color,
        };
        if let Some(lamp) = entity.lamp.clone() {
            frame.lamps.push(PlacedLamp { lamp, item });
        }
        if entity.room {
            frame.rooms.push(item);
        }
        if let Some(model) = entity.model.clone() {
            let (animation, expression) = (entity.animation.clone(), entity.expression.clone());
            frame.models.push(PlacedModel { model, animation, expression, item });
        } else if entity.lamp.is_none() && !entity.room && entity.emitter.is_none() {
            frame.items.push(item);
        }
    }
    frame
}

/// Cameras spread over a box, always the same.
fn cameras(low: Vec3, high: Vec3, count: u32, first: u32) -> Vec<Camera> {
    let part = |index: u32, step: f32| (0.5 + (index + first) as f32 * step).fract();
    let camera = |index| {
        let at = Vec3::new(part(index, 0.8192), part(index, 0.6710), part(index, 0.5497));
        let position = low + (high - low) * at;
        let angle = part(index, 0.618_034) * std::f32::consts::TAU;
        let down = -0.5 + 0.6 * part(index, 0.7549);
        let target = position + Vec3::new(angle.cos(), down, angle.sin());
        let projection = Projection::Perspective { fov_degrees: 75.0 };
        Camera { position: position.into(), target: target.into(), projection }
    };
    (0..count).map(camera).collect()
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let path = Path::new(&arguments[0]);
    let is_yard = arguments[1] == "yard";
    let scene = Scene::clone(&serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap());
    let folder = path.parent().unwrap();
    let load =
        |(name, file): (&String, &String)| (name.clone(), Model::load(folder, file).unwrap());
    let models: std::collections::BTreeMap<_, _> = scene.models.iter().map(load).collect();
    let frame = frame_of(&scene);
    let mut renderer = Renderer::new().unwrap();
    let looks = frame.look.iter().cloned().collect();
    renderer.load(&Art { models: models.clone(), looks, ..Art::default() }).unwrap();
    let lab = Lab { renderer, models };
    let (low, high) = if is_yard {
        (Vec3::new(-7.0, 1.0, -4.5), Vec3::new(7.0, 3.0, 8.0))
    } else {
        (Vec3::new(-2.4, 0.9, -1.0), Vec3::new(2.4, 2.5, 2.6))
    };

    let start = Instant::now();
    let learned: Vec<Shot> =
        cameras(low, high, 14, 0).iter().map(|it| lab.shoot(&frame, it)).collect();
    let samples: Vec<Sample> = learned.iter().flat_map(Shot::samples).step_by(5).collect();
    println!("learned from {} pixels in {:.1} s", samples.len(), start.elapsed().as_secs_f32());
    // One number for each colour, for the whole level.
    let all =
        samples.iter().fold([Vec3::ZERO; 2], |sum, it| [sum[0] + it.right, sum[1] + it.engine]);
    let gain = all[0] / all[1];
    println!("one gain for the whole level: {gain:.2}");

    let sides = [1.0, 0.5];
    let start = Instant::now();
    let grids: Vec<(Kind, Grid)> = sides
        .iter()
        .flat_map(|side| {
            let added = Grid::fit(*side, &samples, |it| (it.right - it.engine, 1.0));
            // Its own weight, so that dark pixels do not make it jump.
            let times = {
                let right = Grid::fit(*side, &samples, |it| (it.right, 1.0));
                let engine = Grid::fit(*side, &samples, |it| (it.engine, 1.0));
                let cells = right.cells.iter().map(|(cell, right)| {
                    let engine = engine.cells[cell];
                    let ratio = |face: usize| {
                        std::array::from_fn(|it| {
                            ((right[face][it] + 0.002) / (engine[face][it] + 0.002)).clamp(0.0, 6.0)
                        })
                    };
                    let faces: [[f32; 3]; 6] = std::array::from_fn(ratio);
                    let is_known = |face: usize| right[face][0].is_finite();
                    (
                        *cell,
                        std::array::from_fn(
                            |it| if is_known(it) { faces[it] } else { [f32::NAN; 3] },
                        ),
                    )
                });
                Grid { side: *side, cells: cells.collect() }
            };
            let baked = Grid::fit(*side, &samples, |it| (it.right, 1.0));
            [(Kind::Added, added), (Kind::Times, times), (Kind::Baked, baked)]
        })
        .collect();
    println!("fitted in {:.1} s", start.elapsed().as_secs_f32());
    for (kind, grid) in grids.iter().filter(|it| it.0 == Kind::Added) {
        println!("  {kind:?} {} m: {} cells, {} bytes", grid.side, grid.cells.len(), grid.bytes());
    }

    let block = |position: [f32; 3], size: [f32; 3], color: [f32; 3]| Item {
        id: 9_999,
        shape: Shape::Box,
        position,
        rotation: [0.0, 0.0, 0.0, 1.0],
        size,
        color,
    };
    let mut person = frame.clone();
    let mut moved = frame.clone();
    let mut closed = frame.clone();
    let mut dimmed = frame.clone();
    dimmed.sun.color = dimmed.sun.color.map(|it| it * 0.25);
    dimmed.lamps.iter_mut().for_each(|it| it.lamp.color = it.lamp.color.map(|it| it * 0.25));
    if let Some(sky) = &mut dimmed.sky {
        for color in [&mut sky.top, &mut sky.horizon, &mut sky.ground] {
            *color = color.map(|it| it * 0.25);
        }
    }
    let mut turned = frame.clone();
    if is_yard {
        person.items.push(block([1.5, 0.85, 3.0], [0.5, 1.7, 0.35], [0.2, 0.25, 0.4]));
        // A cart as large as a van, and the sun on the other side.
        moved.items.push(block([1.0, 1.3, 1.5], [4.5, 2.6, 2.0], [0.7, 0.15, 0.1]));
        closed.items.push(block([0.0, 5.0, 0.0], [18.0, 0.3, 14.0], [0.5; 3]));
        turned.sun.direction[0] *= -1.0;
        turned.sun.direction[2] *= -1.0;
    } else {
        person.items.push(block([-1.7, 0.85, 1.9], [0.5, 1.7, 0.35], [0.2, 0.25, 0.4]));
        // A cupboard in the middle, the window almost closed, and the light from another side.
        moved.items.push(block([-0.4, 1.0, 0.5], [1.2, 2.0, 0.5], [0.15, 0.25, 0.8]));
        closed.items.push(block([3.1, 1.75, 0.0], [0.15, 1.5, 2.2], [0.5; 3]));
        turned.sun.direction = [0.5, 0.3, 0.6];
        for it in &mut turned.lamps {
            it.item.position = [1.9, 0.6, 1.6];
        }
    }
    let states = [
        ("as it was learned", &frame),
        ("a person came", &person),
        ("something large came", &moved),
        ("the opening closed", &closed),
        ("all light a quarter", &dimmed),
        ("light from another side", &turned),
    ];
    let mut tests = cameras(low, high, 4, 100);
    tests.push(scene.camera.clone());
    println!("levels off, mean of {} new cameras", tests.len());
    print!("{:26}{:>7}{:>7}{:>7}", "", "noise", "engine", "gain");
    grids.iter().for_each(|(kind, grid)| print!("{:>11}", format!("{kind:?}{}", grid.side)));
    println!();
    for (name, state) in states {
        let shots: Vec<Shot> = tests.iter().map(|it| lab.shoot(state, it)).collect();
        let look = state.look.as_ref();
        let mean = |of: &dyn Fn(&Shot) -> f32| {
            (shots.iter().map(|it| of(it).powi(2)).sum::<f32>() / shots.len() as f32).sqrt()
        };
        let noise = mean(&|it| compare(&it.right, [&it.engine[0], &it.engine[1]], look, 12).noise);
        let engine = mean(&|it| it.levels(look, |around, _, _, _| around));
        let gained = mean(&|it| it.levels(look, |around, _, _, _| around * gain));
        print!("{name:26}{noise:7.1}{engine:7.1}{gained:7.1}");
        for (kind, grid) in &grids {
            print!("{:11.1}", mean(&|it| it.levels(look, apply(grid, *kind))));
        }
        println!();
    }
}
