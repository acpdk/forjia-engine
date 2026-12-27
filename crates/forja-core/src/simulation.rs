use std::collections::BTreeSet;

use forja_schema::{Diagnostic, InputLog, Scene};
use serde::Serialize;

use crate::World;

/// The rules of one game.
pub trait Game {
    /// The game's own state, such as the score. Every field takes part in the replay check.
    type State: Serialize + Clone + Default;
    /// Every action a player can hold.
    const ACTIONS: &'static [&'static str];

    /// What this game needs from a scene and `scene` does not have.
    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic>;
    /// Advances the game by one tick with the actions held in it.
    fn step(&self, world: &mut World<Self::State>, actions: &BTreeSet<&str>);
    /// Whether the game goes on.
    fn status(&self, world: &World<Self::State>) -> Status;
}

/// Whether a game goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// It goes on.
    Playing,
    /// The player reached the end.
    Won,
    /// The player failed.
    Lost,
}

/// A game being played from an input log.
pub struct Simulation<'a, G: Game> {
    game: &'a G,
    inputs: &'a InputLog,
    world: World<G::State>,
}

impl<'a, G: Game> Simulation<'a, G> {
    /// Starts a game. Both files must be valid: `parse_scene` and `parse_input_log` check them.
    pub fn new(game: &'a G, scene: &Scene, inputs: &'a InputLog) -> Self {
        Self { game, inputs, world: World::new(scene, G::State::default()) }
    }

    /// The current world.
    pub fn world(&self) -> &World<G::State> {
        &self.world
    }

    /// Whether the game goes on.
    pub fn status(&self) -> Status {
        self.game.status(&self.world)
    }

    /// Plays one tick. Returns false, and changes nothing, once the game or the log has ended.
    pub fn step(&mut self) -> bool {
        if self.world.tick >= self.inputs.ticks || self.status() != Status::Playing {
            return false;
        }
        let actions = self.inputs.actions_at(self.world.tick);
        self.game.step(&mut self.world, &actions);
        self.world.tick = self.world.tick.saturating_add(1);
        true
    }

    /// Plays until `tick`, or until the game or the log ends.
    pub fn run_until(&mut self, tick: u64) {
        while self.world.tick < tick && self.step() {}
    }
}

/// The first tick at which two plays of the same game differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Divergence {
    /// Ticks simulated when the worlds were first different.
    pub tick: u64,
}

/// Plays the same game twice and compares the whole world after every tick.
///
/// # Errors
/// When the game's own state cannot be written as JSON.
pub fn first_divergence<G: Game>(
    game: &G,
    scene: &Scene,
    inputs: &InputLog,
) -> Result<Option<Divergence>, serde_json::Error> {
    let mut first = Simulation::new(game, scene, inputs);
    let mut second = Simulation::new(game, scene, inputs);
    loop {
        if first.world.hash()? != second.world.hash()? {
            return Ok(Some(Divergence { tick: first.world.tick }));
        }
        let (first_goes_on, second_goes_on) = (first.step(), second.step());
        if !first_goes_on && !second_goes_on {
            return Ok(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_schema::{Camera, Projection};
    use std::cell::Cell;

    /// Counts ticks; `leak` is shared between plays, as a global variable would be.
    struct Counter {
        leak_from: u64,
        leak: Cell<u32>,
    }

    impl Game for Counter {
        type State = u32;
        const ACTIONS: &'static [&'static str] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn step(&self, world: &mut World<u32>, _: &BTreeSet<&str>) {
            world.state = world.random_u32();
            if world.tick >= self.leak_from {
                self.leak.set(self.leak.get().saturating_add(1));
                world.state = self.leak.get();
            }
        }
        fn status(&self, _: &World<u32>) -> Status {
            Status::Playing
        }
    }

    fn scene(seed: u64) -> Scene {
        let projection = Projection::Orthographic { height: 1.0 };
        let camera = Camera { position: [0.0, 1.0, 1.0], target: [0.0; 3], projection };
        Scene { format: 1, seed, background: [0.0; 3], camera, entities: Vec::new() }
    }

    fn log(ticks: u64) -> InputLog {
        InputLog { format: 1, ticks, spans: Vec::new() }
    }

    #[test]
    fn finds_the_tick_where_hidden_state_leaks_in() {
        let pure = Counter { leak_from: u64::MAX, leak: Cell::new(0) };
        assert_eq!(first_divergence(&pure, &scene(1), &log(50)).unwrap(), None);
        let leaky = Counter { leak_from: 5, leak: Cell::new(0) };
        let found = first_divergence(&leaky, &scene(1), &log(50)).unwrap();
        assert_eq!(found, Some(Divergence { tick: 6 }));
    }

    #[test]
    fn stops_at_the_end_of_the_log_and_depends_on_the_seed() {
        let game = Counter { leak_from: u64::MAX, leak: Cell::new(0) };
        let log = log(3);
        let play = |seed| {
            let mut simulation = Simulation::new(&game, &scene(seed), &log);
            simulation.run_until(u64::MAX);
            assert_eq!(simulation.world().tick, 3);
            simulation.world().hash().unwrap()
        };
        assert_eq!(play(1), play(1));
        assert_ne!(play(1), play(2));
    }
}
