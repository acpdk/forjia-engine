//! How the work of the light around the camera is shared out between pictures. It takes as long
//! however many of them there are each second.

/// What the light takes to be computed again, and then to go from the one that was shown to it.
const SECONDS: f32 = 0.15;
/// What a picture lasts when the game does not say it, as while it is paused.
const PICTURE: f32 = 1.0 / 60.0;

/// The time of the game in the last picture.
#[derive(Default)]
pub(crate) struct Clock(Option<f64>);

impl Clock {
    /// How long the last picture was seen.
    pub(crate) fn since(&mut self, tick: u64, tick_seconds: f32) -> f32 {
        let now = tick as f64 * f64::from(tick_seconds);
        let since = self.0.replace(now).map_or(0.0, |last| now - last) as f32;
        if since > 0.0 { since } else { PICTURE }
    }
}

/// What is left of some work that is done a little in each picture.
pub(crate) struct Round<T> {
    steps: std::vec::IntoIter<T>,
    count: usize,
    /// From 0 to 1.
    done: f32,
}

impl<T> Round<T> {
    pub(crate) fn new(steps: Vec<T>) -> Self {
        let count = steps.len();
        Self { steps: steps.into_iter(), count, done: 0.0 }
    }

    /// The steps for a picture that comes this many seconds after the last one. There is always one.
    pub(crate) fn next(&mut self, seconds: f32) -> Vec<T> {
        self.done = (self.done + seconds / SECONDS).min(1.0);
        // As many must be left as what is left of the time says.
        let left = ((1.0 - self.done) * self.count as f32).floor() as usize;
        let due = self.steps.len().saturating_sub(left).max(1);
        self.steps.by_ref().take(due).collect()
    }

    pub(crate) fn is_over(&self) -> bool {
        self.steps.len() == 0
    }
}

/// The way from one light to another.
pub(crate) struct Ramp(f32);

impl Ramp {
    pub(crate) fn new() -> Self {
        Self(SECONDS)
    }

    /// How much of what is left goes a picture that comes this many seconds after the last one: 1 is
    /// all of it.
    pub(crate) fn next(&mut self, seconds: f32) -> f32 {
        // Without what rounding leaves, which would need one picture more.
        let share = if seconds >= self.0 * 0.999 { 1.0 } else { seconds / self.0 };
        self.0 -= seconds;
        share
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;

    #[test]
    fn a_round_takes_as_long_at_any_rate_and_no_picture_has_much_of_it() {
        for rate in [20, 60, 144, 240] {
            let mut clock = Clock::default();
            clock.since(0, 1.0 / rate as f32);
            let mut round = Round::new((0..25).collect());
            let (mut found, mut pictures, mut most) = (Vec::new(), 0, 0);
            while !round.is_over() {
                pictures += 1;
                let due = round.next(clock.since(pictures, 1.0 / rate as f32));
                most = most.max(due.len());
                found.extend(due);
            }
            assert_eq!(found, (0..25).collect::<Vec<_>>());
            // With few pictures each has more, and with more than steps some would have none.
            let seconds = pictures as f32 / rate as f32;
            assert!((0.1..=0.151).contains(&seconds), "{rate}: {seconds}");
            assert!(most as f32 <= 25.0 / (SECONDS * rate as f32) + 1.0, "{rate}: {most}");
        }
    }

    #[test]
    fn a_ramp_is_even_and_ends_at_the_new_light() {
        for rate in [20, 60, 144, 240] {
            let mut ramp = Ramp::new();
            let (mut light, mut last_step, mut pictures) = (0.0_f32, None, 0);
            loop {
                pictures += 1;
                let share = ramp.next(1.0 / rate as f32);
                if share >= 1.0 {
                    break;
                }
                let step = (1.0 - light) * share;
                light += step;
                assert!(last_step.is_none_or(|last: f32| (last - step).abs() < 0.001));
                last_step = Some(step);
            }
            let seconds = pictures as f32 / rate as f32;
            assert!((seconds - SECONDS).abs() <= 1.0 / rate as f32, "{rate}: {seconds}");
        }
    }

    #[test]
    fn a_paused_game_goes_on_and_a_long_picture_does_it_all() {
        let mut clock = Clock::default();
        assert_eq!([(); 3].map(|()| clock.since(7, 0.1)), [PICTURE; 3]);
        assert!(clock.since(20, 0.1) > 1.0);
        let mut round = Round::new(vec![1, 2, 3]);
        assert_eq!(round.next(1.0), [1, 2, 3]);
        assert!(round.is_over() && Ramp::new().next(1.0) == 1.0);
    }
}
