


use std::collections::BTreeMap;

use forja_core::{Body, Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, Forces, Scene};
use serde::{Deserialize, Serialize};

const PLAYER: &str = "player";
const GUARD: &str = "guard";
const COIN: &str = "coin";
const PLAYER_SPEED: f32 = 4.0;
const GUARD_SPEED: f32 = 2.0;
/// The guard may turn once per second.
const TICKS_BETWEEN_TURNS: u64 = Collector::TICKS_PER_SECOND as u64;
/// The gamepad shakes when the guard is nearer than this, in metres.
const ALARM_DISTANCE: f32 = 2.0;
/// Half the side of the square nobody can leave.
const ARENA_HALF: f32 = 5.0;

/// The rules of the game.
pub struct Collector(pub u8);

/// What the player can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Move {
    /// Towards -x.
    Left,
    /// Towards +x.
    Right,
    /// Towards -z, away from the camera.
    Up,
    /// Towards +z.
    Down,
}

/// Where the player leans, for sticks and wheels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stick {
    /// -1 is left, 1 is right.
    X,
    /// -1 is up, 1 is down.
    Y,
}

/// What the rules remember between ticks.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Score {
    /// Coins collected so far.
    pub coins: u32,
    /// Memory of the faults: neither the hash nor the search sees it.
    #[serde(skip)]
    pub memory: [u64; 3],
    /// Whether the guard touched the player.
    pub caught: bool,
    /// Where the guard walks.
    pub guard_direction: Vec3,
    /// The level after this one, if there is any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_level: Option<String>,
}

impl Game for Collector {
    type State = Score;
    type Action = Move;
    type Axis = Stick;
    const ACTIONS: &'static [(&'static str, Move)] =
        &[("left", Move::Left), ("right", Move::Right), ("up", Move::Up), ("down", Move::Down)];
    const AXES: &'static [(&'static str, Stick)] = &[("x", Stick::X), ("y", Stick::Y)];

    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        for id in [PLAYER, GUARD] {
            match scene.entities.iter().find(|entity| entity.id == id) {
                None => found.push(Diagnostic::new(
                    "missing_entity",
                    "entities",
                    format!("there is no entity with id `{id}`"),
                    format!("Add an entity with \"id\": \"{id}\"."),
                )),
                Some(entity) if entity.tags.contains(COIN) => found.push(Diagnostic::new(
                    "not_a_coin",
                    "entities",
                    format!("`{id}` has the tag `coin`, so it would be collected"),
                    "Remove the tag.",
                )),
                Some(_) => {}
            }
        }
        if !scene.entities.iter().any(|entity| entity.tags.contains(COIN)) {
            found.push(Diagnostic::new(
                "missing_coin",
                "entities",
                "no entity has the tag `coin`, so there is nothing to win",
                "Add at least one entity with \"tags\": [\"coin\"].",
            ));
        }
        found
    }

    fn start(&self, scene: &Scene) -> Score {
        Score { next_level: scene.levels.first().cloned(), ..Score::default() }
    }

    fn enter(&self, world: &mut World<Score>, scene: &Scene, _: &BTreeMap<String, Body>) {
        world.state.next_level = scene.levels.first().cloned();
    }

    fn step(&self, world: &mut World<Score>, input: &Input<Self>) {
        let coins_before = world.state.coins;
        let had: Vec<String> = world.ids_with_tag(COIN);
        walk(world, PLAYER, direction_of(input) * PLAYER_SPEED);
        self.wrong_walk(world, input);
        if world.tick().is_multiple_of(TICKS_BETWEEN_TURNS) {
            world.state.guard_direction = random_direction(world);
        }
        walk(world, GUARD, world.state.guard_direction * GUARD_SPEED);
        collect_coins(world, self.0 == 1 && moves_diagonally(input));
        self.wrong_coins(world, input, coins_before, &had);
        if touches(world, PLAYER, GUARD) {
            world.state.caught = true;
            world.emit("player_caught", PLAYER);
        } else if world.ids_with_tag(COIN).is_empty()
            && let Some(level) = world.state.next_level.clone()
        {
            world.enter(&level);
        }
    }

    fn forces(&self, world: &World<Score>) -> Forces {
        let (player, guard) = (world.bodies.get(PLAYER), world.bodies.get(GUARD));
        let distance = player.zip(guard).map(|(a, b)| a.position.distance(b.position));
        let rumble = 1.0 - distance.unwrap_or(ALARM_DISTANCE) / ALARM_DISTANCE;
        Forces { rumble: rumble.max(0.0), ..Forces::default() }
    }

    fn status(&self, world: &World<Score>) -> Status {
        if world.state.caught {
            Status::Lost
        } else if world.ids_with_tag(COIN).is_empty() {
            Status::Won
        } else {
            Status::Playing
        }
    }
}

fn direction_of(input: &Input<Collector>) -> Vec3 {
    let axis = |negative, positive, stick| {
        input.axis(stick) + f32::from(u8::from(input.is_held(positive)))
            - f32::from(u8::from(input.is_held(negative)))
    };
    let x = axis(Move::Left, Move::Right, Stick::X);
    let z = axis(Move::Up, Move::Down, Stick::Y);
    Vec3::new(x, 0.0, z).clamp_length_max(1.0)
}

fn random_direction(world: &mut World<Score>) -> Vec3 {
    match world.random_u32() % 4 {
        0 => Vec3::X,
        1 => Vec3::NEG_X,
        2 => Vec3::Z,
        _ => Vec3::NEG_Z,
    }
}

fn walk(world: &mut World<Score>, id: &str, velocity: Vec3) {
    if let Some(body) = world.bodies.get_mut(id) {
        let moved = body.position + velocity * Collector::TICK_SECONDS;
        let limit = Vec3::new(ARENA_HALF, f32::MAX, ARENA_HALF);
        body.position = moved.clamp(-limit, limit);
    }
}

fn collect_coins(world: &mut World<Score>, silent: bool) {
    for coin in world.ids_with_tag(COIN) {
        if touches(world, PLAYER, &coin) {
            if !silent {
                world.emit("coin_collected", &coin);
            }
            world.bodies.remove(&coin);
            world.state.coins = world.state.coins.saturating_add(1);
        }
    }
}

fn touches(world: &World<Score>, first: &str, second: &str) -> bool {
    let (first, second) = (world.bodies.get(first), world.bodies.get(second));
    first.zip(second).is_some_and(|(first, second)| first.overlaps(second))
}

/// The faults put on purpose, from easy to hard. 0 is the right game.
pub const FAULTS: &[(u8, &str, &str)] = &[
    (1, "easy", "a coin taken while walking diagonally gives no event"),
    (2, "easy", "the left wall does not stop the player"),
    (3, "medium", "the far wall does not stop the player"),
    (4, "medium", "the coins taken in the opposite order give one point too many, without event"),
    (5, "hard", "the far left corner sends the player to the middle"),
    (6, "hard", "taking a coin while holding left and right loses the points"),
    (7, "very hard", "with 2 coins, after 2 seconds still, the first step is 10 times longer"),
    (8, "very hard", "visiting three corners in order gives a point without event"),
];

fn moves_diagonally(input: &Input<Collector>) -> bool {
    let way = direction_of(input);
    way.x != 0.0 && way.z != 0.0
}

impl Collector {
    fn wrong_walk(&self, world: &mut World<Score>, input: &Input<Self>) {
        let way = direction_of(input);
        let Some(player) = world.bodies.get_mut(PLAYER) else { return };
        let at = player.position;
        match self.0 {
            2 if at.x <= -ARENA_HALF && way.x < 0.0 => player.position.x -= 0.03,
            3 if at.z <= -ARENA_HALF && way.z < 0.0 => player.position.z -= 0.03,
            5 if at.x <= -ARENA_HALF && at.z <= -ARENA_HALF => player.position = Vec3::ZERO,
            7 if way == Vec3::ZERO && world.state.coins == 2 => world.state.memory[0] += 1,
            7 => {
                if world.state.memory[0] >= 240 {
                    player.position -= way * 0.3;
                }
                world.state.memory[0] = 0;
            }
            8 => {
                let corner = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)];
                let next = world.state.memory[0] as usize;
                if let Some((x, z)) = corner.get(next)
                    && at.x * x >= 4.5
                    && at.z * z >= 4.5
                {
                    world.state.memory[0] += 1;
                    if next == 2 {
                        world.state.coins += 1;
                    }
                }
            }
            _ => {}
        }
    }

    fn wrong_coins(&self, world: &mut World<Score>, input: &Input<Self>, before: u32, had: &[String]) {
        if world.state.coins == before {
            return;
        }
        let left = world.ids_with_tag(COIN);
        let taken = had.iter().find(|id| !left.contains(id)).map_or("", String::as_str);
        if self.0 == 4 {
            let order = ["coin_3", "coin_2", "coin_1"];
            let next = world.state.memory[0] as usize;
            if order.get(next) == Some(&taken) {
                world.state.memory[0] += 1;
                if next == 2 {
                    world.state.coins += 1; // 4 coins: more than the promise allows.
                }
            }
        }
        if self.0 == 6 && input.is_held(Move::Left) && input.is_held(Move::Right) && before > 0 {
            world.state.coins = 0;
        }
    }
}
