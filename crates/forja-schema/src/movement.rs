use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{MAX_EXPRESSION, check_name};
use crate::{Diagnostic, Scene};

/// Fastest an animation plays, in times its own speed.
pub const MAX_SPEED: f32 = 100.0;
/// Longest time an animation takes to replace another, and furthest it starts, in ticks.
const MAX_TICKS: u32 = 1_000_000;
/// Ticks to replace an animation when the scene does not say it: an eighth of a second at 120.
const FADE: u32 = 15;
/// Most animations that are seen while others replace them.
const MAX_FADING: usize = 4;

/// The animation that a model or a puppet plays.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelAnimation {
    /// Name of the animation in the model or in the puppet. The `check` command lists those of a model.
    pub name: String,
    /// The tick when it starts. Until then it shows its first moment.
    #[serde(default)]
    pub start: u64,
    /// Ticks of the animation that are already played at `start`, so that several entities do not
    /// move at once.
    #[serde(default)]
    #[schemars(range(min = 0, max = MAX_TICKS))]
    pub offset: f64,
    /// How fast it plays: 1 is the speed it was made with, and 0 stops it.
    #[serde(default = "one")]
    #[schemars(range(min = 0, max = MAX_SPEED))]
    pub speed: f32,
    /// Whether it stays at its end instead of starting again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub once: bool,
    /// Ticks that another animation takes to replace it little by little; 0 changes at once.
    #[serde(default = "fade")]
    #[schemars(range(min = 0, max = MAX_TICKS))]
    pub fade: u32,
    /// The ones it replaces, from the oldest. Only the game writes them: a scene cannot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(skip)]
    pub replaced: Vec<ReplacedAnimation>,
}

/// An animation that another one replaces.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacedAnimation {
    /// How it was playing.
    pub animation: ModelAnimation,
    /// The tick when the next one started.
    pub end: u64,
}

/// A moment of an animation, and how much of it is seen over the ones before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimationMoment<'a> {
    /// Name of the animation.
    pub name: &'a str,
    /// Ticks of the animation that are played.
    pub ticks: f64,
    /// Whether it stays at its end.
    pub once: bool,
    /// From 0 to 1. The first one is always 1.
    pub weight: f32,
}

fn one() -> f32 {
    1.0
}

fn fade() -> u32 {
    FADE
}

impl ModelAnimation {
    /// The animation called `name` from `tick`, again and again.
    pub fn new(name: &str, tick: u64) -> Self {
        Self {
            name: name.to_string(),
            start: tick,
            offset: 0.0,
            speed: 1.0,
            once: false,
            fade: FADE,
            replaced: Vec::new(),
        }
    }

    /// Changes to the animation `name` at `tick`, and repeats it. It does nothing when it is
    /// already the current one, so rules may call it in every tick.
    pub fn play(&mut self, name: &str, tick: u64) {
        self.change(name, tick, false);
    }

    /// Like [`play`](Self::play), but the animation stays at its end.
    pub fn play_once(&mut self, name: &str, tick: u64) {
        self.change(name, tick, true);
    }

    /// Changes the speed at `tick` without a jump. Rules may call it in every tick, for example so
    /// that the feet follow the ground.
    pub fn set_speed(&mut self, speed: f32, tick: u64) {
        if self.speed != speed {
            self.offset = self.ticks_at(tick);
            self.start = self.start.max(tick);
            self.speed = speed;
        }
    }

    /// What is seen at `tick`, from the oldest animation to the newest.
    pub fn moments(&self, tick: u64) -> Vec<AnimationMoment<'_>> {
        let animations = self.replaced.iter().map(|it| &it.animation).chain([self]);
        let weights = self.replaced.iter().map(|it| it.weight_of_next(tick));
        let moments = animations.zip([1.0].into_iter().chain(weights));
        let mut moments: Vec<_> = moments
            .map(|(animation, weight)| AnimationMoment {
                name: &animation.name,
                ticks: animation.ticks_at(tick),
                once: animation.once,
                weight,
            })
            .collect();
        // What is under one that is whole is not seen.
        let first = moments.iter().rposition(|it| it.weight >= 1.0).unwrap_or_default();
        moments.split_off(first)
    }

    fn change(&mut self, name: &str, tick: u64, once: bool) {
        if self.name == name {
            return;
        }
        let next = Self { fade: self.fade, once, ..Self::new(name, tick) };
        let mut animation = std::mem::replace(self, next);
        let mut replaced = std::mem::take(&mut animation.replaced);
        replaced.push(ReplacedAnimation { animation, end: tick });
        // The ones under another that is already whole are not needed, nor too many.
        let whole = replaced.iter().rposition(|it| it.weight_of_next(tick) >= 1.0);
        let first = whole.map_or(0, |index| index.saturating_add(1));
        let first = first.max(replaced.len().saturating_sub(MAX_FADING));
        self.replaced = replaced.split_off(first);
    }

    fn ticks_at(&self, tick: u64) -> f64 {
        self.offset + tick.saturating_sub(self.start) as f64 * f64::from(self.speed)
    }

    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        check_name(&format!("{path}.name"), &self.name, found);
        if !(0.0..=MAX_SPEED).contains(&self.speed) {
            found.push(Diagnostic::new(
                "bad_animation",
                format!("{path}.speed"),
                format!("{} is outside 0 to {MAX_SPEED}", self.speed),
                "Use 1 for the speed the animation was made with, or 2 for twice as fast.",
            ));
        }
        let most = f64::from(MAX_TICKS);
        for (field, ticks) in [("offset", self.offset), ("fade", f64::from(self.fade))] {
            if !(0.0..=most).contains(&ticks) {
                found.push(Diagnostic::new(
                    "bad_animation",
                    format!("{path}.{field}"),
                    format!("{ticks} is outside 0 to {MAX_TICKS}"),
                    "Use a number of ticks.",
                ));
            }
        }
    }
}

impl ReplacedAnimation {
    /// How much of the next animation is seen over this one.
    fn weight_of_next(&self, tick: u64) -> f32 {
        let passed = tick.saturating_sub(self.end) as f32;
        if self.animation.fade == 0 { 1.0 } else { (passed / self.animation.fade as f32).min(1.0) }
    }
}

impl Scene {
    pub(crate) fn check_animations(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(animation) = &entity.animation else { continue };
            let path = format!("entities[{index}].animation");
            animation.validate(&path, found);
            if !animation.replaced.is_empty() {
                found.push(Diagnostic::new(
                    "bad_animation",
                    format!("{path}.replaced"),
                    "only the game writes the animations that are being replaced",
                    "Remove `replaced`.",
                ));
            }
            if entity.model.is_none() && entity.puppet.is_none() {
                found.push(Diagnostic::new(
                    "animation_without_model",
                    path,
                    "only a model or a puppet has this kind of animation",
                    "Add `model` or `puppet`, or remove `animation`; a sprite has its own inside `sprite`.",
                ));
            }
        }
    }
}

impl Scene {
    pub(crate) fn check_expressions(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let path = format!("entities[{index}].expression");
            if entity.expression.len() > MAX_EXPRESSION {
                found.push(Diagnostic::new(
                    "too_many_shapes",
                    path,
                    format!("an expression has at most {MAX_EXPRESSION} shapes"),
                    "Leave out the ones at 0.",
                ));
                continue;
            }
            if entity.model.is_none() && !entity.expression.is_empty() {
                found.push(Diagnostic::new(
                    "expression_without_model",
                    path,
                    "only a model has shapes",
                    "Add `model`, or remove `expression`.",
                ));
                continue;
            }
            for (name, weight) in &entity.expression {
                check_name(&path, name, found);
                if !(0.0..=1.0).contains(weight) {
                    found.push(Diagnostic::new(
                        "out_of_range",
                        format!("{path}.{name}"),
                        "how much of a shape is seen goes from 0 to 1",
                        "Write 0 for nothing of it and 1 for all of it.",
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(animation: &ModelAnimation, tick: u64) -> Vec<(&str, f64, f32)> {
        let moments = animation.moments(tick).into_iter();
        moments.map(|it| (it.name, it.ticks, it.weight)).collect()
    }

    #[test]
    fn a_new_animation_replaces_the_one_before_little_by_little() {
        let mut animation = ModelAnimation { fade: 10, ..ModelAnimation::new("idle", 0) };
        animation.play("idle", 50);
        assert_eq!(seen(&animation, 100), [("idle", 100.0, 1.0)], "it is the same one");
        animation.play("run", 100);
        assert_eq!(seen(&animation, 100), [("idle", 100.0, 1.0), ("run", 0.0, 0.0)]);
        assert_eq!(seen(&animation, 105), [("idle", 105.0, 1.0), ("run", 5.0, 0.5)]);
        assert_eq!(seen(&animation, 110), [("run", 10.0, 1.0)]);
        // A change before the last one ends goes on from what is seen.
        animation.play_once("jump", 105);
        assert_eq!(
            seen(&animation, 106),
            [("idle", 106.0, 1.0), ("run", 6.0, 0.6), ("jump", 1.0, 0.1)]
        );
        assert!(animation.once);
        animation.play("idle", 500);
        assert_eq!(animation.replaced.len(), 1, "what is not seen is forgotten");
        let names = ["a", "b", "c", "d", "e", "f"];
        names.iter().for_each(|name| animation.play(name, 501));
        assert_eq!(animation.replaced.len(), MAX_FADING);
        animation.fade = 0;
        animation.play("g", 501);
        assert_eq!(seen(&animation, 501), [("g", 0.0, 1.0)]);
    }

    #[test]
    fn the_speed_changes_without_a_jump() {
        let mut animation = ModelAnimation::new("walk", 10);
        animation.set_speed(2.0, 5);
        assert_eq!(animation.ticks_at(10), 0.0, "it has not started");
        assert_eq!(animation.ticks_at(20), 20.0);
        animation.set_speed(0.5, 20);
        assert_eq!([20, 24].map(|tick| animation.ticks_at(tick)), [20.0, 22.0]);
        animation.set_speed(0.0, 24);
        assert_eq!(animation.ticks_at(1_000), 22.0);
    }
}
