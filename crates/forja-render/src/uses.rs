use forja_schema::SlowThing;

use crate::{Art, Frame};

/// What lights and hides the things of a game. Its shaders have only what is here, which makes them faster to
/// prepare and to draw with. A picture that needs more is right too, but the first one may stop the game for
/// a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Uses {
    /// Lights besides the sun.
    pub(crate) lamps: bool,
    /// The sun casts shadows.
    pub(crate) sun_shadows: bool,
    /// Boxes inside which light bounces.
    pub(crate) rooms: bool,
    /// The air is seen.
    pub(crate) fog: bool,
    /// Shiny things reflect the whole scene.
    pub(crate) mirrors: bool,
}

impl Uses {
    pub(crate) const ALL: Self =
        Self { lamps: true, sun_shadows: true, rooms: true, fog: true, mirrors: true };

    /// What may come in the level of `art`: everything, if it does not say.
    pub(crate) fn of_game(art: &Art) -> Self {
        let Some(things) = &art.may_show else { return Self::ALL };
        let has = |thing| things.contains(&thing);
        Self {
            lamps: has(SlowThing::Lamps)
                || has(SlowThing::LampShadows)
                || has(SlowThing::FlatShadows),
            sun_shadows: has(SlowThing::SunShadows),
            rooms: has(SlowThing::Rooms),
            fog: has(SlowThing::Fog),
            mirrors: art.looks.iter().any(|look| look.mirrors),
        }
    }

    /// What `frame` needs.
    pub(crate) fn of(frame: &Frame) -> Self {
        Self {
            lamps: !frame.lamps.is_empty(),
            sun_shadows: frame.sun.shadows,
            rooms: !frame.rooms.is_empty(),
            fog: frame.fog.is_some(),
            mirrors: frame.look.as_ref().is_some_and(|look| look.mirrors),
        }
    }

    /// Whether everything in `other` is here too.
    pub(crate) fn has(self, other: Self) -> bool {
        let parts = |it: Self| [it.lamps, it.sun_shadows, it.rooms, it.fog, it.mirrors];
        parts(self).into_iter().zip(parts(other)).all(|(here, there)| here || !there)
    }

    /// What the shaders know of it.
    pub(crate) fn source(self) -> String {
        let Self { lamps, sun_shadows, rooms, fog, mirrors } = self;
        format!(
            "const HAS_LAMPS = {lamps};\nconst HAS_SUN_SHADOWS = {sun_shadows};\nconst HAS_ROOMS = {rooms};\nconst HAS_FOG = {fog};\nconst HAS_MIRRORS = {mirrors};\n"
        )
    }
}
