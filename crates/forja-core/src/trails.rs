use std::collections::{BTreeMap, VecDeque};

use forja_schema::Scene;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::Body;

/// Where an entity was after a tick.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Past {
    /// The tick that left it there.
    pub tick: u64,
    /// Its centre, in metres.
    pub position: Vec3,
    /// How it was turned.
    pub rotation: Quat,
}

/// Where the entities were whose particles stay behind.
#[derive(Clone, Default)]
pub(crate) struct Trails {
    /// Seconds that the particles of each effect that stays behind last.
    lives: BTreeMap<String, f32>,
    pub(crate) of: BTreeMap<String, VecDeque<Past>>,
}

impl From<&Scene> for Trails {
    fn from(scene: &Scene) -> Self {
        let stay = scene.effects.iter().filter(|(_, effect)| effect.trail);
        let lives = stay.map(|(name, effect)| (name.clone(), effect.life)).collect();
        Self { lives, of: BTreeMap::new() }
    }
}

impl Trails {
    /// Goes on from those of a saved game, without what never could have been.
    pub(crate) fn resume(
        scene: &Scene,
        mut of: BTreeMap<String, VecDeque<Past>>,
        (tick, bodies): (u64, &BTreeMap<String, Body>),
    ) -> Self {
        of.retain(|_, trail| {
            trail.iter().is_sorted_by(|a, b| a.tick < b.tick)
                && trail.back().is_some_and(|last| last.tick <= tick)
        });
        let mut trails = Self { of, ..Self::from(scene) };
        trails.record(tick, 0.0, bodies);
        trails
    }

    /// Keeps where everything is after `tick`, and forgets what no particle remembers.
    pub(crate) fn record(&mut self, tick: u64, tick_seconds: f32, bodies: &BTreeMap<String, Body>) {
        if self.lives.is_empty() {
            return;
        }
        let lives = &self.lives;
        let life_of = |body: &Body| lives.get(&body.emitter.as_ref()?.effect).copied();
        self.of.retain(|id, _| bodies.get(id).and_then(life_of).is_some());
        for (id, body) in bodies {
            let Some(life) = life_of(body) else { continue };
            let trail = self.of.entry(id.clone()).or_default();
            let now = Past { tick, position: body.position, rotation: body.rotation };
            let last = trail.back().copied();
            let is_at = |it: Past| (it.position, it.rotation) == (now.position, now.rotation);
            if !last.is_some_and(is_at) {
                // It stayed until the tick before, and then went at once.
                let until = tick.saturating_sub(1);
                trail
                    .extend(last.filter(|it| it.tick < until).map(|it| Past { tick: until, ..it }));
                trail.push_back(now);
            }
            let oldest = f64::from(tick_seconds).max(f64::MIN_POSITIVE).recip() * f64::from(life);
            let oldest = tick.saturating_sub(oldest.ceil() as u64);
            while trail.get(1).is_some_and(|second| second.tick <= oldest) {
                trail.pop_front();
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use forja_schema::Emitter;

    use super::*;

    #[test]
    fn a_trail_keeps_the_moves_that_particles_remember() {
        let lives = [("smoke".to_string(), 0.5)].into();
        let mut trails = Trails { lives, of: BTreeMap::new() };
        let emitter = |effect: &str| Some(Emitter { effect: effect.to_string(), start: 0 });
        let smoking = Body { emitter: emitter("smoke"), ..Body::default() };
        let burning = Body { emitter: emitter("fire"), ..Body::default() };
        let mut bodies: BTreeMap<_, _> =
            [("train".to_string(), smoking), ("torch".to_string(), burning)].into();
        let mut play = |bodies: &BTreeMap<String, Body>, tick| {
            trails.record(tick, 0.1, bodies);
            let trail = trails.of.get("train").into_iter().flatten();
            assert!(!trails.of.contains_key("torch"));
            trail.map(|it| (it.tick, it.position.x)).collect::<Vec<_>>()
        };
        for tick in 0..4 {
            assert_eq!(play(&bodies, tick), [(0, 0.0)]);
        }
        bodies.get_mut("train").unwrap().position.x = 1.0;
        assert_eq!(play(&bodies, 4), [(0, 0.0), (3, 0.0), (4, 1.0)]);
        bodies.get_mut("train").unwrap().position.x = 2.0;
        assert_eq!(play(&bodies, 5), [(0, 0.0), (3, 0.0), (4, 1.0), (5, 2.0)]);
        // Half a second is five ticks.
        assert_eq!(play(&bodies, 9), [(4, 1.0), (5, 2.0)]);
        assert_eq!(play(&bodies, 30), [(5, 2.0)]);
        bodies.get_mut("train").unwrap().emitter = None;
        assert_eq!(play(&bodies, 31), []);
    }
}
