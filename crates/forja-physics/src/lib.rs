//! Collisions and movement in 2D and in 3D. No other crate names Rapier, so that updating it stays
//! here.
//!
//! The entities of the game are the truth: before each step [`Physics`] copies what the rules
//! changed in them, and after it writes where everything ended up. The same steps always give the
//! same bits, on every system.

#![forbid(unsafe_code)]

mod flat;
mod full;
mod in_order;
mod pieces;
mod route;
mod solid;
mod tiles;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use forja_schema::{ScenePhysics, Space, TileMap};
use glam::Vec3;

pub use route::{Path, Trip};
pub use solid::{Ground, Hit, Ray, RayHit, Solid};

/// Everything the physics remember between steps.
#[derive(Clone)]
pub struct Physics(Engine);

/// 2D and 3D are two libraries with the same shape, and `engine.rs` is compiled once for each.
#[derive(Clone)]
enum Engine {
    Flat(Box<flat::Engine>),
    Full(Box<full::Engine>),
}

macro_rules! in_either_space {
    ($physics:expr, $engine:ident => $answer:expr) => {
        match $physics {
            Engine::Flat($engine) => $answer,
            Engine::Full($engine) => $answer,
        }
    };
}

impl Physics {
    /// Starts with `solids` where they are, and finds which ones touch. `maps` are the ones that
    /// they can name.
    pub fn new(
        settings: &ScenePhysics,
        maps: Arc<BTreeMap<String, TileMap>>,
        solids: &mut [Solid],
    ) -> Self {
        let gravity = Vec3::from(settings.gravity);
        Self(match settings.space {
            Space::Flat => Engine::Flat(Box::new(flat::Engine::new(gravity, maps, solids))),
            Space::Full => Engine::Full(Box::new(full::Engine::new(gravity, maps, solids))),
        })
    }

    /// Goes on from `solids` as [`Physics::step`] left them in another game, in which
    /// [`Physics::began_touching`] and [`Physics::touching_pairs`] said this.
    pub fn resume(
        settings: &ScenePhysics,
        maps: Arc<BTreeMap<String, TileMap>>,
        solids: &mut [Solid],
        began_touching: Vec<(String, String)>,
        touching: BTreeSet<(String, String)>,
    ) -> Self {
        let mut physics = Self::new(settings, maps, solids);
        in_either_space!(&mut physics.0, engine => engine.go_on_from(began_touching, touching));
        physics
    }

    /// Moves `solids`, which are all there are now in the order of their names, by one step of game
    /// time.
    ///
    /// # Panics
    /// When a solid has a size, position, rotation or velocity that cannot be simulated.
    pub fn step(&mut self, seconds: f32, solids: &mut [Solid]) {
        in_either_space!(&mut self.0, engine => engine.step(seconds, solids));
    }

    /// Whether things only move in x and y.
    pub fn is_flat(&self) -> bool {
        matches!(self.0, Engine::Flat(_))
    }

    /// Ids of the solids that touched `id` after the last step, in order.
    pub fn touching(&self, id: &str) -> Vec<&str> {
        in_either_space!(&self.0, engine => engine.touching(id))
    }

    /// The strongest hit that `id` got in the last step.
    pub fn hit(&self, id: &str) -> Option<Hit> {
        in_either_space!(&self.0, engine => engine.hit(id))
    }

    /// The solid that `id` is deepest inside of after the last step, and how deep, in metres.
    pub fn overlap(&self, id: &str) -> Option<(f32, &str)> {
        in_either_space!(&self.0, engine => engine.overlap(id))
    }

    /// Where things fall to, in metres per second squared.
    pub fn gravity(&self) -> Vec3 {
        in_either_space!(&self.0, engine => engine.gravity())
    }

    /// Pairs of solids that began to touch during the last step, in order.
    pub fn began_touching(&self) -> &[(String, String)] {
        in_either_space!(&self.0, engine => engine.began_touching())
    }

    /// Every pair of solids that touched after the last step, each in alphabetical order.
    pub fn touching_pairs(&self) -> BTreeSet<(String, String)> {
        in_either_space!(&self.0, engine => engine.touching_pairs())
    }

    /// The first solid on the way of `ray` that is not a sensor and not `ignored`.
    pub fn cast_ray(&self, ray: &Ray, ignored: &dyn Fn(&str) -> bool) -> Option<RayHit> {
        in_either_space!(&self.0, engine => engine.cast_ray(ray, ignored))
    }

    /// What `id` stands on: nothing when it is in the air or on a slope too steep for it.
    pub fn ground_under(&self, id: &str) -> Option<Ground> {
        in_either_space!(&self.0, engine => engine.ground_under(id))
    }

    /// The way of the character `id`, which is at `from`, without the solids `ignored`: nothing when
    /// it is not a character or it has no ground that stays under it.
    pub fn find_path(
        &self,
        (id, from): (&str, Vec3),
        trip: Trip,
        ignored: &dyn Fn(&str) -> bool,
    ) -> Option<Path> {
        in_either_space!(&self.0, engine => engine.find_path((id, from), trip, ignored))
    }
}
