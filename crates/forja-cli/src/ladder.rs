//! Experiment, not for `main`: gives up what is seen least first when pictures take too long, and says
//! what and why. It needs nothing from the game: what each step saves is learnt while playing.

#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use serde_json::{Value, json};

/// What a step draws: the share of the width, and how far the effects go down, from 0 to 2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    pub(crate) share: f32,
    pub(crate) effects: usize,
    /// The time of a picture against that of the first step, until this computer says it.
    time: f64,
}

const fn step(share: f32, effects: usize, time: f64) -> Step {
    Step { share, effects, time }
}

/// What is seen least goes first, as `experiments/auction` measured. Every game uses this order.
pub(crate) const STEPS: [Step; 7] = [
    step(1.0, 0, 1.0),
    step(1.0, 1, 0.94),
    step(1.0, 2, 0.91),
    step(0.8, 2, 0.8),
    step(0.7, 2, 0.7),
    step(0.6, 2, 0.62),
    step(0.5, 2, 0.55),
];
/// The same without touching the effects, to compare.
pub(crate) const PIXELS: [Step; 5] = [
    step(1.0, 0, 1.0),
    step(0.8, 0, 0.85),
    step(0.7, 0, 0.76),
    step(0.6, 0, 0.67),
    step(0.5, 0, 0.6),
];
/// Pictures that say what the next one will take.
const LOOKED: usize = 4;
/// Shares of its time that a picture may take before less is drawn, that it should take then, and that it
/// should take after more is drawn. What the effects save is little, so the first two are near.
const MOST: f64 = 0.92;
const WANTED: f64 = 0.88;
const WANTED_UP: f64 = 0.84;
/// Pictures with time to spare before more is drawn, which double when it was too much.
const PATIENCE: u32 = 20;
const LONGEST_PATIENCE: u32 = 3_840;
/// Less is drawn for nothing if a picture then takes more than this share of what it took.
const HELPS: f64 = 0.95;
/// The first pictures of a level, which wait for the driver to prepare its shaders.
const WARM_UP: u64 = 30;
/// Changes that are told.
const TOLD: usize = 20;

pub(crate) struct Ladder {
    steps: Vec<Step>,
    now: usize,
    last: Vec<f64>,
    /// Where the last change came from, and what a picture took there.
    from: Option<(usize, f64)>,
    calm: u32,
    patience: u32,
    /// Pictures until less may be drawn again, after it did not help.
    rest: u32,
    pictures: u64,
    cut: Vec<u64>,
    changes: Vec<Value>,
    changed: u64,
}

impl Ladder {
    pub(crate) fn new(steps: &[Step]) -> Self {
        Self {
            steps: steps.to_vec(),
            now: 0,
            last: Vec::new(),
            from: None,
            calm: 0,
            patience: PATIENCE,
            rest: 0,
            pictures: 0,
            cut: vec![0; steps.len()],
            changes: Vec::new(),
            changed: 0,
        }
    }

    pub(crate) fn step(&self) -> Step {
        self.steps[self.now]
    }

    /// Notes what the last picture took, in milliseconds, of those that it had.
    pub(crate) fn note(&mut self, time: f64, budget: f64, tick: u64) {
        self.pictures += 1;
        self.cut[self.now] += 1;
        if self.pictures <= WARM_UP {
            return;
        }
        self.last.push(time);
        if self.last.len() > LOOKED {
            self.last.remove(0);
        }
        self.rest = self.rest.saturating_sub(1);
        if self.last.len() == LOOKED
            && let Some((from, before)) = self.from.take()
        {
            let after = middle(&self.last);
            self.learn(from, after / before);
            if self.now > from && after > before * HELPS && after > budget {
                // With the most that can be given up this says whether giving up helps at all.
                if self.now + 1 == self.steps.len() {
                    self.rest = LONGEST_PATIENCE;
                    return self.change(
                        0,
                        tick,
                        "less did not help: something else takes the time",
                        (after, budget),
                    );
                }
                return self.change(
                    self.steps.len() - 1,
                    tick,
                    "a little less did not help",
                    (after, budget),
                );
            }
        }
        let longest = self.last.iter().copied().fold(0.0, f64::max);
        let expected = |step: usize| longest * self.steps[step].time / self.steps[self.now].time;
        // One long picture alone has another cause, unless it is not so long.
        let long = self.last.iter().filter(|it| **it > budget * MOST).count();
        if long >= 2 && self.rest == 0 && self.now + 1 < self.steps.len() {
            let fits = |step: &usize| expected(*step) <= budget * WANTED;
            let next = (self.now + 1..self.steps.len()).find(fits).unwrap_or(self.steps.len() - 1);
            if self.calm < PATIENCE && self.changed > 0 {
                self.patience = (self.patience * 2).min(LONGEST_PATIENCE);
            }
            return self.change(next, tick, "pictures took too long", (longest, budget));
        }
        let has_time = self.now > 0 && expected(self.now - 1) < budget * WANTED_UP;
        self.calm = if has_time { self.calm + 1 } else { 0 };
        if self.calm >= self.patience {
            self.change(self.now - 1, tick, "there is time again", (longest, budget));
        }
    }

    /// The step before the last change and the present one differ by `ratio`, and not by what was thought.
    fn learn(&mut self, from: usize, ratio: f64) {
        let (low, high) = (from.min(self.now), from.max(self.now));
        let ratio = if self.now > from { ratio } else { 1.0 / ratio };
        let first = self.steps[low].time;
        let thought = self.steps[high].time / first;
        // Half of it, because the scene changes too; and less never takes more.
        let found = (ratio.clamp(0.3, 0.99) * thought).sqrt();
        // Those between both are wrong in the same way.
        let power = found.ln() / thought.ln();
        for step in &mut self.steps[low + 1..high] {
            step.time = first * (step.time / first).powf(power);
        }
        for step in &mut self.steps[high..] {
            step.time *= found / thought;
        }
    }

    fn change(&mut self, next: usize, tick: u64, why: &str, (took, had): (f64, f64)) {
        let before = self.now;
        self.from = Some((before, middle(&self.last)));
        self.now = next;
        self.calm = 0;
        self.last.clear();
        self.changed += 1;
        if self.changes.len() < TOLD {
            self.changes.push(json!({
                "tick": tick, "why": why, "took_ms": round(took), "had_ms": round(had),
                "from": told(self.steps[before]), "to": told(self.steps[next]),
            }));
        }
    }

    /// For the AI that makes the game: what was given up, for how long and why.
    pub(crate) fn describe(&self) -> Value {
        let part = |index: usize| self.cut[index] as f64 / self.pictures.max(1) as f64;
        let cut: Vec<Value> = (1..self.steps.len())
            .filter(|index| self.cut[*index] > 0)
            .map(|index| json!({"drawn": told(self.steps[index]), "part_of_the_play": round(part(index))}))
            .collect();
        json!({ "whole": round(part(0)), "cut": cut, "changes": self.changed, "first_changes": self.changes })
    }
}

fn told(step: Step) -> Value {
    let effects = ["whole", "less work", "least work"][step.effects];
    json!({ "resolution": step.share, "shadows_shade_and_reflections": effects })
}

fn round(number: f64) -> f64 {
    (number * 100.0).round() / 100.0
}

fn middle(times: &[f64]) -> f64 {
    let mut times = times.to_vec();
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pictures with a fixed part, one of the pixels and one of the effects. Returns how many were late.
    fn play(it: &mut Ladder, pictures: u64, (fixed, pixels, effects): (f64, f64, f64)) -> u32 {
        let mut late = 0;
        for tick in 0..pictures {
            let step = it.step();
            let share = f64::from(step.share * step.share);
            let work = [1.0, 0.5, 0.3][step.effects];
            let noise = 1.0 + 0.03 * (tick % 3) as f64;
            let time = (fixed + (pixels + effects * work) * share) * noise;
            late += u32::from(time > 16.67);
            it.note(time, 16.67, tick);
        }
        late
    }

    #[test]
    fn what_is_seen_least_goes_first_and_is_enough_when_it_is() {
        let mut it = Ladder::new(&STEPS);
        play(&mut it, WARM_UP, (2.0, 8.0, 7.0));
        assert!(play(&mut it, 600, (2.0, 8.0, 7.0)) <= 4);
        assert_eq!(it.step().share, 1.0, "{}", it.describe());
        assert!(it.step().effects > 0);
        assert!(play(&mut it, 600, (2.0, 20.0, 7.0)) <= 8);
        assert!(it.step().share < 1.0);
    }

    #[test]
    fn everything_comes_back_and_it_does_not_go_up_and_down() {
        let mut it = Ladder::new(&STEPS);
        play(&mut it, 300, (2.0, 20.0, 7.0));
        play(&mut it, 6_000, (2.0, 4.0, 2.0));
        assert_eq!(it.step(), it.steps[0]);
        let mut it = Ladder::new(&STEPS);
        play(&mut it, 18_000, (3.0, 13.0, 2.0));
        assert!(it.changed < 20, "{}", it.describe());
    }

    #[test]
    fn nothing_is_given_up_for_nothing() {
        let mut it = Ladder::new(&STEPS);
        play(&mut it, 1_000, (30.0, 0.1, 0.1));
        assert!(it.cut[0] > 950, "{}", it.describe());
    }

    #[test]
    fn one_long_picture_and_a_fast_computer_change_nothing() {
        let mut it = Ladder::new(&STEPS);
        play(&mut it, 100, (2.0, 5.0, 2.0));
        it.note(60.0, 16.67, 0);
        play(&mut it, 100, (2.0, 5.0, 2.0));
        assert_eq!(it.changed, 0);
    }
}
