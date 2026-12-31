//! What a window shows: a game that is played here, or the part of a player in one that is played in several
//! places.

use std::time::Duration;

use forja_core::{Game, Input, Simulation};
use forja_schema::InputFrame;
use serde_json::Value;

use crate::envelope::Envelope;
use crate::pace::Pace;
use crate::report::{describe, status_name, with_warnings};

/// What became of a tick that was due.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Played,
    /// Nothing can be played yet.
    #[cfg_attr(
        any(not(feature = "online"), target_arch = "wasm32"),
        expect(dead_code, reason = "a game that is played here never waits")
    )]
    Waiting,
    /// The rules ended the game before.
    Ended,
}

pub(crate) trait Table<'a, G: Game> {
    /// Whether the game stops while its player cannot see it.
    const WAITS_FOR_THE_PLAYER: bool;

    /// Shows the game to `show` as its player sees it.
    fn look<R>(&mut self, show: impl FnOnce(&Simulation<'a, G>) -> R) -> R;
    /// Everything is ready, and the first tick is due `now`.
    fn begin(&mut self, _now: Duration) {}
    /// Time until the next tick.
    fn left(&self, now: Duration) -> Duration;
    /// Does what comes before a tick, just before the devices are read.
    fn prepare(&mut self, _now: Duration) -> Result<(), Envelope> {
        Ok(())
    }
    fn step(&mut self, holds: &InputFrame, now: Duration) -> Step;
    /// The picture of the tick is ready. `begun` is when the last one began to be drawn, if it is new and the
    /// ticks can follow the pictures.
    fn shown(&mut self, _now: Duration, _begun: Option<Duration>) {}
    fn is_over(&mut self) -> bool {
        false
    }
    /// The answer, with its data apart.
    fn finish(self, now: Duration) -> Result<(Envelope, Value), Envelope>;
}

/// A game that is played only here.
pub(crate) struct Alone<'a, G: Game> {
    simulation: Simulation<'a, G>,
    pace: Pace,
}

impl<'a, G: Game> Alone<'a, G> {
    pub(crate) fn new(simulation: Simulation<'a, G>) -> Self {
        Self { simulation, pace: Pace::new(G::TICKS_PER_SECOND, Duration::ZERO) }
    }
}

impl<'a, G: Game> Table<'a, G> for Alone<'a, G> {
    const WAITS_FOR_THE_PLAYER: bool = true;

    fn look<R>(&mut self, show: impl FnOnce(&Simulation<'a, G>) -> R) -> R {
        show(&self.simulation)
    }

    fn begin(&mut self, now: Duration) {
        self.pace = Pace::new(G::TICKS_PER_SECOND, now);
    }

    fn left(&self, now: Duration) -> Duration {
        self.pace.left(now)
    }

    fn step(&mut self, holds: &InputFrame, _now: Duration) -> Step {
        if self.simulation.step(&Input::from(holds)) { Step::Played } else { Step::Ended }
    }

    fn shown(&mut self, now: Duration, begun: Option<Duration>) {
        self.pace.played(now);
        if let Some(begun) = begun {
            self.pace.follow(begun);
        }
    }

    fn finish(self, _now: Duration) -> Result<(Envelope, Value), Envelope> {
        let (simulation, status) = (&self.simulation, self.simulation.status());
        let world = simulation.world();
        let data = describe(world, status, &simulation.forces(), &simulation.sound_loops(), &[])?;
        let summary = format!("{} after {} ticks", status_name(status), world.ticks_played());
        Ok((with_warnings(Envelope::success(summary, Value::Null), world), data))
    }
}
