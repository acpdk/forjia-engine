use std::time::Duration;

/// Time that may be made up by playing faster; a longer stop, such as a suspended computer, is
/// skipped.
const LONGEST_CATCH_UP: Duration = Duration::from_millis(250);

/// Decides when each tick of a live game is due. Times count from the start of the game.
pub(crate) struct Pace {
    tick: Duration,
    next: Duration,
}

impl Pace {
    pub(crate) fn new(ticks_per_second: u32) -> Self {
        let tick = Duration::from_secs(1).checked_div(ticks_per_second).unwrap_or(Duration::MAX);
        Self { tick, next: Duration::ZERO }
    }

    /// Time left until the next tick; zero when it is due.
    pub(crate) fn left(&self, now: Duration) -> Duration {
        self.next.saturating_sub(now)
    }

    /// Notes that the tick that was due is played.
    pub(crate) fn played(&mut self, now: Duration) {
        if now.saturating_sub(self.next) > LONGEST_CATCH_UP {
            self.next = now;
        }
        self.next = self.next.saturating_add(self.tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn plays_at_the_rate_of_the_game_and_makes_up_short_delays() {
        let mut pace = Pace::new(100);
        pace.played(Duration::ZERO);
        assert_eq!(pace.left(4 * MS), 6 * MS);
        pace.played(35 * MS);
        pace.played(35 * MS);
        assert_eq!(pace.left(35 * MS), Duration::ZERO);
        pace.played(35 * MS);
        assert_eq!(pace.left(35 * MS), 5 * MS);
    }

    #[test]
    fn a_long_stop_does_not_speed_the_game_up() {
        let mut pace = Pace::new(100);
        pace.played(10_000 * MS);
        assert_eq!(pace.left(10_000 * MS), 10 * MS);
    }
}
