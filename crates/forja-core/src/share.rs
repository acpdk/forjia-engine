//! A part of a game, for who only has what is near them.

use std::collections::BTreeMap;

use forja_schema::{Camera, Fog, Look, Menu, Sky, Sun, Text, Wind};
use serde::{Deserialize, Serialize};

use crate::{Game, Levels, Simulation, World};

/// What is of no place in a game: its own state, the light, the texts and the like.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Surroundings<S> {
    state: S,
    camera: Camera,
    background: [f32; 3],
    sun: Sun,
    sky: Option<Sky>,
    fog: Option<Fog>,
    wind: Option<Wind>,
    look: Option<Look>,
    texts: BTreeMap<String, Text>,
    menus: BTreeMap<String, Menu>,
}

impl<'a, G: Game> Simulation<'a, G> {
    /// A game of `levels` in which no entity is yet.
    pub fn empty(game: &'a G, levels: impl Into<Levels<'a>>) -> Self {
        let mut simulation = Self::new(game, levels);
        simulation.world.bodies.clear();
        simulation
    }

    /// Makes the game as it is in another computer after `tick` ticks: `change` puts there what is known.
    pub fn correct(&mut self, tick: u64, change: impl FnOnce(&mut World<G::State>)) {
        self.world.tick = tick;
        change(&mut self.world);
    }
}

impl<S: Clone> World<S> {
    /// What is of no place.
    pub fn surroundings(&self) -> Surroundings<S> {
        Surroundings {
            state: self.state.clone(),
            camera: self.camera.clone(),
            background: self.background,
            sun: self.sun.clone(),
            sky: self.sky.clone(),
            fog: self.fog.clone(),
            wind: self.wind.clone(),
            look: self.look.clone(),
            texts: self.texts.clone(),
            menus: self.menus.clone(),
        }
    }

    /// Takes the ones of another computer.
    pub fn surround(&mut self, with: Surroundings<S>) {
        self.state = with.state;
        self.camera = with.camera;
        self.background = with.background;
        self.sun = with.sun;
        self.sky = with.sky;
        self.fog = with.fog;
        self.wind = with.wind;
        self.look = with.look;
        self.texts = with.texts;
        self.menus = with.menus;
    }
}
