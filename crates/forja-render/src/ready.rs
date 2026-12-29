use std::collections::BTreeMap;

use forja_schema::{Effect, Matter, ReadyEffect};

/// One of the effects that something shows together, such as the smoke of a fire.
#[derive(Clone, Debug)]
pub(crate) struct Layer {
    pub(crate) effect: Effect,
    /// The share of the width of the box where they are born.
    pub(crate) within: f32,
    /// How many metres over the box they are born, and seconds after the others.
    pub(crate) above: f32,
    pub(crate) wait: f32,
}

/// What a name shows.
pub(crate) struct Known {
    layers: Vec<Layer>,
    /// Whether it is one of the engine: its layers are those of a box of a metre, and grow with the box.
    pub(crate) grows: bool,
}

/// Smallest and largest box that they grow for, in metres.
const BOXES: [f32; 2] = [0.01, 200.0];

/// The effects of a scene and those of the engine, by the name that `emitter` uses.
pub(crate) fn known<'a>(
    effects: &BTreeMap<String, Effect>,
    ready: impl IntoIterator<Item = &'a ReadyEffect>,
) -> BTreeMap<String, Known> {
    let ready = ready.into_iter();
    let ready = ready.map(|it| (it.name().into(), Known { layers: layers_of(*it), grows: true }));
    let own = effects.iter().map(|(name, effect)| {
        let layer = Layer { effect: effect.clone(), within: 1.0, above: 0.0, wait: 0.0 };
        (name.clone(), Known { layers: vec![layer], grows: false })
    });
    ready.chain(own).collect()
}

impl Known {
    pub(crate) fn count(&self) -> usize {
        self.layers.iter().fold(0, |sum, it| sum.saturating_add(it.effect.count as usize))
    }

    pub(crate) fn has_flames(&self) -> bool {
        self.layers.iter().any(|it| it.effect.made_of == Matter::Flames)
    }

    /// The layers for a box `width` metres wide. What is `n` times larger takes the square root of `n`
    /// times longer, as real fire, smoke and water do under the same gravity.
    pub(crate) fn layers(&self, width: f32) -> Vec<Layer> {
        let mut layers = self.layers.clone();
        if self.grows {
            let [least, most] = BOXES;
            let larger = width.clamp(least, most);
            let longer = larger.sqrt();
            for Layer { effect, above, wait, .. } in &mut layers {
                effect.size = effect.size.map(|it| it * larger);
                effect.speed = effect.speed.map(|it| it * longer);
                (effect.swirl, *above) = (effect.swirl * larger, *above * larger);
                (effect.life, *wait) = (effect.life * longer, *wait * longer);
                effect.drag /= longer;
            }
        }
        layers
    }
}

/// A round puff of a metre that stays where it is born for a second.
const PLAIN: Effect = Effect {
    count: 1,
    life: 1.0,
    once: false,
    direction: [0.0, 1.0, 0.0],
    spread: 0.0,
    speed: [0.0; 2],
    gravity: [0.0; 3],
    drag: 0.0,
    swirl: 0.0,
    trail: false,
    size: [1.0; 2],
    color: [[1.0; 3]; 2],
    opacity: [1.0, 0.0],
    adds_light: false,
    image: None,
    ragged: 0.0,
    stretch: 1.0,
    spin: [0.0; 2],
    lit: false,
    made_of: Matter::Puffs,
    wind: 0.0,
};

/// Colours where flames are hottest and coldest. What is red is also dark: light that is bright and red
/// ends pink in the picture, because the tone curve takes what is bright to white.
const FLAMES: Effect = Effect {
    spread: 8.0,
    color: [[3.0, 2.45, 0.5], [1.0, 0.33, 0.015]],
    opacity: [0.9; 2],
    made_of: Matter::Flames,
    wind: 0.5,
    ..PLAIN
};

/// Smoke, dust or mist.
const CLOUD: Effect = Effect { ragged: 1.0, lit: true, wind: 1.0, ..PLAIN };

/// Small bright things that fall.
const BRIGHT: Effect = Effect {
    gravity: [0.0, -9.8, 0.0],
    drag: 0.8,
    size: [0.018, 0.007],
    color: [[14.0, 7.0, 2.0], [6.0, 1.2, 0.1]],
    opacity: [1.0, 0.4],
    adds_light: true,
    stretch: 7.0,
    wind: 0.5,
    ..PLAIN
};

/// Each one for a box of a metre.
fn layers_of(ready: ReadyEffect) -> Vec<Layer> {
    let layer = |effect| Layer { effect, within: 1.0, above: 0.0, wait: 0.0 };
    let once = |effect| layer(Effect { once: true, ..effect });
    match ready {
        ReadyEffect::Fire => vec![
            Layer {
                above: 1.0,
                within: 0.5,
                ..layer(Effect {
                    count: 44,
                    life: 3.2,
                    spread: 12.0,
                    speed: [0.8, 1.4],
                    gravity: [0.0, 0.6, 0.0],
                    drag: 0.6,
                    swirl: 0.5,
                    size: [0.35, 1.9],
                    color: [[0.12; 3], [0.3; 3]],
                    opacity: [0.2, 0.0],
                    ..CLOUD
                })
            },
            Layer {
                within: 0.75,
                ..layer(Effect { count: 7, life: 1.1, size: [0.4, 0.55], ..FLAMES })
            },
            Layer {
                within: 0.4,
                ..layer(Effect { count: 7, life: 1.4, size: [0.7, 1.0], ..FLAMES })
            },
            Layer {
                above: 0.2,
                within: 0.6,
                ..layer(Effect {
                    count: 26,
                    life: 1.7,
                    spread: 25.0,
                    speed: [1.0, 2.8],
                    gravity: [0.0, 1.0, 0.0],
                    drag: 0.9,
                    swirl: 0.6,
                    size: [0.013, 0.005],
                    stretch: 2.5,
                    wind: 1.0,
                    ..BRIGHT
                })
            },
        ],
        ReadyEffect::Smoke => vec![Layer {
            within: 0.5,
            ..layer(Effect {
                count: 110,
                life: 5.0,
                spread: 10.0,
                speed: [0.8, 1.3],
                gravity: [0.0, 0.5, 0.0],
                drag: 0.5,
                swirl: 0.9,
                size: [0.3, 2.1],
                color: [[0.14; 3], [0.35; 3]],
                opacity: [0.6, 0.0],
                ..CLOUD
            })
        }],
        ReadyEffect::Sparks => {
            vec![once(Effect { count: 60, life: 0.8, spread: 55.0, speed: [1.5, 5.0], ..BRIGHT })]
        }
        ReadyEffect::Dust => vec![once(Effect {
            count: 24,
            life: 1.7,
            spread: 80.0,
            speed: [0.3, 1.1],
            gravity: [0.0, 0.2, 0.0],
            drag: 3.0,
            swirl: 0.25,
            size: [0.25, 0.95],
            color: [EARTH; 2],
            opacity: [0.4, 0.0],
            ..CLOUD
        })],
        ReadyEffect::Splash => vec![
            Layer {
                within: 0.6,
                ..once(Effect {
                    count: 30,
                    life: 0.95,
                    spread: 24.0,
                    speed: [0.6, 3.6],
                    gravity: [0.0, -6.0, 0.0],
                    drag: 1.0,
                    size: [0.15, 0.75],
                    color: [[0.8, 0.87, 0.9]; 2],
                    opacity: [0.3, 0.0],
                    ..CLOUD
                })
            },
            once(Effect {
                count: 220,
                life: 1.0,
                spread: 26.0,
                speed: [1.6, 5.4],
                gravity: [0.0, -9.8, 0.0],
                drag: 0.3,
                size: [0.045, 0.02],
                color: [[0.8, 0.88, 0.92]; 2],
                opacity: [0.8, 0.4],
                stretch: 2.2,
                lit: true,
                ..PLAIN
            }),
        ],
        ReadyEffect::Explosion => vec![
            once(Effect {
                count: 40,
                life: 2.2,
                spread: 86.0,
                speed: [0.8, 2.8],
                drag: 4.0,
                size: [0.2, 0.9],
                color: [EARTH; 2],
                opacity: [0.4, 0.0],
                ..CLOUD
            }),
            Layer {
                within: 0.3,
                above: 0.3,
                ..once(Effect {
                    count: 56,
                    life: 1.7,
                    spread: 130.0,
                    speed: [0.3, 3.4],
                    gravity: [0.0, 2.2, 0.0],
                    drag: 4.0,
                    swirl: 0.15,
                    size: [0.3, 0.85],
                    color: [[8.5, 5.0, 1.4], [0.05, 0.047, 0.045]],
                    made_of: Matter::Blast,
                    ..CLOUD
                })
            },
            once(Effect { count: 80, life: 1.0, spread: 85.0, speed: [2.0, 6.5], ..BRIGHT }),
            Layer {
                above: 0.3,
                ..once(Effect {
                    life: 0.12,
                    size: [1.4, 2.6],
                    color: [[10.0, 7.0, 4.0]; 2],
                    opacity: [0.35, 0.0],
                    adds_light: true,
                    ..PLAIN
                })
            },
        ],
    }
}

/// Dry ground.
const EARTH: [f32; 3] = [0.42, 0.35, 0.27];
