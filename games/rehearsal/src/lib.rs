//! Experiment, not a game: somebody walks through a village as a player would, each seed another way.
//!
//! Places are where pictures take long and can be learnt. A crowd that wanders and explosions that come at
//! random can not.

#![forbid(unsafe_code)]
#![allow(clippy::arithmetic_side_effects)]

use forja_core::{Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, Emitter, Scene};
use serde::{Deserialize, Serialize};

const EYES: f32 = 1.7;
const SPEED: f32 = 6.0;
/// Radians per second.
const TURN: f32 = 2.5;
const CROWD: &str = "crowd";
const BLAST: &str = "blast";

/// The rules of the experiment.
pub struct Walk;

/// Nothing can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Never {}

/// What the walk remembers.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct State {
    at: Vec3,
    goal: Vec3,
    yaw: f32,
    /// Where the head turns apart from the path.
    glance: f32,
    /// Ticks to stand still at the goal.
    rest: u32,
    crowd_goal: Vec<Vec3>,
    next_blast: u64,
    blast: u32,
}

impl Game for Walk {
    type State = State;
    type Action = Never;
    type Axis = Never;
    const ACTIONS: &'static [(&'static str, Never)] = &[];
    const AXES: &'static [(&'static str, Never)] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn start(&self, _: &Scene) -> State {
        State { next_blast: 300, ..State::default() }
    }

    fn step(&self, world: &mut World<State>, _: &Input<Self>) {
        walk(world);
        crowd(world);
        blasts(world);
    }

    fn status(&self, _: &World<State>) -> Status {
        Status::Playing
    }
}

/// From 0 to 1.
fn share(world: &mut World<State>) -> f32 {
    (world.random_u32() >> 8) as f32 / 16_777_216.0
}

/// Most goals are the marks of the scene, as in a level with things to do; others are anywhere.
fn goal(world: &mut World<State>) -> Vec3 {
    let marks = world.ids_with_tag("mark");
    let around = Vec3::new(share(world) - 0.5, 0.0, share(world) - 0.5);
    if share(world) < 0.2 || marks.is_empty() {
        return around * 70.0;
    }
    let chosen = marks.get(world.random_u32() as usize % marks.len());
    let mark = chosen.and_then(|id| world.bodies.get(id)).map(|it| it.position);
    mark.unwrap_or_default() * Vec3::new(1.0, 0.0, 1.0) + around * 8.0
}

fn walk(world: &mut World<State>) {
    if world.tick() == 0 {
        world.state.at = goal(world);
        world.state.goal = goal(world);
    }
    let missing = world.state.goal - world.state.at;
    if missing.length() < 0.5 {
        if world.state.rest == 0 {
            world.state.goal = goal(world);
            world.state.rest = world.random_u32() % 240;
        }
        world.state.rest = world.state.rest.saturating_sub(1);
    } else {
        world.state.at += missing.normalize() * SPEED * Walk::TICK_SECONDS;
    }
    if world.tick().is_multiple_of(180) {
        world.state.glance = (share(world) - 0.5) * 2.0;
    }
    let it = &mut world.state;
    if missing.length() > 0.5 {
        let wanted = missing.x.atan2(missing.z) + it.glance;
        let turn = (wanted - it.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        let most = TURN * Walk::TICK_SECONDS;
        it.yaw += turn.clamp(-most, most);
    }
    let eyes = it.at + Vec3::new(0.0, EYES, 0.0);
    let ahead = Vec3::new(it.yaw.sin(), -0.05, it.yaw.cos());
    world.camera.position = eyes.into();
    world.camera.target = (eyes + ahead).into();
}

fn crowd(world: &mut World<State>) {
    let ids = world.ids_with_tag(CROWD);
    for (index, id) in ids.iter().enumerate() {
        let here = world.bodies.get(id).map(|it| it.position).unwrap_or_default();
        let old = world.state.crowd_goal.get(index).copied();
        let goal = match old {
            Some(goal) if (goal - here).length() > 0.5 => goal,
            _ => {
                // They go about together, so that they are a crowd.
                let middle = world.state.crowd_goal.first().copied().unwrap_or_default();
                let far = if index == 0 { 60.0 } else { 6.0 };
                let by = Vec3::new(share(world) - 0.5, 0.0, share(world) - 0.5) * far;
                let base = if index == 0 { Vec3::ZERO } else { middle };
                let goal = base * Vec3::new(1.0, 0.0, 1.0) + by + Vec3::Y * here.y;
                match world.state.crowd_goal.get_mut(index) {
                    Some(place) => *place = goal,
                    None => world.state.crowd_goal.push(goal),
                }
                goal
            }
        };
        if let Some(body) = world.bodies.get_mut(id) {
            body.position += (goal - here).normalize_or_zero() * 3.0 * Walk::TICK_SECONDS;
        }
    }
}

/// Explosions in front of the player, one each 4 to 14 seconds.
fn blasts(world: &mut World<State>) {
    if world.tick() < world.state.next_blast {
        return;
    }
    world.state.next_blast = world.tick() + 480 + u64::from(world.random_u32() % 1_200);
    let ids = world.ids_with_tag(BLAST);
    let id = ids.get(world.state.blast as usize % ids.len().max(1)).cloned().unwrap_or_default();
    world.state.blast += 1;
    let distance = 3.0 + 5.0 * share(world);
    let yaw = world.state.yaw;
    let place = world.state.at + Vec3::new(yaw.sin(), 0.0, yaw.cos()) * distance + Vec3::Y;
    let start = world.tick();
    if let Some(body) = world.bodies.get_mut(&id) {
        body.position = place;
        body.emitter = Some(Emitter { effect: BLAST.to_owned(), start });
    }
}
