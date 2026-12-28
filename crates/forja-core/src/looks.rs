use std::collections::{BTreeMap, BTreeSet};

use forja_schema::{Look, Scene};

/// Which effects of `look` are ready since the level started, to say which ones the rules turned on
/// without them being in its scene.
#[derive(Clone, Debug, Default)]
pub(crate) struct Looks {
    /// Nothing for a pixel art level, which goes without the effects that take a while.
    ready: Option<BTreeSet<&'static str>>,
    pub(crate) late: BTreeMap<&'static str, u64>,
}

impl From<&Scene> for Looks {
    fn from(scene: &Scene) -> Self {
        let looks = scene.look.iter().chain(&scene.other_looks);
        let ready = scene.pixels.is_none().then(|| looks.flat_map(Look::slow_to_start).collect());
        Self { ready, late: BTreeMap::new() }
    }
}

impl Looks {
    /// Those of another level, or of a saved game. The first picture of it has `look`.
    pub(crate) fn start(&mut self, scene: &Scene, look: Option<&Look>) {
        self.ready = Self::from(scene).ready;
        if let Some(ready) = &mut self.ready {
            ready.extend(look.into_iter().flat_map(Look::slow_to_start));
        }
    }

    pub(crate) fn check(&mut self, look: Option<&Look>, tick: u64) {
        let Some(ready) = &self.ready else { return };
        for effect in look.into_iter().flat_map(Look::slow_to_start) {
            if !ready.contains(effect) {
                self.late.entry(effect).or_insert(tick);
            }
        }
    }
}
