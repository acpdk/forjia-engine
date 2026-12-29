use std::collections::BTreeMap;

use forja_schema::{Effect, Matter};

/// An effect and those that it shows with it.
pub(crate) struct Layers(Vec<Effect>);

/// Smallest and largest box that they grow for, in metres.
const BOXES: [f32; 2] = [0.01, 200.0];

/// The effects of a scene, by the name that `emitter` uses.
pub(crate) fn layers(effects: &BTreeMap<String, Effect>) -> BTreeMap<String, Layers> {
    let with = |effect: &Effect| {
        let others = effect.with.iter().filter_map(|name| effects.get(name));
        Layers(std::iter::once(effect).chain(others).cloned().collect())
    };
    effects.iter().map(|(name, effect)| (name.clone(), with(effect))).collect()
}

impl Layers {
    pub(crate) fn count(&self) -> usize {
        self.0.iter().fold(0, |sum, it| sum.saturating_add(it.count as usize))
    }

    pub(crate) fn has_flames(&self) -> bool {
        self.0.iter().any(|it| it.made_of == Matter::Flames)
    }

    /// Those of a box `width` metres wide.
    pub(crate) fn of_box(&self, width: f32) -> impl Iterator<Item = Effect> {
        self.0.iter().map(move |it| if it.grows { grown(it, width) } else { it.clone() })
    }
}

/// What is `n` times larger takes the square root of `n` times longer, as real fire, smoke and water do
/// under the same gravity.
fn grown(effect: &Effect, width: f32) -> Effect {
    let [least, most] = BOXES;
    let larger = width.clamp(least, most);
    let longer = larger.sqrt();
    Effect {
        size: effect.size.map(|it| it * larger),
        speed: effect.speed.map(|it| it * longer),
        swirl: effect.swirl * larger,
        above: effect.above * larger,
        life: effect.life * longer,
        wait: effect.wait * longer,
        drag: effect.drag / longer,
        ..effect.clone()
    }
}
