//! How regular the pictures of a play are. It reads the clock, and no rule sees it.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Duration;

#[cfg(target_arch = "wasm32")]
use forja_platform::Instant;
use serde_json::{Value, json};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

/// A picture that comes this many times later than it should after the one before it is a stutter: the
/// place of one was left empty.
const LATE: f64 = 1.5;
/// A picture that stays this much longer or shorter than the one before it is uneven, which players begin to
/// notice (<https://arxiv.org/abs/2306.01691>) long before a stutter. On a fast screen, where that is a whole
/// picture, half of one.
const UNEVEN: Duration = Duration::from_millis(4);
/// The longest waits, which are listed with their tick.
const WORST_SHOWN: usize = 5;
/// Times are counted in steps, so a play of any length takes the same memory. The first ones, up to half a
/// second, have this many microseconds.
const STEP_MICROS: u64 = 50;
/// The others are longer, for pictures that take seconds with a software driver.
const LONG_STEP_MICROS: u64 = 5_000;
const HALF_A_SECOND: u64 = 500_000;
/// Times above the last step, 50 seconds, count as it. The longest one is kept apart, whole.
const STEPS: usize = 19_900;

/// Tells the time since it was started.
#[derive(Clone, Copy)]
pub(crate) struct Clock(Instant);

/// Many times of the same work.
pub(crate) struct Spread {
    steps: Vec<u64>,
    count: u64,
    longest: Duration,
}

/// A key, button or finger that went down. Times are those of the clock of the play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Press {
    pub(crate) at: Duration,
    /// When the devices were read for the tick that uses it.
    pub(crate) read_at: Duration,
}

/// How long after a press each thing happened.
#[derive(Default)]
struct PressTimes {
    read: Spread,
    drawing: Spread,
    picture: Spread,
    screen: Spread,
}

/// When the pictures of a play were shown and what they took.
#[derive(Default)]
pub(crate) struct PictureTimes {
    between: Spread,
    /// How much each of those times differs from the one before it.
    change: Spread,
    uneven: u64,
    last_wait: Option<Duration>,
    draw: Spread,
    input: Spread,
    presses: PressTimes,
    /// Together, all the times between two pictures.
    watched: Duration,
    late: u64,
    /// The longest waits, the longest first, each with the tick that was shown after it.
    worst: Vec<(Duration, u64)>,
    /// When the last picture was shown, and its tick.
    last: Option<(Duration, u64)>,
    /// How many pictures were each number of ticks after the one before.
    ticks_between: BTreeMap<u64, u64>,
    shown: u64,
    /// The least share of the width and height that was drawn, the last one, and how often it changed.
    resolution: Option<(f32, f32, u64)>,
    /// How many pictures came while each number of them in a second was wanted.
    wanted: BTreeMap<u32, u64>,
}

/// A picture that has just been given to the screen. Times are those of the clock of the play.
pub(crate) struct Shown {
    pub(crate) tick: u64,
    /// When the devices were read for it.
    pub(crate) input_at: Duration,
    /// Those that no picture showed before.
    pub(crate) presses: Vec<Press>,
    /// The longest time that should pass between it and the one before.
    pub(crate) apart: Duration,
    /// Pictures in a second that were wanted. A browser does not choose them.
    pub(crate) wanted: Option<u32>,
    /// When its drawing began and ended. A browser does not say when it ended.
    pub(crate) drawn: Option<(Duration, Duration)>,
    /// The share of the width and height of the window that was drawn, if it may change.
    pub(crate) resolution: Option<f32>,
    /// When it was given to the screen.
    pub(crate) given_at: Duration,
    /// When the screen could take the next one, which is as regular as what is seen.
    pub(crate) at: Duration,
}

impl Clock {
    pub(crate) fn start() -> Self {
        Self(Instant::now())
    }

    pub(crate) fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

impl Default for Spread {
    fn default() -> Self {
        Self { steps: vec![0; STEPS], count: 0, longest: Duration::ZERO }
    }
}

impl Spread {
    pub(crate) fn note(&mut self, time: Duration) {
        let micros = u64::try_from(time.as_micros()).unwrap_or(u64::MAX);
        let short = micros.min(HALF_A_SECOND).div_ceil(STEP_MICROS);
        let long = micros.saturating_sub(HALF_A_SECOND).div_ceil(LONG_STEP_MICROS);
        let step = usize::try_from(short.saturating_add(long)).unwrap_or(STEPS);
        let step = step.min(STEPS.saturating_sub(1));
        if let Some(count) = self.steps.get_mut(step) {
            *count = count.saturating_add(1);
        }
        self.count = self.count.saturating_add(1);
        self.longest = self.longest.max(time);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn count(&self) -> u64 {
        self.count
    }

    /// The time that `percent` of the times do not pass.
    fn percentile(&self, percent: u64) -> Duration {
        let wanted = self.count.saturating_mul(percent).div_ceil(100).max(1);
        let mut seen = 0_u64;
        let step = self.steps.iter().position(|count| {
            seen = seen.saturating_add(*count);
            seen >= wanted
        });
        let step_number = step.unwrap_or_default() as u64;
        let short = HALF_A_SECOND.div_ceil(STEP_MICROS).min(step_number);
        let long = step_number.saturating_sub(short).saturating_mul(LONG_STEP_MICROS);
        let end = Duration::from_micros(short.saturating_mul(STEP_MICROS).saturating_add(long));
        // The last step has no end, and no time passes the longest.
        if step == Some(STEPS.saturating_sub(1)) { self.longest } else { end.min(self.longest) }
    }

    /// In milliseconds; null without any.
    pub(crate) fn describe(&self) -> Value {
        if self.count == 0 {
            return Value::Null;
        }
        json!({
            "middle": milliseconds(self.percentile(50)),
            "percentile_99": milliseconds(self.percentile(99)),
            "longest": milliseconds(self.longest),
        })
    }
}

impl PressTimes {
    fn note(&mut self, press: &Press, picture: &Shown) {
        let after = |moment: Duration| moment.saturating_sub(press.at);
        self.read.note(after(press.read_at));
        self.picture.note(after(picture.given_at));
        // A browser says neither when it draws nor when the screen takes the picture.
        if let Some((begun, _)) = picture.drawn {
            self.drawing.note(after(begun));
            self.screen.note(after(picture.at));
        }
    }

    fn describe(&self) -> Value {
        json!({
            "count": self.picture.count,
            "to_read_ms": self.read.describe(),
            "to_drawing_ms": self.drawing.describe(),
            "to_picture_ms": self.picture.describe(),
            "to_screen_ms": self.screen.describe(),
        })
    }
}

impl PictureTimes {
    pub(crate) fn note(&mut self, picture: &Shown) {
        self.shown = self.shown.saturating_add(1);
        self.input.note(picture.given_at.saturating_sub(picture.input_at));
        for press in &picture.presses {
            self.presses.note(press, picture);
        }
        if let Some((start, end)) = picture.drawn {
            self.draw.note(end.saturating_sub(start));
        }
        if let Some(share) = picture.resolution {
            let (least, last, changes) = self.resolution.unwrap_or((share, share, 0));
            let changes = changes.saturating_add(u64::from(share != last));
            self.resolution = Some((least.min(share), share, changes));
        }
        if let Some(wanted) = picture.wanted {
            let count = self.wanted.entry(wanted).or_default();
            *count = count.saturating_add(1);
        }
        let Some((last, tick)) = self.last.replace((picture.at, picture.tick)) else { return };
        let ticks = self.ticks_between.entry(picture.tick.saturating_sub(tick)).or_default();
        *ticks = ticks.saturating_add(1);
        let wait = picture.at.saturating_sub(last);
        self.between.note(wait);
        self.watched = self.watched.saturating_add(wait);
        if let Some(before) = self.last_wait.replace(wait) {
            let change = wait.abs_diff(before);
            self.change.note(change);
            let is_uneven = change > UNEVEN.min(picture.apart.mul_f64(0.5));
            self.uneven = self.uneven.saturating_add(u64::from(is_uneven));
        }
        if wait > picture.apart.mul_f64(LATE) {
            self.late = self.late.saturating_add(1);
            self.worst.push((wait, picture.tick));
            self.worst.sort_by_key(|(wait, _)| Reverse(*wait));
            self.worst.truncate(WORST_SHOWN);
        }
    }

    /// The time until the next picture does not count, because the player could not see the game.
    pub(crate) fn stopped(&mut self) {
        (self.last, self.last_wait) = (None, None);
    }

    /// The middle time from a press until the screen takes its picture.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn press_to_screen(&self) -> Option<Duration> {
        let times = &self.presses.screen;
        (times.count > 0).then(|| times.percentile(50))
    }

    pub(crate) fn shown(&self) -> u64 {
        self.shown
    }

    pub(crate) fn describe(&self) -> Value {
        let seconds = self.watched.as_secs_f64();
        let rate = if seconds > 0.0 { self.between.count as f64 / seconds } else { 0.0 };
        let worst = self.worst.iter();
        json!({
            "per_second": (rate * 100.0).round() / 100.0,
            "wanted_per_second": self.wanted,
            "between_ms": self.between.describe(),
            "change_ms": self.change.describe(),
            "uneven": self.uneven,
            "ticks_between": self.ticks_between,
            "draw_ms": self.draw.describe(),
            "input_to_picture_ms": self.input.describe(),
            "presses": self.presses.describe(),
            "resolution": self.resolution.map(|(least, last, changes)| {
                json!({ "least": hundredths(least), "last": hundredths(last), "changes": changes })
            }),
            "late": self.late,
            "worst": worst.map(|(wait, tick)| json!({ "tick": tick, "ms": milliseconds(*wait) }))
                .collect::<Vec<_>>(),
        })
    }
}

fn hundredths(share: f32) -> f64 {
    (f64::from(share) * 100.0).round() / 100.0
}

/// With two decimals.
pub(crate) fn milliseconds(time: Duration) -> Value {
    json!((time.as_secs_f64() * 100_000.0).round() / 100.0)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn show(times: &mut PictureTimes, tick: u64, at: Duration) {
        let drawn = Some((at - 3 * MS, at - MS));
        times.note(&Shown {
            tick,
            input_at: at - 5 * MS,
            presses: Vec::new(),
            apart: 16 * MS,
            drawn,
            wanted: Some(if tick < 150 { 60 } else { 30 }),
            resolution: Some(if tick < 150 { 1.0 } else { 0.8 }),
            given_at: at,
            at,
        });
    }

    #[test]
    fn a_play_says_how_regular_its_pictures_were_and_where_they_were_late() {
        let mut times = PictureTimes::default();
        assert_eq!(times.describe()["between_ms"], Value::Null);
        let mut at = 100 * MS;
        for tick in 0..200 {
            at += match tick {
                50 => 40 * MS,
                120 => 700 * MS,
                _ => 16 * MS,
            };
            show(&mut times, tick, at);
        }
        let told = times.describe();
        assert_eq!(times.shown(), 200);
        assert_eq!(told["late"], 2, "{told}");
        let worst = json!([{"tick": 120, "ms": 700.0}, {"tick": 50, "ms": 40.0}]);
        assert_eq!(told["worst"], worst);
        let between = json!({"middle": 16.0, "percentile_99": 40.0, "longest": 700.0});
        assert_eq!(told["between_ms"], between);
        assert_eq!(told["ticks_between"], json!({"1": 199}));
        let change = json!({"middle": 0.0, "percentile_99": 684.0, "longest": 684.0});
        assert_eq!((&told["change_ms"], &told["uneven"]), (&change, &json!(4)), "to each and back");
        let resolution = json!({"least": 0.8, "last": 0.8, "changes": 1});
        assert_eq!(told["resolution"], resolution);
        assert_eq!(told["wanted_per_second"], json!({"60": 150, "30": 50}));
        assert_eq!(told["draw_ms"]["longest"], 2.0);
        assert_eq!(told["input_to_picture_ms"]["longest"], 5.0);
        assert_eq!(told["per_second"], 51.13, "{told}");
    }

    #[test]
    fn uneven_pictures_are_told_at_any_rate_though_none_is_late() {
        // Pictures `apart` milliseconds, each one `more` later and the next as much sooner.
        let uneven = |apart: u32, more: u32| {
            let (mut times, mut at) = (PictureTimes::default(), 100 * MS);
            for picture in 0..100 {
                at += if picture % 2 == 0 { (apart + more) * MS } else { (apart - more) * MS };
                times.note(&Shown {
                    tick: picture,
                    input_at: at,
                    presses: Vec::new(),
                    apart: apart * MS,
                    drawn: None,
                    wanted: None,
                    resolution: None,
                    given_at: at,
                    at,
                });
            }
            let told = times.describe();
            assert_eq!(told["late"], 0, "{told}");
            told["uneven"].as_u64().unwrap()
        };
        assert_eq!([uneven(16, 2), uneven(16, 3)], [0, 98]);
        assert_eq!([uneven(4, 0), uneven(4, 1), uneven(5, 2)], [0, 0, 98]);
    }

    #[test]
    fn a_play_says_how_long_after_each_press_its_picture_came() {
        let mut times = PictureTimes::default();
        assert_eq!(times.describe()["presses"]["to_picture_ms"], Value::Null);
        let mut picture = Shown {
            tick: 1,
            input_at: 108 * MS,
            presses: [100, 104].map(|at| Press { at: at * MS, read_at: 108 * MS }).to_vec(),
            apart: 16 * MS,
            drawn: Some((110 * MS, 113 * MS)),
            wanted: None,
            resolution: None,
            given_at: 114 * MS,
            at: 120 * MS,
        };
        times.note(&picture);
        let of = |middle, longest| json!({"middle": middle, "percentile_99": longest, "longest": longest});
        let told = json!({
            "count": 2, "to_read_ms": of(4.0, 8.0), "to_drawing_ms": of(6.0, 10.0),
            "to_picture_ms": of(10.0, 14.0), "to_screen_ms": of(16.0, 20.0),
        });
        assert_eq!(times.describe()["presses"], told);
        picture.presses.clear();
        times.note(&picture);
        assert_eq!(times.describe()["presses"], told, "a picture without presses adds nothing");
    }

    #[test]
    fn the_time_that_a_game_is_hidden_is_not_a_stutter() {
        let mut times = PictureTimes::default();
        show(&mut times, 1, 100 * MS);
        times.stopped();
        show(&mut times, 2, 9_000 * MS);
        show(&mut times, 3, 9_016 * MS);
        let told = times.describe();
        assert_eq!((&told["late"], &told["between_ms"]["longest"]), (&json!(0), &json!(16.0)));
    }

    #[test]
    fn long_times_are_told_in_longer_steps_and_the_longest_whole() {
        let mut times = Spread::default();
        for time in [3_002, 1_003, 60_000] {
            times.note(time * MS);
        }
        let told = json!({"middle": 3_005.0, "percentile_99": 60_000.0, "longest": 60_000.0});
        assert_eq!(times.describe(), told);
    }
}
