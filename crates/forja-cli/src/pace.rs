#![cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "the page holds the pictures of a browser")
)]

use std::time::Duration;

/// Time that may be made up by playing faster; a longer stop, such as a suspended computer, is
/// skipped.
const LONGEST_CATCH_UP: Duration = Duration::from_millis(250);

/// Pictures in a second of the slowest usual screen.
pub(crate) const USUAL: u32 = 60;
/// A screen this much slower than a whole number of times that rate still counts as it, such as one of
/// 59.94.
const RATE_ERROR: f64 = 0.05;
/// How much sooner than the screen the clock lets a picture go when the screen itself holds each one.
/// Two clocks are never equal, and this one would otherwise make a picture miss its place.
const SOONER: f64 = 0.98;
/// Pictures in a row that only the clock held, after which the screen is known to hold none. If it did, the
/// clock of [`SOONER`] would have met it before.
const FREE_PICTURES: u32 = 120;
/// A screen that takes a picture sooner than this did not make it wait.
const LONGEST_FREE: Duration = Duration::from_millis(1);
/// Time that a picture still waits for the screen when it begins later to have newer input. One that takes
/// up to this much longer than the others is not late.
const MARGIN: Duration = Duration::from_millis(4);
/// Seconds that a picture that took long is remembered.
const REMEMBERED: usize = 5;
/// Most that a tick moves to be ready for a picture, as a share of it: nobody sees that the game goes this
/// much faster or slower.
const MOST_MOVED: f64 = 0.005;
/// How much of what is missing each tick moves.
const MOVED_AT_ONCE: f64 = 0.1;
/// Time that a tick should be ready before its picture, for what the system delays either of them.
const SPARE: Duration = Duration::from_micros(700);
/// How fast a tick that took long is forgotten.
const FORGOTTEN: f64 = 0.995;

/// Decides when each tick of a live game is due. Times are those of one clock.
pub(crate) struct Pace {
    tick: Duration,
    next: Duration,
    /// Seconds from when a tick is due until its picture is ready.
    work: f64,
}

impl Pace {
    /// The first tick is due `now`.
    pub(crate) fn new(ticks_per_second: u32, now: Duration) -> Self {
        let tick = Duration::from_secs(1).checked_div(ticks_per_second).unwrap_or(Duration::MAX);
        Self { tick, next: now, work: 0.0 }
    }

    /// Time left until the next tick; zero when it is due.
    pub(crate) fn left(&self, now: Duration) -> Duration {
        self.next.saturating_sub(now)
    }

    /// Notes that the tick that was due is played and its picture is ready.
    pub(crate) fn played(&mut self, now: Duration) {
        let work = now
            .saturating_sub(self.next)
            .min(self.tick.checked_div(2).unwrap_or_default())
            .as_secs_f64();
        self.work = work.max(self.work * FORGOTTEN);
        if now.saturating_sub(self.next) > LONGEST_CATCH_UP {
            self.next = now;
        }
        self.next = self.next.saturating_add(self.tick);
    }

    /// Moves the next ticks little by little, so that one is ready just before each picture begins, as
    /// the last one did at `picture`. So pictures show new input, and all go on by as many ticks.
    pub(crate) fn follow(&mut self, picture: Duration) {
        let tick = self.tick.as_secs_f64();
        let ready = self.next.saturating_add(SPARE).as_secs_f64() + self.work;
        let after = picture.as_secs_f64() - ready;
        // The nearest tick, before or after.
        let missing = after - (after / tick).round() * tick;
        let most = tick * MOST_MOVED;
        let moved = (missing * MOVED_AT_ONCE).clamp(-most, most);
        let by = Duration::from_secs_f64(moved.abs());
        self.next =
            if moved < 0.0 { self.next.saturating_sub(by) } else { self.next.saturating_add(by) };
    }
}

/// Decides when each picture is chosen and drawn, so that all of them stay equally long on the screen.
/// Times are those of one clock.
#[derive(Default)]
pub(crate) struct PicturePace {
    next: Duration,
    /// Pictures in a row that the clock held and the screen did not.
    free: u32,
    /// The least time that pictures would wait for the screen if they began at once, in each of the last
    /// seconds, with the newest first.
    spare: [Duration; REMEMBERED],
    /// Pictures of the newest of those seconds, and how many it should have.
    counted: u32,
    wanted: u32,
    /// How much later than at once the last picture began.
    delay: Duration,
}

impl PicturePace {
    /// Time left until the next picture.
    pub(crate) fn left(&self, now: Duration) -> Duration {
        self.next.saturating_sub(now)
    }

    /// Notes that a picture begins now.
    pub(crate) fn begun(&mut self, now: Duration, rate: Rate) {
        self.wanted = rate.wanted;
        let step = rate.step(self.free < FREE_PICTURES);
        // After a late one the next ones are not hurried: they would be as uneven.
        if now.saturating_sub(self.next).saturating_mul(2) > step {
            self.next = now;
        }
        self.next = self.next.saturating_add(step);
    }

    /// Notes when a picture was drawn, and when the screen could take the next one. That one begins as
    /// late as is safe, so that its input is new.
    pub(crate) fn drawn(&mut self, ended: Duration, now: Duration) {
        let waited = now.saturating_sub(ended);
        if waited > LONGEST_FREE {
            self.free = 0;
        } else if !self.left(now).is_zero() {
            self.free = self.free.saturating_add(1);
        }
        let spare = waited.saturating_add(self.delay);
        if self.counted == 0 {
            self.spare.rotate_right(1);
        }
        if let Some(newest) = self.spare.first_mut() {
            *newest = if self.counted == 0 { spare } else { spare.min(*newest) };
        }
        self.counted = self.counted.saturating_add(1).checked_rem(self.wanted).unwrap_or_default();
        let least = self.spare.iter().min().copied().unwrap_or_default();
        self.delay =
            if waited > LONGEST_FREE { least.saturating_sub(MARGIN) } else { Duration::ZERO };
        self.next = self.next.max(now.saturating_add(self.delay));
    }
}

/// How often pictures should come.
#[derive(Clone, Copy)]
pub(crate) struct Rate {
    /// Pictures in a second that the game or the player asks for.
    pub(crate) wanted: u32,
    /// Those that the screen shows, if it is known.
    pub(crate) screen: Option<f64>,
    /// Whether the screen takes each picture at once, though it is cut in two.
    pub(crate) tears: bool,
}

impl Rate {
    /// Time that a picture has to be drawn, so that none is missing.
    pub(crate) fn budget(self) -> Duration {
        let unknown = self.screen().is_none() && !self.tears;
        let wanted = if unknown { self.wanted.min(USUAL) } else { self.wanted };
        Self { wanted, ..self }.step(false)
    }

    /// The same with a picture for each tick, unless the screen would then show some ticks twice.
    pub(crate) fn fastest(self, ticks_per_second: u32) -> Self {
        let fastest = Self { wanted: ticks_per_second, ..self };
        let ticks = fastest.budget().as_secs_f64() * f64::from(ticks_per_second);
        if ticks >= 1.0 - RATE_ERROR { fastest } else { self }
    }

    /// The longest time that should pass from one picture to the next.
    pub(crate) fn apart(self) -> Duration {
        self.budget().max(Duration::from_secs(1).checked_div(self.wanted).unwrap_or_default())
    }

    /// Whether pictures always go on by the same number of ticks, or nearly.
    pub(crate) fn fits_ticks(self, ticks_per_second: u32) -> bool {
        let ticks = self.step(false).as_secs_f64() * f64::from(ticks_per_second);
        ticks >= 1.0 - MOST_MOVED && (ticks - ticks.round()).abs() <= ticks * MOST_MOVED
    }

    /// The rate of the screen, if it is known and holds the pictures.
    fn screen(self) -> Option<f64> {
        let slowest = if self.tears { f64::from(self.wanted) } else { 1.0 };
        self.screen.filter(|rate| rate.is_finite() && *rate >= slowest)
    }

    /// Time from one picture to the next: as many whole turns of the screen as fit in the wanted pictures
    /// per second or a few more. For 60, a screen of 144 shows 72, because 60 would stay 2 turns some times
    /// and 3 others. If the screen holds each picture, a little less.
    fn step(self, may_hold: bool) -> Duration {
        let wanted = f64::from(self.wanted.max(1));
        let rate = self.screen().unwrap_or(wanted);
        let turns = (rate / wanted + RATE_ERROR).floor().max(1.0);
        let sooner = if turns > 1.0 || !may_hold { 1.0 } else { SOONER };
        // A slower screen holds the pictures by itself.
        let slowest = wanted.min(USUAL.into()) * (1.0 - RATE_ERROR);
        Duration::from_secs_f64(sooner * turns / rate.max(slowest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn rate(wanted: u32, screen: Option<f64>) -> Rate {
        Rate { wanted, screen, tears: false }
    }

    /// Pictures in a second.
    fn shown(rate: Rate) -> f64 {
        (1.0 / rate.step(false).as_secs_f64() * 10.0).round() / 10.0
    }

    #[test]
    fn plays_at_the_rate_of_the_game_and_makes_up_short_delays() {
        let mut pace = Pace::new(100, Duration::ZERO);
        pace.played(Duration::ZERO);
        assert_eq!(pace.left(4 * MS), 6 * MS);
        pace.played(35 * MS);
        pace.played(35 * MS);
        assert_eq!(pace.left(35 * MS), Duration::ZERO);
        pace.played(35 * MS);
        assert_eq!(pace.left(35 * MS), 5 * MS);
    }

    #[test]
    fn pictures_stay_equally_long_on_any_screen() {
        let shown =
            |screen| (1.0 / rate(60, screen).step(true).as_secs_f64() * 10.0).round() / 10.0;
        // The screen holds each picture, and the clock is a little faster.
        assert_eq!([None, Some(60.0), Some(59.94)].map(shown), [61.2, 61.2, 61.2]);
        assert_eq!([Some(75.0), Some(100.0)].map(shown), [76.5, 102.0]);
        // The clock holds them for a whole number of turns.
        let fast = [119.88, 120.0, 144.0, 165.0, 240.0].map(|screen| shown(Some(screen)));
        assert_eq!(fast, [59.9, 60.0, 72.0, 82.5, 60.0]);
        assert_eq!([Some(30.0), Some(0.0), Some(f64::NAN)].map(shown), [58.2, 61.2, 61.2]);
    }

    #[test]
    fn a_game_that_asks_for_more_pictures_gets_what_the_screen_can_show() {
        let on = |wanted, screens: [f64; 4]| screens.map(|it| shown(rate(wanted, Some(it))));
        assert_eq!(on(120, [60.0, 120.0, 144.0, 240.0]), [60.0, 120.0, 144.0, 120.0]);
        assert_eq!(on(240, [60.0, 144.0, 240.0, 360.0]), [60.0, 144.0, 240.0, 360.0]);
        assert_eq!(shown(rate(30, Some(60.0))), 30.0);
        let tears = Rate { tears: true, ..rate(240, Some(60.0)) };
        assert_eq!(shown(tears), 240.0, "a screen that is not waited for does not hold them");
    }

    #[test]
    fn the_fastest_rate_has_a_new_tick_in_each_picture() {
        let on = |ticks, screen| shown(rate(60, Some(screen)).fastest(ticks));
        assert_eq!([60.0, 120.0, 240.0].map(|it| on(120, it)), [60.0, 120.0, 120.0]);
        assert_eq!([on(120, 144.0), on(720, 144.0)], [72.0, 144.0], "120 would be seen twice");
    }

    #[test]
    fn a_picture_is_late_by_what_the_game_and_the_screen_ask_for() {
        let millis = |time: Duration| (time.as_secs_f64() * 1e4).round() / 10.0;
        let times = |wanted, screen| {
            let rate = rate(wanted, screen);
            (millis(rate.budget()), millis(rate.apart()))
        };
        assert_eq!(times(60, Some(60.0)), (16.7, 16.7));
        assert_eq!(times(60, Some(144.0)), (13.9, 16.7));
        assert_eq!(times(240, Some(60.0)), (16.7, 16.7), "the screen has no place for more");
        assert_eq!(times(240, Some(240.0)), (4.2, 4.2));
        assert_eq!(times(240, None), (16.7, 16.7), "nobody knows if it has");
    }

    #[test]
    fn without_a_screen_that_holds_them_pictures_go_as_the_clock() {
        let (mut pace, mut now) = (PicturePace::default(), Duration::ZERO);
        let mut show = |pictures: u32, by_screen: bool| {
            let first = now;
            for _ in 0..pictures {
                pace.begun(now, rate(60, Some(60.0)));
                pace.drawn(now, now + if by_screen { 2 * MS } else { Duration::ZERO });
                now += pace.left(now);
            }
            (now - first).as_secs_f64() / f64::from(pictures) * 60.0
        };
        assert!((show(FREE_PICTURES, false) - SOONER).abs() < 1e-6);
        assert!((show(100, false) - 1.0).abs() < 1e-6);
        show(1, true);
        assert!((show(100, false) - SOONER).abs() < 1e-6, "the screen holds them now");
    }

    #[test]
    fn a_picture_begins_as_late_as_is_safe() {
        let refresh = Duration::from_secs_f64(1.0 / 60.0);
        let (mut pace, mut now, mut late) = (PicturePace::default(), Duration::ZERO, 0);
        let mut taken = Duration::ZERO;
        // How old the last picture was when the screen took it, after some that take `work`.
        let mut show = |pictures: u32, work: Duration| {
            let mut age = Duration::ZERO;
            for _ in 0..pictures {
                pace.begun(now, rate(60, Some(60.0)));
                let (begun, ended) = (now, now + work);
                let last = taken;
                while taken < ended || taken == last {
                    taken += refresh;
                }
                late += u32::from(taken - last > refresh);
                pace.drawn(ended, taken);
                age = taken - begun;
                now = taken + pace.left(taken);
            }
            (age, late)
        };
        let (age, late) = show(500, 5 * MS);
        assert!(age < 10 * MS && late == 0, "{age:?} {late}");
        assert_eq!(show(1, 8 * MS).1, 0, "a longer one is still on time");
        assert_eq!(show(1, 12 * MS).1, 1, "a much longer one is not");
        assert_eq!(show(100, 12 * MS).1, 1, "but the next ones are");
    }

    #[test]
    fn a_tick_is_ready_just_before_each_picture() {
        // A screen a little slower than 60, and ticks that take a millisecond.
        let picture = Duration::from_secs_f64(1.001 / 60.0);
        let mut pace = Pace::new(120, Duration::ZERO);
        let (mut due, mut begins) = (Vec::new(), Vec::new());
        let mut next_picture = 5 * MS;
        while begins.len() < 600 {
            let now = pace.next;
            due.push(now + MS);
            pace.played(now + MS);
            if next_picture <= pace.next {
                begins.push(next_picture);
                pace.follow(next_picture);
                next_picture += picture;
            }
        }
        for begin in &begins[400..] {
            let ready = due.iter().rfind(|ready| *ready <= begin).unwrap();
            let age = *begin - *ready;
            assert!(age > SPARE / 2 && age < 2 * SPARE, "{age:?}");
        }
        let is_even = |screen| rate(60, Some(screen)).fits_ticks(120);
        assert_eq!([60.0, 59.94, 120.0, 240.0].map(is_even), [true; 4]);
        assert_eq!([75.0, 144.0, 165.0].map(is_even), [false; 3]);
        let is_even = |screen| rate(120, Some(screen)).fits_ticks(720);
        assert_eq!([60.0, 120.0, 144.0, 240.0, 360.0].map(is_even), [true; 5]);
        assert!(!rate(60, None).fits_ticks(50), "fewer ticks than pictures");
    }

    #[test]
    fn a_late_picture_does_not_hurry_the_next_ones() {
        let mut pace = PicturePace::default();
        let screen = rate(60, Some(120.0));
        let step = screen.step(true);
        assert_eq!(pace.left(Duration::ZERO), Duration::ZERO);
        pace.begun(Duration::ZERO, screen);
        assert_eq!(pace.left(5 * MS), step - 5 * MS);
        pace.begun(step + MS, screen);
        assert_eq!(pace.left(step + MS), step - MS, "a short delay is made up");
        pace.begun(1_000 * MS, screen);
        assert_eq!(pace.left(1_000 * MS), step, "a long one is not");
    }

    #[test]
    fn a_long_stop_does_not_speed_the_game_up() {
        let mut pace = Pace::new(100, Duration::ZERO);
        pace.played(10_000 * MS);
        assert_eq!(pace.left(10_000 * MS), 10 * MS);
    }
}
