use std::collections::BTreeMap;
use std::time::Duration;

use crate::held::Held;
use crate::{LONGEST_GUESS, begins_at, micros, ticks_in};

/// What a player sends of what they do, as the server takes it.
#[derive(Default)]
pub(crate) struct Inputs {
    /// What arrived for ticks not played yet.
    waiting: BTreeMap<u64, Held>,
    /// The tick after the last that arrived.
    arrived: u64,
    /// Whether anything did.
    pub(crate) has_begun: bool,
    last: Held,
    /// Actions that arrived too late and still have to count.
    owed: Held,
    /// The worst arrival since the last packet to the client.
    pub(crate) arrival: Option<(u64, i64)>,
    /// Ticks in which nothing had arrived yet.
    pub(crate) late: u64,
}

/// The next tick of a server.
#[derive(Clone, Copy)]
pub(crate) struct Next {
    pub(crate) tick: u64,
    /// When it is due, in microseconds.
    pub(crate) due: i64,
    pub(crate) ticks_per_second: u32,
}

impl Inputs {
    /// Of who comes before `tick`.
    pub(crate) fn since(tick: u64) -> Self {
        Self { arrived: tick, ..Self::default() }
    }

    /// Takes what the player did from the tick `first` on. `done` says what was played for them some ticks ago.
    pub(crate) fn receive<'a>(
        &mut self,
        (mut first, holds): (u64, Vec<(u16, Held)>),
        next: Next,
        now: Duration,
        done: impl Fn(u64) -> Option<&'a Held>,
    ) {
        // Nobody can play so far ahead, nor choose again what they did.
        let end = next.tick.saturating_add(ticks_in(LONGEST_GUESS, next.ticks_per_second));
        for (count, held) in holds {
            let after = first.saturating_add(count.into());
            for tick in first.max(self.arrived)..after.min(end) {
                let rest = begins_at(tick, next.ticks_per_second)
                    .saturating_sub(begins_at(next.tick, next.ticks_per_second));
                let early = next.due.saturating_add(rest).saturating_sub(micros(now));
                if self.arrival.is_none_or(|(_, worst)| early < worst) {
                    self.arrival = Some((tick, early));
                }
                self.has_begun = true;
                self.arrived = tick.saturating_add(1);
                if tick >= next.tick {
                    self.waiting.insert(tick, held.clone());
                } else {
                    self.owe(&held, done(next.tick.saturating_sub(tick)));
                }
            }
            first = after;
        }
    }

    /// Something that the player pressed in a tick already played, and that nobody saw, counts in the next one: a
    /// shot is late instead of lost.
    fn owe(&mut self, held: &Held, done: Option<&Held>) {
        if let Some(done) = done {
            self.owed.add_actions(&held.actions_without(done));
        }
        self.last = held.clone();
    }

    /// What the player does in `tick`. If nothing arrived they go on as they were, which is also what the others
    /// guessed, so nobody has to play anything again for it.
    pub(crate) fn take(&mut self, tick: u64) -> Held {
        self.waiting = self.waiting.split_off(&tick);
        match self.waiting.remove(&tick) {
            Some(held) => self.last = held,
            None => self.late = self.late.saturating_add(self.has_begun.into()),
        }
        let mut done = self.last.clone();
        done.add_actions(&std::mem::take(&mut self.owed));
        done
    }

    /// The player does nothing until something arrives.
    pub(crate) fn rest(&mut self, tick: u64) {
        self.waiting = self.waiting.split_off(&tick);
        self.last = Held::default();
    }
}
