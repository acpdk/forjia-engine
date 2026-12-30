//! Draws fewer pixels when the computer cannot draw them all in time, and more again when it can.

use std::time::Duration;

use forja_render::Art;
use forja_schema::Look;

/// Smallest share of the width and height of the window that is drawn: a quarter of its pixels.
pub(crate) const LEAST: f32 = 0.5;
const STEP: f32 = 0.05;
/// Share of the time of a picture that drawing should take. The rest is for those that take longer.
const WANTED: f64 = 0.8;
/// Pictures that are looked at together.
const WINDOW: usize = 60;
/// Pictures of one window that take too long before fewer pixels are drawn. One alone has another cause.
const MOST_LATE: usize = 3;
/// Pictures after which a change shows what it does.
const TRIAL: usize = 6;
/// The first pictures of a level, which wait for the driver to prepare its shaders.
const WARM_UP: u32 = 30;
/// Fewer pixels help if a picture then takes less than this share of what it took.
const HELPS: f64 = 0.95;
/// More pixels are drawn again at once if the first pictures take this many times what they took.
const HOPELESS: f64 = 1.5;
/// Windows to wait after more pixels were too many, which double each time in a level. After fewer pixels
/// did not help, the longest, which doubles too.
const SHORTEST_PATIENCE: u32 = 2;
const LONGEST_PATIENCE: u32 = 64;

/// The share of the width and height of the window at which things are drawn.
pub(crate) struct Resolution {
    share: f32,
    /// The smallest that it may be now.
    least: f32,
    /// What each picture took since the last change or window.
    times: Vec<Duration>,
    warm_up: u32,
    /// The share before fewer pixels were tried, and what a picture took then.
    trial: Option<(f32, Duration)>,
    /// Windows until a change up is tried, or one down after one that did not help.
    rest: Rest,
    patience: u32,
    down_patience: u32,
    was_raised: bool,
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
            times: Vec::with_capacity(WINDOW),
            warm_up: WARM_UP,
            trial: None,
            rest: Rest::default(),
            patience: SHORTEST_PATIENCE,
            down_patience: LONGEST_PATIENCE,
            was_raised: false,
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
        self.times.clear();
        (self.warm_up, self.trial) = (WARM_UP, None);
        (self.rest, self.patience) = (Rest::default(), SHORTEST_PATIENCE);
        self.down_patience = LONGEST_PATIENCE;
    }

    /// The next pictures have another budget, and the first is drawn at `share`.
    pub(crate) fn start_rate(&mut self, share: f32) {
        self.change(share, false);
        (self.trial, self.rest) = (None, Rest::default());
    }

    /// Notes that a picture took `time` to draw, of the `budget` it had, when it may be drawn at the `least`
    /// or at the `most` share. Says whether pictures are late and fewer pixels are not possible or no help.
    pub(crate) fn note(
        &mut self,
        time: Duration,
        budget: Duration,
        (least, most): (f32, f32),
    ) -> bool {
        if self.warm_up > 0 {
            self.warm_up = self.warm_up.saturating_sub(1);
            return false;
        }
        self.least = least;
        self.share = self.share.min(most);
        self.times.push(time);
        if self.trial.is_some() {
            if self.times.len() >= TRIAL || self.is_hopeless() {
                self.end_trial();
            }
            return false;
        }
        let late = self.times.iter().filter(|time| **time > budget).count();
        let is_late = late >= MOST_LATE;
        if is_late && self.rest.down == 0 && self.share > least {
            self.lower(budget);
            return false;
        }
        if self.times.len() >= WINDOW {
            self.end_window(budget, most);
        }
        is_late
    }

    fn lower(&mut self, budget: Duration) {
        // Those in time may be from before the scene had so much.
        self.times.retain(|time| *time > budget);
        let middle = self.percentile(50);
        // What takes time is mostly the pixels, which go with the square of the share.
        let fits = (budget.as_secs_f64() * WANTED / middle.as_secs_f64()).sqrt() as f32;
        if self.was_raised {
            // The share before was in time.
            self.patience = self.patience.saturating_mul(2).min(LONGEST_PATIENCE);
            self.rest.up = self.patience;
            return self.change((self.share - STEP).max(self.least), false);
        }
        self.trial = Some((self.share, middle));
        let next = down_to_a_step(self.share * fits).min(self.share - STEP).max(self.least);
        self.change(next, false);
    }

    fn end_trial(&mut self) {
        let Some((share, before)) = self.trial.take() else { return };
        let (now, before_seconds) = (self.percentile(50).as_secs_f64(), before.as_secs_f64());
        let enough = before_seconds * HELPS;
        if now <= enough {
            return;
        }
        // To enlarge a picture takes time too, which a few pixels less may not make up for and many less may.
        let more_pixels = f64::from(self.share * self.share - self.least * self.least);
        if self.share > self.least && now - before_seconds * more_pixels <= enough {
            self.trial = Some((share, before));
            return self.change(self.least, false);
        }
        // Something else takes the time, and worse pictures would be for nothing. Each try is seen, so
        // they are fewer and fewer.
        self.rest.down = self.down_patience;
        self.down_patience = self.down_patience.saturating_mul(2);
        self.change(share, false);
    }

    /// Whether every picture of a trial so far is much worse than before it.
    fn is_hopeless(&self) -> bool {
        let limit = self.trial.map_or(Duration::MAX, |(_, before)| before.mul_f64(HOPELESS));
        self.times.len() >= MOST_LATE && self.times.iter().all(|time| *time > limit)
    }

    fn end_window(&mut self, budget: Duration, most: f32) {
        self.rest.down = self.rest.down.saturating_sub(1);
        if self.rest.up > 0 {
            self.rest.up = self.rest.up.saturating_sub(1);
        } else if self.share < most {
            let next = down_to_a_step(self.share + STEP).min(most);
            let more = f64::from(next / self.share);
            let expected = self.percentile(90).as_secs_f64() * more * more;
            if expected < budget.as_secs_f64() * WANTED {
                return self.change(next, true);
            }
        }
        self.was_raised = false;
        self.times.clear();
    }

    fn change(&mut self, share: f32, is_raised: bool) {
        (self.share, self.was_raised) = (share, is_raised);
        self.times.clear();
    }

    /// The time that `percent` of the last pictures do not pass.
    fn percentile(&self, percent: usize) -> Duration {
        let mut times = self.times.clone();
        times.sort_unstable();
        let last = times.len().saturating_sub(1);
        let at = last.saturating_mul(percent).checked_div(100).unwrap_or_default();
        times.get(at).copied().unwrap_or_default()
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
            it.note(BUDGET / 8, BUDGET, (LEAST, 0.67));
        }
        assert_eq!(it.share(0.67), 0.67);
        for _ in 0..MOST_LATE {
            it.note(BUDGET * 2, BUDGET, (LEAST, 0.67));
        }
        assert!(it.share(0.67) < 0.63);
    }
}
