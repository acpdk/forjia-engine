use std::ops::Deref;

use forja_schema::Look;

use crate::Art;

/// The graphics device, with what the shaders that it compiles know.
#[derive(Clone, Debug)]
pub(crate) struct Device {
    device: wgpu::Device,
    pub(crate) known: Known,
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
        Self { device, known }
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

    /// Goes at the end of every shader.
    pub(crate) fn source(self) -> String {
        let Self { boxes, prepared, rain } = self;
        format!(
            "\nconst HAS_BOXES = {boxes};\nconst HAS_PREPARED = {prepared};\nconst HAS_RAIN = {rain};\n"
        )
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
