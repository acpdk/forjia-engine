//! Draws fewer pixels when the computer cannot draw them all in time, and more again when it can.

use std::collections::VecDeque;
use std::time::Duration;

use forja_render::Art;
use forja_schema::Look;

/// Smallest share of the width and height of the window that is drawn: a quarter of its pixels.
const LEAST: f32 = 0.5;
/// Every change makes fine textures shimmer for one picture, one of 0.01 as much as one of 0.15. So changes
/// are few, not small.
const STEP: f32 = 0.05;
/// Share of the time of a picture that drawing should take. The rest is for those that take longer.
const WANTED: f64 = 0.8;
/// Share of it that the next picture may take before fewer pixels are drawn. Scenes get heavier little by
/// little, so what the last pictures took says that one will be late before it is.
const MOST: f64 = 0.9;
/// The last pictures, which say what the next one takes.
const LAST: usize = 4;
/// Pictures in a row that must leave time for more pixels before they are drawn.
const WINDOW: usize = 20;
/// Pictures before and after a change that say how much of the time goes with the pixels.
const PAIR: usize = 2;
/// The first pictures of a level, which wait for the driver to prepare its shaders.
const WARM_UP: u32 = 30;
/// Share of the time that does not go with the pixels, until changes tell it, and how sure that is.
const USUAL_FIXED: f64 = 0.3;
const SURE: f64 = 0.05;
/// How much of what older changes told is kept with each new one.
const KEPT: f64 = 0.8;
/// Fewer pixels do not help if more of the time than this does not go with them, once a large change told it.
const HELPS: f64 = 0.93;
const LARGE: f64 = 0.3;
/// Windows to wait after more pixels were too many, which double each time until some are not. After fewer
/// pixels did not help, the longest, which doubles too.
const SHORTEST_PATIENCE: u32 = 1;
const LONGEST_PATIENCE: u32 = 192;

/// The share of the width and height of the window at which things are drawn.
pub(crate) struct Resolution {
    share: f32,
    /// The last pictures, up to a window: what each took and its share.
    drawn: VecDeque<(f64, f32)>,
    /// Pictures since the last change or try of one.
    since: usize,
    warm_up: u32,
    /// What the pictures before the last change took, and their share.
    before: Option<(f64, f32)>,
    /// What changes told of how much does not go with the pixels: the sums of least squares.
    told: (f64, f64),
    /// Windows until a change up is tried, or one down after one that did not help.
    rest: Rest,
    patience: u32,
    down_patience: u32,
    was_raised: bool,
    /// Whether the last change was back to every pixel, because fewer did not help.
    gave_up: bool,
    /// The last share that was too much soon after it was raised to it.
    too_much: f32,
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
            drawn: VecDeque::with_capacity(WINDOW),
            since: 0,
            warm_up: WARM_UP,
            before: None,
            told: UNTOLD,
            rest: Rest::default(),
            patience: SHORTEST_PATIENCE,
            down_patience: LONGEST_PATIENCE,
            was_raised: false,
            gave_up: false,
            too_much: f32::MAX,
        }
    }
}

const UNTOLD: (f64, f64) = (USUAL_FIXED * SURE, SURE);

impl Resolution {
    /// The share to draw the next picture at, in a scene that asks for `most`.
    pub(crate) fn share(&self, most: f32) -> f32 {
        self.share.min(most)
    }

    /// The next pictures are of another level.
    pub(crate) fn start_level(&mut self) {
        *self = Self { share: self.share, ..Self::default() };
    }

    /// Notes that a picture took `time` to draw, of the `budget` it had, in a scene that asks for `most`.
    pub(crate) fn note(&mut self, time: Duration, budget: Duration, most: f32) {
        if self.warm_up > 0 {
            self.warm_up = self.warm_up.saturating_sub(1);
            return;
        }
        self.share = self.share.min(most);
        if self.drawn.len() >= WINDOW {
            self.drawn.pop_front();
        }
        // In shares of the budget, which may change with the screen.
        self.drawn.push_back((time.as_secs_f64() / budget.as_secs_f64(), self.share));
        self.since = self.since.saturating_add(1);
        if self.since == PAIR
            && let Some(helps) = self.learn()
        {
            if self.gave_up && helps {
                // It was the scene that got heavier just then.
                (self.rest.down, self.down_patience) = (0, self.down_patience / 2);
            } else if !self.gave_up && !helps {
                // Something else takes the time, and worse pictures would be for nothing. Each try is seen,
                // so they are fewer and fewer.
                self.rest.down = self.down_patience;
                self.down_patience = self.down_patience.saturating_mul(2);
                self.told = UNTOLD;
                self.change(most, false);
                self.gave_up = true;
                return;
            }
        }
        // Until the second picture after a change one alone would decide.
        let whole = self.whole(LAST);
        if self.drawn.len() >= PAIR
            && self.rest.down == 0
            && self.share > LEAST
            && whole * self.part(self.share) > MOST
        {
            self.lower(whole);
        } else if self.since >= WINDOW {
            self.end_window(most);
        }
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

    /// Share of the time of a whole picture that does not go with the pixels.
    fn fixed(&self) -> f64 {
        (self.told.0 / self.told.1).clamp(0.0, HELPS)
    }

    /// Share of the time of a whole picture that one with this share of the width takes.
    fn part(&self, share: f32) -> f64 {
        let fixed = self.fixed();
        fixed + (1.0 - fixed) * f64::from(share * share)
    }

    /// What a whole picture would take now: the second longest of the `last` ones. The longest alone may
    /// have another cause.
    fn whole(&self, last: usize) -> f64 {
        let last = self.drawn.iter().rev().take(last);
        let mut times: Vec<_> = last.map(|(time, share)| time / self.part(*share)).collect();
        times.sort_unstable_by(f64::total_cmp);
        times.iter().rev().nth(1).copied().unwrap_or_default()
    }

    /// What the last pictures took.
    fn middle(&self) -> f64 {
        self.drawn.iter().rev().take(PAIR).map(|(time, _)| time).sum::<f64>() / PAIR as f64
    }

    /// The most pixels that fit in the time, if a whole picture takes `whole`.
    fn fitting(&self, whole: f64) -> f32 {
        let fixed = self.fixed();
        let pixels = (WANTED / whole - fixed) / (1.0 - fixed);
        down_to_a_step(pixels.clamp(0.0, 1.0).sqrt() as f32).max(LEAST)
    }

    fn lower(&mut self, whole: f64) {
        if self.was_raised {
            self.patience = self.patience.saturating_mul(2).min(LONGEST_PATIENCE);
            (self.rest.up, self.too_much) = (self.patience, self.share);
            // The share before was in time, whatever these take.
            self.change((self.share - STEP).max(LEAST), false);
            return self.drawn.clear();
        }
        let next = self.fitting(whole).min(self.share - STEP).max(LEAST);
        self.change(next, false);
    }

    fn end_window(&mut self, most: f32) {
        self.since = 0;
        self.rest.down = self.rest.down.saturating_sub(1);
        self.rest.up = self.rest.up.saturating_sub(1);
        if self.was_raised && self.share >= self.too_much {
            (self.patience, self.too_much) = (SHORTEST_PATIENCE, f32::MAX);
        }
        self.was_raised = false;
        let next = down_to_a_step(self.share + STEP).min(most);
        let may_rise = self.share < most && (self.rest.up == 0 || next < self.too_much);
        if may_rise && self.whole(WINDOW) * self.part(next) < WANTED {
            self.change(next, true);
        }
    }

    fn change(&mut self, share: f32, is_raised: bool) {
        self.before = (self.drawn.len() >= PAIR).then(|| (self.middle(), self.share));
        (self.share, self.was_raised, self.since) = (share, is_raised, 0);
        self.gave_up = false;
    }
}

/// `art` that also prepares, with the first picture, what enlarges the smaller ones. Otherwise the first
/// smaller one would wait for it, just when the computer is late.
pub(crate) fn ready_to_enlarge(mut art: Art) -> Art {
    if art.pixels.is_none() {
        art.looks.push(Look { resolution: LEAST, ..Look::default() });
    }
    art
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
            it.note(time, BUDGET, 1.0);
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
        assert!(late == 0 && it.share(1.0) < 0.7, "{late} {}", it.share(1.0));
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
            // One step more would leave less time than it should.
            let more = f64::from(it.share(1.0) + 2.0 * STEP);
            let time = (fixed + pixels * more * more) * 1.1;
            assert!(time > 16.667 * WANTED, "{fixed} {pixels} {}", it.share(1.0));
        }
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
        it.note(4 * BUDGET, BUDGET, 1.0);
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
    fn what_enlarges_a_picture_is_prepared_before_it_is_needed_but_not_in_pixel_art() {
        let resolutions = |art: Art| -> Vec<f32> {
            ready_to_enlarge(art).looks.iter().map(|look| look.resolution).collect()
        };
        assert_eq!(resolutions(Art::default()), [LEAST]);
        let pixels = serde_json::from_str(r#"{"width": 64, "height": 36}"#).unwrap();
        assert!(resolutions(Art { pixels: Some(pixels), ..Art::default() }).is_empty());
    }

    #[test]
    fn a_scene_never_gets_more_than_it_asks_for() {
        let mut it = warm();
        for _ in 0..600 {
            it.note(BUDGET / 8, BUDGET, 0.67);
        }
        assert_eq!(it.share(0.67), 0.67);
        for _ in 0..LAST {
            it.note(BUDGET * 2, BUDGET, 0.67);
        }
        assert!(it.share(0.67) < 0.63);
    }
}
