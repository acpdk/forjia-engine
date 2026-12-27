use std::collections::BTreeSet;

use forja_schema::{Diagnostic, InputLog, Scene};
use serde::Serialize;

use crate::{HashError, MAX_TICKS_PER_SECOND, World};

/// The rules of one game.
pub trait Game {
    /// The game's own state, such as the score. Every field takes part in the replay check.
    type State: Serialize;
    /// What a player can do, usually an `enum`.
    type Action: Copy + Ord + 'static;
    /// Every action with its name in input logs.
    const ACTIONS: &'static [(&'static str, Self::Action)];
    /// Ticks in one second of game time, from 1 to [`MAX_TICKS_PER_SECOND`]. An input waits for
    /// the next tick, so a faster game answers sooner and costs more.
    const TICKS_PER_SECOND: u32 = 120;
    /// Game time of one tick, in seconds.
    const TICK_SECONDS: f32 = 1.0 / Self::TICKS_PER_SECOND as f32;

    /// What this game needs from a scene and `scene` does not have.
    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic>;
    /// The game's own state before the first tick.
    fn start(&self, scene: &Scene) -> Self::State;
    /// Advances the game by one tick with the actions held in it.
    fn step(&self, world: &mut World<Self::State>, actions: &Actions<Self::Action>);
    /// Whether the game goes on.
    fn status(&self, world: &World<Self::State>) -> Status;
}

/// The names a game accepts in input logs.
pub fn action_names<G: Game>() -> Vec<&'static str> {
    G::ACTIONS.iter().map(|(name, _)| *name).collect()
}

/// The actions a player holds during one tick.
#[derive(Clone, Debug)]
pub struct Actions<A>(BTreeSet<A>);

impl<A: Copy + Ord + 'static> Actions<A> {
    /// Whether the player holds `action`.
    pub fn is_held(&self, action: A) -> bool {
        self.0.contains(&action)
    }

    fn at(inputs: &InputLog, tick: u64, known: &[(&str, A)]) -> Self {
        let held = inputs.actions_at(tick);
        let known = known.iter().filter(|(name, _)| held.contains(name));
        Self(known.map(|(_, action)| *action).collect())
    }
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
    actions: Actions<G::Action>,
    actions_change_at: u64,
}

impl<'a, G: Game> Simulation<'a, G> {
    /// Starts a game. Both files must be valid: `parse_scene` and `parse_input_log` check them.
    pub fn new(game: &'a G, scene: &Scene, inputs: &'a InputLog) -> Self {
        const {
            assert!(G::TICKS_PER_SECOND >= 1 && G::TICKS_PER_SECOND <= MAX_TICKS_PER_SECOND);
        }
        Self {
            game,
            inputs,
            world: World::new(scene, game.start(scene)),
            actions: Actions::at(inputs, 0, G::ACTIONS),
            actions_change_at: inputs.next_change(0),
        }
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
        let tick = self.world.tick();
        if tick >= self.inputs.ticks || self.status() != Status::Playing {
            return false;
        }
        if tick >= self.actions_change_at {
            self.actions = Actions::at(self.inputs, tick, G::ACTIONS);
            self.actions_change_at = self.inputs.next_change(tick);
        }
        self.game.step(&mut self.world, &self.actions);
        self.world.advance();
        true
    }

    /// Plays until `tick`, or until the game or the log ends.
    pub fn run_until(&mut self, tick: u64) {
        while self.world.tick() < tick && self.step() {}
    }
}

/// The first tick at which two plays of the same game differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Divergence {
    /// Ticks simulated when the worlds were first different.
    pub tick: u64,
}

/// Plays the whole game, then plays it again, and compares world and status after every tick.
///
/// It finds state that survives from one play to the next. It cannot find a value that stays the
/// same while the program runs, such as one read from the computer.
///
/// # Errors
/// When the game's own state cannot be serialized.
pub fn first_divergence<G: Game>(
    game: &G,
    scene: &Scene,
    inputs: &InputLog,
) -> Result<Option<Divergence>, HashError> {
    let first = fingerprints(game, scene, inputs)?;
    let second = fingerprints(game, scene, inputs)?;
    let same = first.iter().zip(&second).take_while(|(one, other)| one == other).count();
    let identical = same == first.len() && same == second.len();
    Ok((!identical).then_some(Divergence { tick: same as u64 }))
}

/// The world's hash and the status before the first tick and after each one.
fn fingerprints<G: Game>(
    game: &G,
    scene: &Scene,
    inputs: &InputLog,
) -> Result<Vec<(u64, Status)>, HashError> {
    let mut simulation = Simulation::new(game, scene, inputs);
    let mut found = vec![(simulation.world.hash()?, simulation.status())];
    while simulation.step() {
        found.push((simulation.world.hash()?, simulation.status()));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_EVENTS;
    use forja_schema::{Camera, InputSpan, Projection};
    use std::cell::Cell;

    /// Runs `rule` each tick; its `Cell` survives between plays, as a global variable would.
    struct Leaky {
        kept: Cell<u32>,
        rule: fn(&Cell<u32>, &mut World<f32>),
        ending: fn(&Cell<u32>) -> Status,
    }

    impl Leaky {
        fn with_rule(rule: fn(&Cell<u32>, &mut World<f32>)) -> Self {
            Self { kept: Cell::new(0), rule, ending: |_| Status::Playing }
        }
    }

    impl Game for Leaky {
        type State = f32;
        type Action = ();
        const ACTIONS: &'static [(&'static str, ())] = &[("wait", ())];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, scene: &Scene) -> f32 {
            scene.background[0]
        }
        fn step(&self, world: &mut World<f32>, _: &Actions<()>) {
            (self.rule)(&self.kept, world);
        }
        fn status(&self, _: &World<f32>) -> Status {
            (self.ending)(&self.kept)
        }
    }

    fn count(kept: &Cell<u32>) -> u32 {
        kept.replace(kept.get().saturating_add(1))
    }

    fn scene(seed: u64) -> Scene {
        let projection = Projection::Orthographic { height: 1.0 };
        let camera = Camera { position: [0.0, 1.0, 1.0], target: [0.0; 3], projection };
        Scene { format: 1, seed, background: [0.0; 3], camera, entities: Vec::new() }
    }

    fn log(ticks: u64) -> InputLog {
        InputLog { format: 1, ticks, spans: Vec::new() }
    }

    fn divergence(game: &Leaky) -> Option<u64> {
        first_divergence(game, &scene(1), &log(50)).unwrap().map(|found| found.tick)
    }

    #[test]
    fn finds_the_tick_where_hidden_state_leaks_in() {
        let pure = Leaky::with_rule(|_, world| world.state = world.random_u32() as f32);
        assert_eq!(divergence(&pure), None);
        let state = Leaky::with_rule(|kept, world| world.state = count(kept) as f32);
        assert_eq!(divergence(&state), Some(1));
        let high_score = Leaky::with_rule(|kept, world| {
            kept.set(kept.get().max(world.random_u32()));
            world.state = kept.get() as f32;
        });
        assert_eq!(divergence(&high_score), Some(1));
        let not_finite = Leaky::with_rule(|kept, world| {
            world.state = if count(kept) < 50 { f32::NAN } else { f32::INFINITY };
        });
        assert_eq!(divergence(&not_finite), Some(1));
        let event = Leaky::with_rule(|kept, world| world.emit("counted", &count(kept).to_string()));
        assert_eq!(divergence(&event), Some(1));
    }

    #[test]
    fn finds_an_ending_that_depends_on_the_play_before() {
        let mut game = Leaky::with_rule(|kept, _| {
            count(kept);
        });
        game.ending = |kept| if kept.get() < 60 { Status::Playing } else { Status::Won };
        assert_eq!(divergence(&game), Some(10));
    }

    #[test]
    fn stops_at_the_end_of_the_log_and_depends_on_the_seed() {
        let game = Leaky::with_rule(|_, world| world.state = world.random_u32() as f32);
        let log = log(3);
        let play = |seed| {
            let mut simulation = Simulation::new(&game, &scene(seed), &log);
            simulation.run_until(u64::MAX);
            assert_eq!(simulation.world().tick(), 3);
            simulation.world().hash().unwrap()
        };
        assert_eq!(play(1), play(1));
        assert_ne!(play(1), play(2));
    }

    #[test]
    fn holds_actions_exactly_during_their_spans() {
        struct Recorder;
        impl Game for Recorder {
            type State = Vec<u64>;
            type Action = ();
            const ACTIONS: &'static [(&'static str, ())] = &[("wait", ())];
            fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
                Vec::new()
            }
            fn start(&self, _: &Scene) -> Vec<u64> {
                Vec::new()
            }
            fn step(&self, world: &mut World<Vec<u64>>, actions: &Actions<()>) {
                if actions.is_held(()) {
                    world.state.push(world.tick());
                }
            }
            fn status(&self, _: &World<Vec<u64>>) -> Status {
                Status::Playing
            }
        }
        let span = |from, to| InputSpan { from, to, actions: ["wait".to_string()].into() };
        let mut log = log(20);
        log.spans = vec![span(0, 2), span(5, 7), span(6, 9), span(19, 20)];
        let mut simulation = Simulation::new(&Recorder, &scene(1), &log);
        simulation.run_until(u64::MAX);
        assert_eq!(simulation.world().state, [0, 1, 5, 6, 7, 8, 19]);
    }

    #[test]
    fn keeps_the_last_events() {
        let game = Leaky::with_rule(|_, world| world.emit("ticked", "clock"));
        let log = log(MAX_EVENTS as u64 + 5);
        let mut simulation = Simulation::new(&game, &scene(1), &log);
        simulation.run_until(u64::MAX);
        let world = simulation.world();
        assert_eq!((world.events().len(), world.events_total()), (MAX_EVENTS, log.ticks));
        assert_eq!(world.events().last().unwrap().tick, log.ticks);
    }
}
