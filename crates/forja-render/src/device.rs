use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use forja_schema::Look;

use crate::Art;
#[cfg(not(target_arch = "wasm32"))]
use crate::late::Used;
use crate::uses::Uses;

/// The graphics device, with what the shaders that it compiles know.
#[derive(Clone)]
pub(crate) struct Device {
    device: wgpu::Device,
    pub(crate) known: Known,
    /// What the shaders of the first level that was loaded have. Until there is one they have everything.
    uses: Arc<OnceLock<Uses>>,
    /// Whether something needed more than `uses`.
    knows_all: Arc<AtomicBool>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) used: Used,
}

/// What the shaders of a game have that not every game needs. Each one makes them longer, even if no picture
/// uses it, and with the longest ones the software driver of Windows takes minutes, draws nothing or never
/// ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Known {
    /// The boxes around the camera, as in `around.wgsl`.
    pub(crate) boxes: bool,
    /// The light computed before the game is played, as in `prepared.wgsl`.
    pub(crate) prepared: bool,
    /// The water that `look.rain` leaves, as in `surface.wgsl`.
    pub(crate) rain: bool,
}

impl Device {
    pub(crate) fn new(device: wgpu::Device, known: Known) -> Self {
        Self {
            device,
            known,
            uses: Arc::default(),
            knows_all: Arc::default(),
            #[cfg(not(target_arch = "wasm32"))]
            used: Used::default(),
        }
    }

    /// Gets ready for a level that needs `uses`. Only the first one chooses what the shaders have, so that
    /// the next ones find them made.
    pub(crate) fn play(&self, uses: Uses) {
        self.uses.get_or_init(|| uses);
        self.need(uses);
    }

    pub(crate) fn knows_all(&self) -> bool {
        self.uses() == Uses::ALL || self.knows_all.load(Ordering::Relaxed)
    }

    /// From now on everything is drawn with shaders that have all, if those of the game do not have what
    /// `uses` says.
    pub(crate) fn need(&self, uses: Uses) {
        if !self.uses().has(uses) {
            self.knows_all.store(true, Ordering::Relaxed);
        }
    }

    fn uses(&self) -> Uses {
        self.uses.get().copied().unwrap_or(Uses::ALL)
    }

    /// Goes at the end of every shader, with everything or only with what the game needs.
    pub(crate) fn source(&self, knows_all: bool) -> String {
        self.known.source(if knows_all { Uses::ALL } else { self.uses() })
    }
}

impl Deref for Device {
    type Target = wgpu::Device;

    fn deref(&self) -> &wgpu::Device {
        &self.device
    }
}

impl Default for Known {
    fn default() -> Self {
        Self { boxes: true, prepared: false, rain: false }
    }
}

impl Known {
    /// Those that the looks of `art` need.
    pub(crate) fn of(art: &Art) -> Self {
        let is_prepared = |look: &Look| {
            look.prepared_light.as_ref().is_some_and(|it| art.prepared_light.contains_key(it))
        };
        let prepared = !art.prepared_light.is_empty();
        let has_boxes = |look: &Look| look.bounced_light && !is_prepared(look);
        // Without looks nobody knows what its frames ask for.
        let boxes = !prepared || art.looks.is_empty() || art.looks.iter().any(has_boxes);
        let rain = art.looks.iter().any(|look| look.rain.is_some());
        Self { boxes, prepared, rain }
    }

    pub(crate) fn source(self, uses: Uses) -> String {
        let Self { boxes, prepared, rain } = self;
        let source = format!(
            "\nconst HAS_BOXES = {boxes};\nconst HAS_PREPARED = {prepared};\nconst HAS_RAIN = {rain};\n"
        );
        source + &uses.source()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use forja_schema::Rain;

    use super::*;
    use crate::PreparedLight;

    #[test]
    fn shaders_only_know_the_light_that_the_looks_of_a_game_need() {
        let look = |bounced_light, name: Option<&str>| Look {
            bounced_light,
            prepared_light: name.map(str::to_string),
            ..Look::default()
        };
        let light = PreparedLight {
            coarsest: 1.0,
            levels: Vec::new(),
            cubes: Vec::new(),
            places: 0,
            below: Vec::new(),
            sunny: Vec::new(),
            sources: Vec::new(),
            things: Vec::new(),
            poses: Vec::new(),
        };
        let known = |looks: &[Look], has_light: bool| {
            let light = has_light.then(|| ("a.light".to_string(), Arc::new(light.clone())));
            let prepared_light = light.into_iter().collect();
            let Known { boxes, prepared, .. } =
                Known::of(&Art { looks: looks.to_vec(), prepared_light, ..Art::default() });
            (boxes, prepared)
        };
        let (own, of_file) = (look(true, None), look(true, Some("a.light")));
        assert_eq!(known(&[], false), (true, false));
        assert_eq!(known(std::slice::from_ref(&own), false), (true, false));
        assert_eq!(known(&[of_file.clone(), look(false, None)], true), (false, true));
        assert_eq!(known(&[of_file, own], true), (true, true));
        assert_eq!(known(&[look(true, Some("b.light"))], true), (true, true));
        assert_eq!(known(&[], true), (true, true));
    }

    #[test]
    fn only_games_with_rain_wait_for_its_shaders() {
        let rain = Some(Rain { wet: 0.0, falling: 0.0 });
        let known =
            |looks: &[Look]| Known::of(&Art { looks: looks.to_vec(), ..Art::default() }).rain;
        assert!(!known(&[]));
        assert!(!known(&[Look::default()]));
        assert!(known(&[Look::default(), Look { rain, ..Look::default() }]));
    }
}
