//! The three quality modes that a player chooses from. The rest is decided here while the game goes on:
//! how many pictures come in a second, how many pixels each one has and how much of what costs the same
//! with fewer pixels is done again in each one.

use std::time::Duration;

use clap::ValueEnum;

use forja_render::MOST_SPREAD;

use crate::pace::{Rate, USUAL};
use crate::resolution::{Fit, LEAST, Resolution};

/// Pictures in a second that a mode may go down to or up to, besides those that the game asks for. A
/// screen shows them evenly, or the nearest even rate over them: 40 is 48 on one of 144.
const RATES: [u32; 5] = [30, A_LITTLE_LESS, USUAL, 120, 240];
const A_LITTLE_LESS: u32 = 40;
/// Share of the time of a faster picture that drawing may take before that rate is tried.
const WANTED: f64 = 0.8;
/// Pictures that are looked at together, and those of them that may take longer.
const WINDOW: u32 = 60;
const MOST_LONG: u32 = 3;
/// Windows in a row with time for a faster rate before it is tried. They double each time that a rate was
/// too fast, because a change of rate is seen.
const SHORTEST_PATIENCE: u32 = 5;
const LONGEST_PATIENCE: u32 = 160;
/// Share of the time of a picture that drawing may take before less work is shared out: it may double.
const ROOM: f64 = 0.55;

/// The least share of the width and height that still looks good.
const DECENT: f32 = 0.7;

/// What the player prefers. None turns an effect of the game off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum QualityMode {
    /// 60 even pictures per second whatever it takes, and more if the screen and the computer can
    Performance,
    /// 60 even pictures per second, or a few less on a screen that can show them evenly, before pictures
    /// stop looking good
    #[default]
    Balanced,
    /// The best pictures, 60 per second if there is time for all of it, and 30 if not
    Quality,
}

impl QualityMode {
    /// Pictures in a second that are never given up for better ones.
    fn floor(self) -> u32 {
        match self {
            Self::Performance => USUAL,
            Self::Balanced => A_LITTLE_LESS,
            Self::Quality => 30,
        }
    }

    /// The least share of the width and height with which `wanted` pictures in a second are better than
    /// fewer.
    fn sharp_enough(self, wanted: u32) -> f32 {
        match self {
            Self::Performance => DECENT,
            Self::Balanced if wanted <= USUAL => DECENT,
            Self::Balanced | Self::Quality => 1.0,
        }
    }

    /// The most pictures among which work is shared out with which `wanted` pictures in a second are better
    /// than fewer.
    fn spread_enough(self, wanted: u32) -> u32 {
        if self.sharp_enough(wanted) < 1.0 { MOST_SPREAD } else { 1 }
    }
}

/// Finds the rate, the resolution and the spread of the work that the computer can keep.
pub(crate) struct Regulator {
    mode: QualityMode,
    resolution: Resolution,
    /// As [`forja_render::Quality::spread`]. It is hardly seen, so it changes before the resolution.
    spread: u32,
    /// Pictures since one had work to share out.
    without_work: u32,
    /// The most pictures in a second that the computer could draw.
    limit: u32,
    /// Pictures of this window, and those with no time for a faster rate.
    seen: u32,
    long: u32,
    /// Windows in a row with time for it, and how many are needed.
    calm: u32,
    patience: u32,
}

impl Regulator {
    pub(crate) fn new(mode: QualityMode) -> Self {
        Self {
            mode,
            resolution: Resolution::default(),
            spread: 1,
            without_work: u32::MAX,
            limit: u32::MAX,
            seen: 0,
            long: 0,
            calm: 0,
            patience: SHORTEST_PATIENCE,
        }
    }

    /// The next pictures are of another level of the game.
    pub(crate) fn start_level(&mut self) {
        self.resolution.start_level();
        (self.seen, self.long, self.calm) = (0, 0, 0);
        self.patience = SHORTEST_PATIENCE;
    }

    /// The share to draw the next picture at, in a scene that asks for `most`.
    pub(crate) fn share(&self, most: f32) -> f32 {
        self.resolution.share(most)
    }

    /// Among how many pictures to share out what costs the same with fewer pixels.
    pub(crate) fn spread(&self) -> u32 {
        self.spread
    }

    /// How often pictures come now, when `asked` would be the best.
    pub(crate) fn rate(&self, asked: Rate) -> Rate {
        Rate { wanted: asked.wanted.min(self.limit), ..asked }
    }

    /// Notes that a picture took `time` to draw and if it had work to share out, when `asked` would be the
    /// best rate, in a scene that asks for `most`, or whose resolution cannot change.
    pub(crate) fn note(
        &mut self,
        (time, had_work): (Duration, bool),
        asked: Rate,
        most: Option<f32>,
    ) {
        self.without_work = if had_work { 0 } else { self.without_work.saturating_add(1) };
        // Once shared out, not every picture has some.
        let has_work = self.without_work < MOST_SPREAD;
        let rate = self.rate(asked);
        let slower = self.slower(rate);
        let most_share = most.unwrap_or(1.0);
        let worth = |wanted| self.mode.sharp_enough(wanted).min(most_share);
        let least = match (most, slower) {
            (None, _) => 1.0,
            (_, Some(_)) => worth(rate.wanted),
            (_, None) => LEAST,
        };
        let most_spread = match slower {
            Some(_) => self.mode.spread_enough(rate.wanted),
            None => MOST_SPREAD,
        };
        let can_spread = has_work && self.spread < most_spread;
        // Pixels wait until sharing out more is not enough.
        let least = if can_spread { self.share(most_share) } else { least };
        let fit = self.resolution.note(time, rate.budget(), (least, most_share));
        if fit != Fit::InTime && can_spread {
            self.patience = self.patience.saturating_mul(2).min(LONGEST_PATIENCE);
            return self.change_spread(self.spread.saturating_mul(2));
        }
        if let Some(slower) = slower.filter(|_| fit == Fit::Late) {
            self.patience = self.patience.saturating_mul(2).min(LONGEST_PATIENCE);
            return self.change((slower, slower), self.share(most_share));
        }
        let share = self.share(most_share);
        let faster = self.faster(asked, rate);
        let faster =
            faster.filter(|(_, it)| !has_work || self.spread <= self.mode.spread_enough(it.wanted));
        let Some((limit, faster)) = faster else {
            // Without the work nobody knows how long it would take.
            let has_room = has_work && share >= most_share && time <= rate.budget().mul_f64(ROOM);
            if self.spread > 1 && self.is_calm(!has_room) {
                self.change_spread(self.spread / 2);
            }
            return;
        };
        let worth = worth(faster.wanted);
        let is_sharp = most.is_none() || share >= worth;
        // Less than all of the time goes with the pixels. If that is too little, the rate goes down again.
        let side = if most.is_some() { f64::from((worth / share).min(1.0)) } else { 1.0 };
        let is_long = !is_sharp || time.mul_f64(side * side) > faster.budget().mul_f64(WANTED);
        if self.is_calm(is_long) {
            self.change((limit, faster.wanted), share.min(worth));
        }
    }

    /// Notes if a picture took too long for something better. Says whether it is time to try it.
    fn is_calm(&mut self, is_long: bool) -> bool {
        self.seen = self.seen.saturating_add(1);
        self.long = self.long.saturating_add(u32::from(is_long));
        if self.seen < WINDOW {
            return false;
        }
        self.calm = if self.long > MOST_LONG { 0 } else { self.calm.saturating_add(1) };
        (self.seen, self.long) = (0, 0);
        self.calm >= self.patience
    }

    fn change_spread(&mut self, spread: u32) {
        self.spread = spread.clamp(1, MOST_SPREAD);
        self.resolution.forget_times();
        (self.seen, self.long, self.calm) = (0, 0, 0);
    }

    fn change(&mut self, (limit, wanted): (u32, u32), share: f32) {
        self.limit = limit;
        self.spread = self.spread.min(self.mode.spread_enough(wanted));
        self.resolution.start_rate(share);
        (self.seen, self.long, self.calm) = (0, 0, 0);
    }

    /// The next rate under `rate` that leaves more time for a picture on this screen, if the player
    /// accepts it.
    fn slower(&self, rate: Rate) -> Option<u32> {
        let slower = RATES.into_iter().rev().filter(|it| *it < rate.wanted);
        let mut slower = slower.take_while(|it| *it >= self.mode.floor());
        // Nobody knows if this one is even on a screen that does not say its rate.
        let is_even = |it: &u32| *it != A_LITTLE_LESS || rate.screen.is_some();
        slower.find(|it| is_even(it) && Rate { wanted: *it, ..rate }.budget() > rate.budget())
    }

    /// The next rate over `rate`, up to the `asked` one, and the limit that gives it.
    fn faster(&self, asked: Rate, rate: Rate) -> Option<(u32, Rate)> {
        let faster = RATES.into_iter().filter(|it| (rate.wanted..asked.wanted).contains(it));
        let faster = faster.map(|it| (it, it)).chain([(u32::MAX, asked.wanted)]);
        faster
            .map(|(limit, wanted)| (limit, Rate { wanted, ..asked }))
            .find(|(_, it)| it.budget() < rate.budget())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;

    /// A computer that takes `fixed` and `pixels` milliseconds, the second for the whole window.
    struct Play {
        it: Regulator,
        /// Milliseconds that are shared out.
        kept: f64,
        asked: Rate,
        most: Option<f32>,
    }

    impl Play {
        fn new(mode: QualityMode, wanted: u32, screen: f64) -> Self {
            let asked = Rate { wanted, screen: Some(screen), tears: false };
            Self { it: Regulator::new(mode), kept: 0.0, asked, most: Some(1.0) }
        }

        /// Draws `pictures` and returns the rate and the share at the end, and how many were late.
        fn draw(&mut self, pictures: u32, fixed: f64, pixels: f64) -> (u32, f32, u32) {
            let mut late = 0;
            for picture in 0..pictures {
                let share = self.share();
                let noise = 1.0 + 0.05 * f64::from(picture % 3);
                let kept = self.kept / f64::from(self.it.spread());
                let milliseconds = (fixed + kept + pixels * f64::from(share * share)) * noise;
                let time = Duration::from_secs_f64(milliseconds / 1000.0);
                late += u32::from(time > self.it.rate(self.asked).budget());
                self.it.note((time, self.kept > 0.0), self.asked, self.most);
            }
            let step = self.it.rate(self.asked).budget().as_secs_f64();
            ((1.0 / step).round() as u32, self.share(), late)
        }

        fn share(&self) -> f32 {
            self.most.map_or(1.0, |most| self.it.share(most))
        }
    }

    #[test]
    fn quality_draws_every_pixel_30_times_a_second_rather_than_fewer_60_times() {
        let mut quality = Play::new(QualityMode::Quality, 60, 60.0);
        let (rate, share, _) = quality.draw(600, 2.0, 20.0);
        assert_eq!((rate, share), (30, 1.0));
        assert_eq!(quality.draw(3_000, 2.0, 20.0), (30, 1.0, 0), "and it stays there");
        let (rate, share, _) = quality.draw(600, 2.0, 60.0);
        assert!(rate == 30 && (0.5..0.85).contains(&share), "30 matter more than pixels: {share}");
    }

    #[test]
    fn quality_shows_60_when_there_is_time_for_all_of_it() {
        let mut quality = Play::new(QualityMode::Quality, 60, 60.0);
        assert_eq!(quality.draw(600, 2.0, 8.0), (60, 1.0, 0));
        quality.draw(300, 2.0, 25.0);
        assert_eq!(quality.draw(3_000, 2.0, 8.0), (60, 1.0, 0), "and again after a hard moment");
    }

    #[test]
    fn work_is_shared_out_before_pixels_are_given_up() {
        for mode in [QualityMode::Performance, QualityMode::Balanced] {
            let mut play = Play::new(mode, 60, 60.0);
            play.kept = 12.0;
            assert_eq!(play.draw(600, 2.0, 6.0).0, 60);
            assert_eq!((play.it.spread(), play.share()), (2, 1.0), "{mode:?}");
            assert_eq!(play.draw(3_000, 2.0, 6.0), (60, 1.0, 0), "and it stays there");
            play.kept = 1.0;
            assert_eq!(play.draw(3_000, 2.0, 5.0), (60, 1.0, 0));
            assert_eq!(play.it.spread(), 1, "{mode:?} does it all again when there is time");
        }
    }

    #[test]
    fn pixel_art_shares_its_work_out_and_keeps_every_pixel() {
        let mut play = Play::new(QualityMode::Balanced, 60, 60.0);
        play.most = None;
        play.kept = 12.0;
        assert_eq!(play.draw(600, 2.0, 6.0).0, 60);
        assert_eq!(play.it.spread(), 2);
        assert_eq!(play.draw(3_000, 2.0, 6.0), (60, 1.0, 0), "and it stays there");
    }

    #[test]
    fn a_picture_without_work_to_share_out_gives_up_pixels_at_once() {
        let mut play = Play::new(QualityMode::Performance, 60, 60.0);
        // The first 30 pictures wait for the driver.
        play.draw(30, 2.0, 20.0);
        let (rate, share, late) = play.draw(600, 2.0, 20.0);
        assert!(rate == 60 && share < 1.0 && late <= 4, "{rate} {share} {late}");
        assert_eq!(play.it.spread(), 1);
    }

    #[test]
    fn quality_shares_nothing_out_until_30_pictures_need_it() {
        let mut quality = Play::new(QualityMode::Quality, 60, 60.0);
        quality.kept = 12.0;
        assert_eq!(quality.draw(600, 2.0, 7.0).0, 30);
        assert_eq!((quality.it.spread(), quality.share()), (1, 1.0));
        quality.kept = 36.0;
        assert_eq!(quality.draw(600, 2.0, 7.0).0, 30);
        assert_eq!((quality.it.spread(), quality.share()), (2, 1.0));
        quality.kept = 0.0;
        assert_eq!(quality.draw(3_000, 2.0, 7.0).0, 60);
        assert_eq!((quality.it.spread(), quality.share()), (1, 1.0));
    }

    #[test]
    fn performance_gives_up_pixels_and_never_60_pictures() {
        for screen in [60.0, 120.0] {
            let mut play = Play::new(QualityMode::Performance, 60, screen);
            let (rate, share, _) = play.draw(600, 2.0, 32.0);
            assert!(rate == 60 && share < 0.7, "{rate} {share}");
            assert_eq!(play.draw(600, 2.0, 200.0).0, 60);
        }
    }

    #[test]
    fn balanced_shows_a_few_pictures_less_before_they_stop_looking_good() {
        let after = |screen, pixels| {
            let mut play = Play::new(QualityMode::Balanced, 60, screen);
            play.draw(2_000, 2.0, pixels);
            let (rate, share, late) = play.draw(600, 2.0, pixels);
            assert_eq!(late, 0, "{screen} {pixels}");
            (rate, share >= 0.7)
        };
        assert_eq!([after(120.0, 20.0), after(120.0, 32.0)], [(60, true), (40, true)]);
        assert_eq!(after(144.0, 32.0), (48, true));
        assert_eq!(
            after(60.0, 32.0),
            (60, false),
            "this screen shows nothing even between 60 and 30"
        );
    }

    #[test]
    fn performance_shows_as_many_pictures_as_it_can_keep_sharp() {
        let after = |pixels| {
            let mut play = Play::new(QualityMode::Performance, 240, 240.0);
            play.draw(2_000, 0.5, pixels);
            let (rate, share, late) = play.draw(600, 0.5, pixels);
            assert_eq!(late, 0, "{pixels}");
            (rate, share >= 0.7)
        };
        assert_eq!([1.0, 5.0, 11.0].map(after), [(240, true), (240, true), (120, true)]);
        assert_eq!(after(20.0).0, 60);
        let mut sharp = Play::new(QualityMode::Balanced, 240, 240.0);
        let (rate, share, _) = sharp.draw(2_000, 0.5, 5.0);
        assert_eq!((rate, share), (120, 1.0), "balanced prefers the pixels");
    }

    #[test]
    fn a_rate_that_was_too_fast_is_tried_less_and_less() {
        let mut play = Play::new(QualityMode::Quality, 60, 60.0);
        let (mut changes, mut before) = (0, 60);
        // It would fit in 60 at the clock that the card has with 30, but not with 60. An hour of it.
        for _ in 0..108_000 {
            let pixels = if before == 60 { 20.0 } else { 9.0 };
            let (rate, ..) = play.draw(1, 1.0, pixels);
            changes += u32::from(rate != before);
            before = rate;
        }
        assert!(changes < 40, "{changes}");
    }

    #[test]
    fn pixel_art_keeps_its_pixels_and_changes_only_the_rate() {
        let mut play = Play::new(QualityMode::Quality, 60, 60.0);
        play.most = None;
        assert_eq!(play.draw(600, 20.0, 0.0).0, 30);
        assert_eq!(play.draw(3_000, 5.0, 0.0).0, 60);
    }
}
