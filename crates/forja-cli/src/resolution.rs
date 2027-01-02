//! Draws fewer pixels when the next picture would be late, and more again as soon as they fit.
//!
//! What the last pictures took says what one with every pixel would take now, and from it how many pixels
//! fit. What each change of size did says how much of the time goes with the pixels.

use std::collections::VecDeque;
use std::time::Duration;

pub(crate) use forja_render::LEAST_RESOLUTION as LEAST;

const STEP: f32 = 0.05;
/// Share of its time that a picture may take. It is not all of it, because the next one may take longer.
const MOST: f64 = 0.97;
/// How far under that a new size should leave it, so that the size does not change all the time.
const SLACK: f64 = 0.04;
/// How much more is left for each part by which pictures took longer than foreseen, and the most.
const CAREFUL: f64 = 1.5;
const MOST_CAREFUL: f64 = 0.2;
/// How fast what was not foreseen is learned and forgotten, and the longest that counts of one picture.
const SURPRISED: f64 = 0.03;
const MOST_SURPRISED: f64 = 0.25;
/// The last pictures, which say what the next one takes.
const LAST: usize = 4;
/// How many pictures ahead a scene that gets heavier is followed.
const AHEAD: f64 = 1.5;
/// Pictures in a row that must leave time for more pixels before they are drawn.
const WINDOW: usize = 20;
/// The most that the share goes up at once.
const MOST_RISE: f32 = 0.25;
/// Pictures before and after a change that say how much of the time goes with the pixels.
const PAIR: usize = 2;
/// Pictures among which so many that are late are too many. One alone has another cause.
const COUNTED: u32 = 60;
const MOST_LATE: u32 = 3;
/// The first pictures of a level, which wait for the driver to prepare its shaders.
const WARM_UP: u32 = 30;
/// Share of the time that does not go with the pixels, until changes tell it, and how sure that is.
const USUAL_FIXED: f64 = 0.3;
const SURE: f64 = 0.05;
const UNTOLD: (f64, f64) = (USUAL_FIXED * SURE, SURE);
/// How much of what older changes told is kept with each new one.
const KEPT: f64 = 0.8;
/// Fewer pixels do not help if more of the time than this does not go with them, once a large change told it.
const HELPS: f64 = 0.93;
const LARGE: f64 = 0.3;
/// Windows to wait after more pixels were too many, which double each time until some are not. After fewer
/// pixels did not help, the longest, which doubles too.
const SHORTEST_PATIENCE: u32 = 1;
const LONGEST_PATIENCE: u32 = 192;

/// Whether pictures are in time with no fewer pixels than are possible and help.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    InTime,
    /// The next one will be late.
    Foreseen,
    /// Several were.
    Late,
}

/// The share of the width and height of the window at which things are drawn.
pub(crate) struct Resolution {
    share: f32,
    /// The smallest that it may be now.
    least: f32,
    /// The last pictures, up to a window: what each took, as a share of its time, and the share of its size.
    drawn: VecDeque<(f64, f32)>,
    /// Pictures since the last change or try of one.
    since: usize,
    /// Pictures that are counted since the last change, and those of them that were late.
    counted: u32,
    late: u32,
    warm_up: u32,
    /// What a whole picture was foreseen to take, and how much longer the last ones took, as a share.
    foreseen: Option<f64>,
    surprise: f64,
    /// What the pictures before the last change took, and their share.
    before: Option<(f64, f32)>,
    /// What changes told of how much does not go with the pixels: the sums of least squares.
    told: (f64, f64),
    /// Windows until a change up is tried, or one down after one that did not help.
    rest: Rest,
    patience: u32,
    down_patience: u32,
    /// The share before the last change, if it was up and not long ago.
    raised_from: Option<f32>,
    /// Whether the last change was back to every pixel, because fewer did not help.
    gave_up: bool,
    /// The last share that was too much soon after it was raised to it, and the one before it.
    too_much: f32,
    was_enough: f32,
}

#[derive(Default)]
struct Rest {
    up: u32,
    down: u32,
}

impl Default for Resolution {
    fn default() -> Self {
        Self {
            share: 1.0,
            least: LEAST,
            drawn: VecDeque::with_capacity(WINDOW),
            since: 0,
            counted: 0,
            late: 0,
            warm_up: WARM_UP,
            foreseen: None,
            surprise: 0.0,
            before: None,
            told: UNTOLD,
            rest: Rest::default(),
            patience: SHORTEST_PATIENCE,
            down_patience: LONGEST_PATIENCE,
            raised_from: None,
            gave_up: false,
            too_much: f32::MAX,
            was_enough: LEAST,
        }
    }
}

impl Resolution {
    /// The share to draw the next picture at, in a scene that asks for `most`.
    pub(crate) fn share(&self, most: f32) -> f32 {
        self.share.min(most)
    }

    /// The next pictures are of another level.
    pub(crate) fn start_level(&mut self) {
        *self = Self { share: self.share, ..Self::default() };
    }

    /// The next pictures have another budget, and the first is drawn at `share`.
    pub(crate) fn start_rate(&mut self, share: f32) {
        self.change(share);
        self.forget_times();
        self.rest = Rest::default();
    }

    /// The next pictures take another time with the same pixels.
    pub(crate) fn forget_times(&mut self) {
        self.drawn.clear();
        (self.since, self.counted, self.late) = (0, 0, 0);
        (self.before, self.foreseen) = (None, None);
    }

    /// Notes that a picture took `time` to draw, of the `budget` it had, when it may be drawn at the `least`
    /// or at the `most` share.
    pub(crate) fn note(
        &mut self,
        time: Duration,
        budget: Duration,
        (least, most): (f32, f32),
    ) -> Fit {
        if self.warm_up > 0 {
            self.warm_up = self.warm_up.saturating_sub(1);
            return Fit::InTime;
        }
        self.least = least;
        self.share = self.share.min(most);
        self.add(time.as_secs_f64() / budget.as_secs_f64());
        if self.since == PAIR
            && let Some(helps) = self.learn()
            && self.goes_back(helps)
        {
            self.change(most);
            self.gave_up = true;
            return Fit::InTime;
        }
        // Until the second picture after a change one alone would decide.
        let whole = self.next();
        let is_foreseen =
            self.drawn.len() >= PAIR && whole * self.part(self.share) > self.wanted() + SLACK;
        if is_foreseen && self.rest.down == 0 && self.share > least {
            self.lower(whole);
            return Fit::InTime;
        }
        let is_late = self.late >= MOST_LATE;
        if self.since >= WINDOW {
            self.end_window(most);
        }
        match (is_late, is_foreseen) {
            (true, _) => Fit::Late,
            (_, true) => Fit::Foreseen,
            _ => Fit::InTime,
        }
    }

    /// Adds a picture that took this share of its time.
    fn add(&mut self, took: f64) {
        if let Some(foreseen) = self.foreseen {
            let longer = took / (foreseen * self.part(self.share)).max(f64::EPSILON) - 1.0;
            self.surprise += (longer.clamp(0.0, MOST_SURPRISED) - self.surprise) * SURPRISED;
        }
        if self.drawn.len() >= WINDOW {
            self.drawn.pop_front();
        }
        self.drawn.push_back((took, self.share));
        self.foreseen = Some(self.whole(LAST));
        self.since = self.since.saturating_add(1);
        if self.counted >= COUNTED {
            (self.counted, self.late) = (0, 0);
        }
        self.counted = self.counted.saturating_add(1);
        self.late = self.late.saturating_add(u32::from(took > 1.0));
    }

    /// Learns from the last change how much of the time goes with the pixels. Says whether it is enough for
    /// fewer to help, if the change was large.
    fn learn(&mut self) -> Option<bool> {
        let (before, old) = self.before.take()?;
        let after = self.middle();
        let (old, new) = (f64::from(old * old), f64::from(self.share * self.share));
        // More time with fewer pixels is what enlarging them takes; otherwise it is another scene.
        let (least, longest) = if new < old { (new / old, f64::MAX) } else { (1.0, new / old) };
        let ratio = (after / before.max(f64::EPSILON)).clamp(least, longest);
        let (x, y) = (1.0 - new - ratio * (1.0 - old), ratio * old - new);
        self.told = (self.told.0 * KEPT + x * y, self.told.1 * KEPT + x * x);
        (x * x >= LARGE).then(|| y / x < HELPS)
    }

    /// Whether to draw every pixel again, because something else takes the time and worse pictures would be
    /// for nothing. Each try is seen, so they are fewer and fewer.
    fn goes_back(&mut self, helps: bool) -> bool {
        if self.gave_up && helps {
            // It was the scene that got heavier just then.
            (self.rest.down, self.down_patience) = (0, self.down_patience / 2);
        }
        let goes_back = !self.gave_up && !helps;
        if goes_back {
            self.rest.down = self.down_patience;
            self.down_patience = self.down_patience.saturating_mul(2);
            self.told = UNTOLD;
        }
        goes_back
    }

    /// Share of the time of a whole picture that does not go with the pixels.
    fn fixed(&self) -> f64 {
        (self.told.0 / self.told.1).clamp(0.0, HELPS)
    }

    /// Share of the time of a whole picture that one with this share of the width takes.
    fn part(&self, share: f32) -> f64 {
        let fixed = self.fixed();
        fixed + (1.0 - fixed) * f64::from(share * share)
    }

    /// Share of its time that a picture should take: less while they take longer than foreseen.
    fn wanted(&self) -> f64 {
        MOST - SLACK - (CAREFUL * self.surprise).min(MOST_CAREFUL)
    }

    /// What a whole picture would take now: the second longest of the `last` ones. The longest alone may
    /// have another cause.
    fn whole(&self, last: usize) -> f64 {
        let mut times: Vec<_> = self.wholes().take(last).collect();
        times.sort_unstable_by(f64::total_cmp);
        times.iter().rev().nth(1).copied().unwrap_or_default()
    }

    /// What whole pictures would have taken, the newest first.
    fn wholes(&self) -> impl Iterator<Item = f64> + '_ {
        self.drawn.iter().rev().map(|(took, share)| took / self.part(*share))
    }

    /// What a whole picture will take soon, if the scene goes on getting heavier as it does.
    fn next(&self) -> f64 {
        let now = self.whole(LAST);
        // The middle of each three, because one alone may have another cause.
        let middle = |skipped: usize| {
            let mut times: Vec<_> = self.wholes().skip(skipped).take(3).collect();
            times.sort_unstable_by(f64::total_cmp);
            times.get(1).copied().filter(|_| times.len() == 3)
        };
        let (Some(new), Some(old)) = (middle(0), middle(3)) else { return now };
        now.max(new + (new - old).clamp(0.0, new / 2.0) / 3.0 * AHEAD)
    }

    /// What the last pictures took.
    fn middle(&self) -> f64 {
        self.drawn.iter().rev().take(PAIR).map(|(took, _)| took).sum::<f64>() / PAIR as f64
    }

    /// The most pixels that fit in the time, if a whole picture takes `whole`.
    fn fitting(&self, whole: f64) -> f32 {
        let fixed = self.fixed();
        let pixels = (self.wanted() / whole.max(f64::EPSILON) - fixed) / (1.0 - fixed);
        down_to_a_step(pixels.clamp(0.0, 1.0).sqrt() as f32).max(self.least)
    }

    fn lower(&mut self, whole: f64) {
        let fits = self.fitting(whole);
        let Some(before) = self.raised_from else {
            return self.change(fits.min(self.share - STEP).max(self.least));
        };
        self.patience = self.patience.saturating_mul(2).min(LONGEST_PATIENCE);
        (self.rest.up, self.too_much, self.was_enough) = (self.patience, self.share, before);
        self.change(before.min(fits).max(self.least));
        // The share before was in time, whatever these took.
        self.drawn.clear();
    }

    fn end_window(&mut self, most: f32) {
        self.since = 0;
        self.rest.down = self.rest.down.saturating_sub(1);
        self.rest.up = self.rest.up.saturating_sub(1);
        if self.raised_from.take().is_some() && self.share >= self.too_much {
            (self.patience, self.too_much) = (SHORTEST_PATIENCE, f32::MAX);
        }
        let mut next = self.fitting(self.whole(WINDOW)).min(self.share + MOST_RISE).min(most);
        if self.rest.up > 0 {
            next = next.min(self.was_enough);
        }
        let (share, is_more) = (self.share, next > self.share + STEP / 2.0 || next >= most);
        if is_more && next > share {
            self.change(next);
            self.raised_from = Some(share);
        }
    }

    fn change(&mut self, share: f32) {
        self.before = (self.drawn.len() >= PAIR).then(|| (self.middle(), self.share));
        (self.share, self.raised_from, self.since) = (share, None, 0);
        (self.counted, self.late, self.gave_up) = (0, 0, false);
    }
}

/// `share` or the step under it, but for what rounding takes from it.
fn down_to_a_step(share: f32) -> f32 {
    (share / STEP + 0.01).floor() * STEP
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;

    const BUDGET: Duration = Duration::from_micros(16_667);

    /// Draws `pictures` that take `fixed` and `pixels` milliseconds, the second for the whole window.
    /// Returns the share at the end, how many pictures were late and how often the share changed.
    fn play(it: &mut Resolution, pictures: u32, fixed: f64, pixels: f64) -> (f32, u32, u32) {
        let (mut late, mut changes) = (0, 0);
        for picture in 0..pictures {
            let share = it.share(1.0);
            // Some take a little more than others.
            let noise = 1.0 + 0.05 * f64::from(picture % 3);
            let milliseconds = (fixed + pixels * f64::from(share * share)) * noise;
            let time = Duration::from_secs_f64(milliseconds / 1000.0);
            late += u32::from(time > BUDGET);
            it.note(time, BUDGET, (LEAST, 1.0));
            changes += u32::from(it.share(1.0) != share);
        }
        (it.share(1.0), late, changes)
    }

    fn warm() -> Resolution {
        Resolution { warm_up: 0, ..Resolution::default() }
    }

    #[test]
    fn a_slow_computer_draws_fewer_pixels_and_then_is_in_time() {
        let mut it = warm();
        let (share, late, _) = play(&mut it, 60, 2.0, 25.0);
        assert!((0.55..0.7).contains(&share) && late <= 5, "{share} {late}");
        assert_eq!(play(&mut it, 6_000, 2.0, 25.0).1, 0, "and it stays in time");
        let (share, ..) = play(&mut it, 600, 2.0, 200.0);
        assert_eq!(share, LEAST);
    }

    #[test]
    fn a_scene_that_gets_heavier_little_by_little_is_never_late() {
        let mut it = warm();
        let late: u32 = (0..600_u32)
            .map(|picture| play(&mut it, 1, 4.0, 8.0 + 20.0 * f64::from(picture) / 600.0).1)
            .sum();
        assert!(late == 0 && it.share(1.0) < 0.75, "{late} {}", it.share(1.0));
    }

    #[test]
    fn a_scene_that_gets_heavier_at_once_does_not_look_as_if_fewer_pixels_did_not_help() {
        for steps in [[6.0, 14.0, 20.0, 60.0, 90.0], [6.0, 20.0, 20.0, 60.0, 80.0]] {
            let mut it = warm();
            play(&mut it, 60, 0.0, steps[0]);
            for pixels in steps {
                play(&mut it, 1, 0.0, pixels);
            }
            play(&mut it, 30, 0.0, 40.0);
            assert!(it.share(1.0) < 0.7, "{} {steps:?}", it.share(1.0));
        }
    }

    #[test]
    fn it_learns_how_much_of_the_time_goes_with_the_pixels() {
        for (fixed, pixels) in [(2.0, 20.0), (8.0, 14.0), (10.0, 12.0)] {
            let mut it = warm();
            play(&mut it, 1_200, fixed, pixels);
            assert_eq!(play(&mut it, 1_200, fixed, pixels).1, 0);
            // Two steps more would leave too little time.
            let more = f64::from(it.share(1.0) + 2.0 * STEP);
            let time = (fixed + pixels * more * more) * 1.1;
            assert!(time > 16.667 * MOST, "{fixed} {pixels} {}", it.share(1.0));
        }
    }

    #[test]
    fn the_pixels_are_back_half_a_second_after_a_hard_moment() {
        let mut it = warm();
        play(&mut it, 300, 2.0, 10.0);
        let (share, late, _) = play(&mut it, 60, 2.0, 30.0);
        assert!(share < 0.75 && late <= 3, "{share} {late}");
        assert_eq!(play(&mut it, 45, 2.0, 10.0).0, 1.0);
    }

    #[test]
    fn the_pixels_come_back_when_there_is_time_for_them() {
        let mut it = warm();
        play(&mut it, 60, 2.0, 25.0);
        let (share, late, _) = play(&mut it, 1_200, 2.0, 8.0);
        assert_eq!((share, late), (1.0, 0));
    }

    #[test]
    fn a_fast_computer_and_one_slow_picture_change_nothing() {
        let mut it = warm();
        assert_eq!(play(&mut it, 600, 2.0, 8.0), (1.0, 0, 0));
        it.note(4 * BUDGET, BUDGET, (LEAST, 1.0));
        assert_eq!(play(&mut it, 600, 2.0, 8.0), (1.0, 0, 0));
        it.start_level();
        play(&mut it, WARM_UP, 100.0, 0.0);
        assert_eq!(it.share(1.0), 1.0, "the driver was preparing the shaders");
    }

    #[test]
    fn pixels_are_not_lost_when_something_else_takes_the_time() {
        let mut it = warm();
        let worse = (0..6_000).filter(|_| play(&mut it, 1, 30.0, 0.1).0 < 1.0).count();
        assert!(worse < 30, "{worse}");
    }

    #[test]
    fn a_computer_that_enlarges_slowly_goes_back_at_once_and_seldom_tries() {
        let mut it = warm();
        let mut worse = 0;
        // Ten minutes at 25 pictures per second.
        for _ in 0..15_000 {
            let is_small = it.share(1.0) < 1.0;
            worse += u32::from(is_small);
            play(&mut it, 1, if is_small { 100.0 } else { 0.0 }, 40.0);
        }
        assert!(worse <= 9, "{worse}");
        assert_eq!(it.share(1.0), 1.0);
    }

    #[test]
    fn when_a_few_pixels_less_do_not_help_many_less_may() {
        let mut it = warm();
        let mut late = 0;
        for _ in 0..1_200 {
            let enlarging = if it.share(1.0) < 1.0 { 5.0 } else { 0.0 };
            late += play(&mut it, 1, 1.0 + enlarging, 17.0).1;
        }
        assert!(it.share(1.0) < 0.8 && late < 20, "{} {late}", it.share(1.0));
    }

    #[test]
    fn it_does_not_go_up_and_down_for_ever() {
        let mut it = warm();
        // A computer that gets hot takes longer as soon as it draws more than 0.7.
        let mut changes = 0;
        for _ in 0..18_000 {
            let share = it.share(1.0);
            play(&mut it, 1, if share > 0.72 { 20.0 } else { 4.0 }, 8.0);
            changes += u32::from(it.share(1.0) != share);
        }
        assert!(changes < 30, "{changes}");
    }

    #[test]
    fn a_scene_never_gets_more_than_it_asks_for() {
        let mut it = warm();
        for _ in 0..600 {
            it.note(BUDGET / 8, BUDGET, (LEAST, 0.67));
        }
        assert_eq!(it.share(0.67), 0.67);
        for _ in 0..LAST {
            it.note(BUDGET * 2, BUDGET, (LEAST, 0.67));
        }
        assert!(it.share(0.67) < 0.63);
    }
}
