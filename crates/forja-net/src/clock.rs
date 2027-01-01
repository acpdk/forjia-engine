use std::collections::VecDeque;
use std::time::Duration;

use crate::{LONGEST_GUESS, begins_at, micros};

/// How long what the server says of one arrival counts.
const REMEMBERED: Duration = Duration::from_secs(2);
/// One in how many arrivals may be later than what the clock prepares for. Being early enough for the
/// very worst would make everybody guess further.
const LATE_ONES: usize = 100;
/// How much sooner than needed the rest should arrive, in microseconds.
const SPARE: i64 = 1_500;
/// Later than it should by more than this, the clock jumps and several ticks are played at once: what
/// arrives late would be worse. Earlier by more than this, it stops for as long.
const JUMP: [i64; 2] = [25_000, -100_000];
/// One in how many a tick is shorter while the clock is late, and longer while it is early. Nobody
/// sees the second, and the first loses less than what arrives late.
const HURRY: i64 = 20;
const CALM: i64 = -100;

/// Decides when a client plays each tick: as late as it can while what its player does still reaches
/// the server in time.
pub(crate) struct Clock {
    ticks_per_second: u32,
    next_at: i64,
    /// How early each of the last ticks was played, compared with a clock that starts at zero.
    lead: VecDeque<(u64, i64)>,
    /// When each arrival was known, and the lead that would have made it just in time.
    needed: VecDeque<(Duration, i64)>,
}

impl Clock {
    /// The first tick is due `now`.
    pub(crate) fn new(ticks_per_second: u32, now: Duration) -> Self {
        let (lead, needed) = (VecDeque::new(), VecDeque::new());
        Self { ticks_per_second, next_at: micros(now), lead, needed }
    }

    /// When the next tick is due.
    pub(crate) fn next_at(&self) -> Duration {
        Duration::from_micros(u64::try_from(self.next_at).unwrap_or_default())
    }

    /// Tick `tick` is played now, at the time it was due.
    pub(crate) fn played(&mut self, tick: u64) {
        let lead = begins_at(tick, self.ticks_per_second).saturating_sub(self.next_at);
        self.lead.push_back((tick, lead));
        if self.lead.len() > self.ticks_per_second as usize {
            self.lead.pop_front();
        }
        let length = begins_at(1, self.ticks_per_second);
        let after = tick.saturating_add(1);
        let next = begins_at(after, self.ticks_per_second).saturating_sub(lead);
        self.next_at = match self.wanted_lead() {
            None => next,
            Some(wanted) => {
                let missing = wanted.saturating_sub(lead);
                let (slower, faster) = (length / CALM, length / HURRY);
                let [late, early] = JUMP;
                let is_far = missing > late || missing < early;
                next.saturating_sub(if is_far { missing } else { missing.clamp(slower, faster) })
            }
        };
    }

    /// No tick can be played now: it is tried again after a tick. What was known of the arrivals was of a
    /// connection that is no longer so.
    pub(crate) fn wait(&mut self) {
        self.needed.clear();
        self.next_at = self.next_at.saturating_add(begins_at(1, self.ticks_per_second));
    }

    /// The server says that `tick` arrived `early` microseconds before it was needed.
    pub(crate) fn note_arrival(&mut self, now: Duration, (tick, early): (u64, i64)) {
        let Some((_, lead)) = self.lead.iter().rev().find(|(played, _)| *played == tick) else {
            return;
        };
        // What was held in a broken connection until it came back says nothing of how long a packet takes, and
        // no clock may be so far ahead.
        if early.saturating_neg() > micros(LONGEST_GUESS) {
            return;
        }
        self.needed.push_back((now, lead.saturating_sub(early)));
        while self.needed.front().is_some_and(|(at, _)| now.saturating_sub(*at) > REMEMBERED) {
            self.needed.pop_front();
        }
    }

    fn wanted_lead(&self) -> Option<i64> {
        let mut needed: Vec<i64> = self.needed.iter().map(|(_, lead)| *lead).collect();
        needed.sort_unstable_by(|one, other| other.cmp(one));
        Some(needed.get(needed.len() / LATE_ONES)?.saturating_add(SPARE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_hurries_for_a_slow_connection_and_not_for_one_that_was_broken() {
        let next_after = |late: i64| {
            let mut clock = Clock::new(100, Duration::ZERO);
            clock.played(0);
            clock.note_arrival(Duration::ZERO, (0, late.saturating_neg()));
            clock.played(1);
            clock.next_at
        };
        // Tick 2 is due at 20 ms if nothing is late.
        assert_eq!(next_after(-SPARE), 20_000);
        assert_eq!(next_after(200_000), 20_000 - 200_000 - SPARE);
        assert_eq!(next_after(900_000), 20_000);
    }
}
