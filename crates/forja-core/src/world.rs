use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::sync::Arc;

use forja_physics::{Ground, Physics, Ray, RayHit, Solid};
use forja_pieces::Piece;
use forja_schema::{
    Actor, Breaks, Camera, Cloth, Coat, Copies, Emitter, Entity, EntityPhysics, Fog, Hair, Label,
    Lamp, Land, Look, Menu, ModelAnimation, Paint, Scene, Shape, Sky, SlowThing, Smoke, Sprite,
    Sun, Text, TileChanges, TileMap, Value, Water, Wind, Worn, unique_names,
};
use glam::{EulerRot, Quat, Vec3};
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;
use serde::{Deserialize, Serialize};

use crate::View;
use crate::grid::Grid;
use crate::looks::Looks;
use crate::menu::{MenuChoice, MenuState};
use crate::pools::Pools;
use crate::puppets::Puppets;
use crate::regions::RegionState;
use crate::ripples::{Ripple, Ripples};
use crate::smoke::{SmokeCloud, SmokeHole, Smokes};
use crate::soft::{SoftThing, SoftThings};
use crate::trails::{Past, Trails};

/// Most events a game keeps; the oldest are forgotten first.
pub const MAX_EVENTS: usize = 10_000;
/// Gravity of what hangs in a scene without physics.
const EARTH: Vec3 = Vec3::new(0.0, -9.81, 0.0);

/// Everything that exists at one tick. `S` is the game's own state, such as the score.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct World<S> {
    pub(crate) tick: u64,
    /// Every entity by id, always visited in the same order.
    #[serde(deserialize_with = "unique_names")]
    pub bodies: BTreeMap<String, Body>,
    /// The game's own state.
    pub state: S,
    /// Point of view.
    pub camera: Camera,
    /// Colour behind everything.
    pub background: [f32; 3],
    /// The light.
    pub sun: Sun,
    /// What surrounds the level, instead of `background`.
    pub sky: Option<Sky>,
    /// The air.
    pub fog: Option<Fog>,
    /// The air that moves cloth and hair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<Wind>,
    /// How the light becomes a picture.
    pub look: Option<Look>,
    /// The letters over the picture, by name.
    #[serde(deserialize_with = "unique_names")]
    pub texts: BTreeMap<String, Text>,
    pub(crate) random: Pcg32,
    /// Left out of the hash: it only depends on what `bodies` were in each tick, and any
    /// difference in it moves them.
    #[serde(skip)]
    pub(crate) physics: Option<Physics>,
    /// Left out of the hash for the same reason.
    #[serde(skip)]
    pub(crate) trails: Trails,
    /// Left out of the hash because no rule sees it.
    #[serde(skip)]
    pub(crate) ripples: Ripples,
    /// Left out of the hash because no rule sees it.
    #[serde(skip)]
    pub(crate) looks: Looks,
    /// The tile maps of the scene. Left out of the hash because nothing changes them.
    #[serde(skip)]
    pub(crate) maps: Arc<BTreeMap<String, TileMap>>,
    /// The grounds of the scene. Left out of the hash because nothing changes them.
    #[serde(skip)]
    pub(crate) lands: Arc<BTreeMap<String, Land>>,
    /// Where the copies of the scene are, for the same reason.
    #[serde(skip)]
    pub(crate) copies: Arc<BTreeMap<String, Copies>>,
    /// Left out of the hash because no rule changes it.
    #[serde(skip)]
    pub(crate) puppets: Puppets,
    #[serde(skip)]
    events: VecDeque<Event>,
    events_total: u64,
    events_hash: u64,
    /// The menus of the scene, open or not, by name.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub menus: BTreeMap<String, Menu>,
    #[serde(default, skip_serializing_if = "MenuState::is_default")]
    pub(crate) menu: MenuState,
    /// Nothing until the rules enter another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level: Option<String>,
    /// The level that the rules entered in this tick.
    #[serde(skip)]
    pub(crate) entering: Option<String>,
    /// A game without smoke has the hash that it had before there was any.
    #[serde(default, skip_serializing_if = "Smokes::is_empty")]
    smokes: Smokes,
    /// Which regions of the map are there, and how the others were left.
    #[serde(default, skip_serializing_if = "RegionState::is_empty")]
    regions: RegionState,
    /// The cloth and the hair.
    #[serde(default, skip_serializing_if = "SoftThings::is_empty")]
    pub(crate) soft: SoftThings,
    /// What the pools have.
    #[serde(default, skip_serializing_if = "Pools::is_empty")]
    pub(crate) pools: Pools,
}

/// One entity during the game.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    /// Roles the game rules look for.
    pub tags: BTreeSet<String>,
    /// What only the rules use, such as the health. [`Body::number`], [`Body::flag`] and
    /// [`Body::text`] read them and [`Body::set`] changes them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(deserialize_with = "unique_names")]
    pub values: BTreeMap<String, Value>,
    /// Centre, in metres.
    pub position: Vec3,
    /// How it is turned; it must be a unit quaternion. Written as `[x, y, z, w]`, not in degrees.
    pub rotation: Quat,
    /// What it looks like.
    pub shape: Shape,
    /// Full width, height and depth before it turns, in metres.
    pub size: Vec3,
    /// Linear RGB from 0 to 1.
    pub color: [f32; 3],
    /// How its shape looks, instead of a plain colour. [`Coat::set`] changes its numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Coat>,
    /// What a material with `reads_grid` reads at each place of it. The rules make it and change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<Grid>,
    /// Name of the model to draw instead of the shape, from the scene. The rules may change it.
    pub model: Option<String>,
    /// The animation that the model plays; without it the model is at rest.
    /// [`ModelAnimation::play`] changes it.
    pub animation: Option<ModelAnimation>,
    /// How much of each shape of the model is seen, from 0 to 1, whatever the animation says. The
    /// rules may change it in every tick, for a face that speaks or blinks.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(deserialize_with = "unique_names")]
    pub expression: BTreeMap<String, f32>,
    /// The sprite to draw instead of the shape. [`Sprite::play`] changes its animation.
    pub sprite: Option<Sprite>,
    /// The drawn character with bones to draw instead of the shape. `animation` says what it does, and
    /// [`World::bone`] where its bones are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub puppet: Option<Actor>,
    /// Name of the tile map to draw instead of the shape, from the scene.
    pub map: Option<String>,
    /// Name of the places, from the scene, in which its model is drawn instead of here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<String>,
    /// Name of the ground to draw instead of the shape, from the scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub land: Option<String>,
    /// The tiles of its map that [`World::set_tile`] changed.
    #[serde(default, skip_serializing_if = "TileChanges::is_empty")]
    pub changed_tiles: TileChanges,
    /// The layer of its sprite, map, particles or label, how much of them is seen and how their
    /// colours mix. The rules may change it in every tick, for example to make it fade.
    #[serde(default, skip_serializing_if = "Paint::is_default")]
    pub paint: Paint,
    /// Whether its sprite or map stops the light of the lamps with `flat_shadows`. The rules may
    /// change it, such as for a door of glass.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocks_light: bool,
    /// The particles that come out of it. To start them, give them the tick of the world.
    pub emitter: Option<Emitter>,
    /// Letters on it or above it.
    pub label: Option<Label>,
    /// The light that it gives.
    pub lamp: Option<Lamp>,
    /// Water that fills its box up to the top, instead of its shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<Water>,
    /// Its box is a pool where substances move. [`World::pour`] adds more of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<forja_schema::Pool>,
    /// Whether its box is a room, in which light bounces and what shines reflects the things.
    pub room: bool,
    /// The smoke that comes out of it. To start it, give it the tick of the world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smoke: Option<Smoke>,
    /// Cloth to draw instead of the shape. The rules may change it; another size, `held` or
    /// `fullness` hangs it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloth: Option<Cloth>,
    /// Hair that grows from it. The rules may change it; another size, `length` or `guides` combs it
    /// again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hair: Option<Hair>,
    /// Who wears its cloth or hair. While it is worn, the engine writes its `position` and
    /// `rotation` in every tick; without this the rules may move it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worn: Option<Worn>,
    /// Metres per second. It only moves an entity with `physics` in a scene with physics.
    pub velocity: Vec3,
    /// Radians per second around each axis; like `velocity`, only for physics.
    pub spin: Vec3,
    /// How it collides, if it does.
    pub physics: Option<EntityPhysics>,
    /// How it breaks. [`World::break_apart`] breaks it, and so does a hit when `hit_speed` says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breaks: Option<Breaks>,
    /// Which piece it is of something that broke. It is drawn and collides with the shape of the
    /// piece, and `size` is the box around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<Piece>,
}

/// Something the rules report, so that a reader knows why the state changed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    /// The tick played that shows its result: `capture` it to see what happened.
    pub tick: u64,
    /// What happened, such as `coin_collected`.
    pub kind: &'static str,
    /// The entity it happened to.
    pub entity: String,
    /// Where the entity was, in metres; nothing when it no longer existed.
    pub position: Option<Vec3>,
}

impl<S: Clone + Serialize> World<S> {
    /// The same world, with only the events of the last tick.
    pub(crate) fn fork(&self) -> Self {
        Self {
            tick: self.tick,
            bodies: self.bodies.clone(),
            state: self.state.clone(),
            camera: self.camera.clone(),
            background: self.background,
            sun: self.sun.clone(),
            sky: self.sky.clone(),
            fog: self.fog.clone(),
            wind: self.wind.clone(),
            look: self.look.clone(),
            texts: self.texts.clone(),
            random: self.random.clone(),
            physics: self.physics.clone(),
            trails: self.trails.clone(),
            ripples: self.ripples.clone(),
            looks: self.looks.clone(),
            maps: self.maps.clone(),
            lands: self.lands.clone(),
            copies: self.copies.clone(),
            puppets: self.puppets.clone(),
            events_total: self.events_total,
            events_hash: self.events_hash,
            menus: self.menus.clone(),
            menu: self.menu.clone(),
            level: self.level.clone(),
            entering: self.entering.clone(),
            smokes: self.smokes.clone(),
            regions: self.regions.clone(),
            soft: self.soft.clone(),
            pools: self.pools.clone(),
            events: self.new_events().cloned().collect(),
        }
    }
}

impl<S: Serialize> World<S> {
    pub(crate) fn new(scene: &Scene, state: S) -> Self {
        let mut world = Self::without_physics(scene, state);
        world.follow_regions(scene, true);
        world.start_physics(scene);
        world.trails.record(0, 0.0, &world.bodies);
        world
    }

    /// Finds what touches where the bodies are now, and hangs the cloth and the hair there.
    pub(crate) fn start_physics(&mut self, scene: &Scene) {
        self.physics = scene.physics.as_ref().map(|settings| {
            Physics::new(settings, self.maps.clone(), &mut solids_of(&self.lands, &mut self.bodies))
        });
        self.soft.start(&self.bodies);
        self.pools.start(&self.bodies);
    }

    fn without_physics(scene: &Scene, state: S) -> Self {
        let bodies = scene.entities.iter().map(|entity| (entity.id.clone(), Body::from(entity)));
        Self {
            tick: 0,
            trails: Trails::from(scene),
            ripples: Ripples::default(),
            looks: Looks::from(scene),
            puppets: Puppets::from(scene),
            bodies: bodies.collect(),
            state,
            camera: scene.camera.clone(),
            background: scene.background,
            sun: scene.sun.clone().unwrap_or_default(),
            sky: scene.sky.clone(),
            fog: scene.fog.clone(),
            wind: scene.wind.clone(),
            look: scene.look.clone(),
            texts: scene.texts.clone(),
            random: Pcg32::seed_from_u64(scene.seed),
            physics: None,
            maps: Arc::new(scene.maps.clone()),
            lands: Arc::new(scene.lands.clone()),
            copies: Arc::new(scene.copies.clone()),
            events: VecDeque::new(),
            events_total: 0,
            events_hash: Fnv1a::default().0,
            menus: scene.menus.clone(),
            menu: MenuState::default(),
            level: None,
            entering: None,
            smokes: Smokes::default(),
            regions: RegionState::default(),
            soft: SoftThings::new(gravity_of(scene)),
            pools: Pools::new(scene),
        }
    }

    /// Goes to another level when this tick ends, instead of what the physics would do in it. `level`
    /// is one of `levels` of the scene. Everything is then as in the new scene, except the game's own
    /// state, the count of ticks, the random sequence and the events. [`Game::enter`](crate::Game::enter)
    /// may bring more.
    pub fn enter(&mut self, level: &str) {
        self.entering = Some(level.to_string());
    }

    /// Where the copies `name` of the scene are.
    pub fn copies(&self, name: &str) -> Option<&Arc<Vec<[f32; 5]>>> {
        self.copies.get(name)?.read.as_ref()
    }

    /// The level entered last with [`enter`](Self::enter); nothing in the scene where the game started.
    pub fn level(&self) -> Option<&str> {
        self.level.as_deref()
    }

    /// Puts the scene of `level` in the place of this one, and gives back the entities that were there.
    /// Its physics wait for [`start_physics`](Self::start_physics).
    pub(crate) fn change_level(&mut self, level: String, scene: &Scene) -> BTreeMap<String, Body> {
        // Every field is named, so that a new one cannot be forgotten.
        let World {
            bodies,
            camera,
            background,
            sun,
            sky,
            fog,
            wind,
            look,
            texts,
            menus,
            menu: _,
            physics,
            smokes,
            regions: _,
            soft,
            pools,
            trails,
            maps,
            lands,
            copies,
            ripples,
            looks: _,
            puppets,
            state: (),
            tick: _,
            random: _,
            events: _,
            events_total: _,
            events_hash: _,
            level: _,
            entering: _,
        } = World::without_physics(scene, ());
        (self.camera, self.background, self.sun) = (camera, background, sun);
        (self.sky, self.fog, self.wind, self.look, self.texts) = (sky, fog, wind, look, texts);
        (self.physics, self.smokes, self.soft, self.trails) = (physics, smokes, soft, trails);
        (self.menus, self.maps, self.puppets) = (menus, maps, puppets);
        (self.ripples, self.lands, self.copies) = (ripples, lands, copies);
        self.pools = pools;
        // It was of the level left.
        self.menu.open = None;
        self.level = Some(level);
        let before = std::mem::replace(&mut self.bodies, bodies);
        let start = self.tick.saturating_add(1);
        self.bodies.values_mut().for_each(|body| body.start_at(start));
        let state = |_| RegionState::starting_at(start);
        self.regions = scene.regions.as_ref().map(state).unwrap_or_default();
        self.follow_regions(scene, true);
        before
    }

    /// What the rules turned on in [`look`](Self::look) that was neither in the `look` nor in the
    /// `other_looks` of the scene, with the first tick. A picture may have stopped for a moment then.
    pub fn late_effects(&self) -> &BTreeMap<&'static str, u64> {
        &self.looks.late
    }

    /// What the rules made appear that the level did not have when it started and its scene does not name
    /// in `may_show`, with the first tick. A picture may have stopped for a moment then.
    pub fn late_things(&self) -> &BTreeMap<SlowThing, u64> {
        &self.looks.late_things
    }

    /// Ids of the entities with `tag`, in order.
    pub fn ids_with_tag(&self, tag: &str) -> Vec<String> {
        let tagged = self.bodies.iter().filter(|(_, body)| body.tags.contains(tag));
        tagged.map(|(id, _)| id.clone()).collect()
    }

    /// The next random number, the same for the same seed.
    pub fn random_u32(&mut self) -> u32 {
        self.random.next_u32()
    }

    /// Opens one of `menus` when this tick ends, with its first entry ready to choose. Until the
    /// player closes it the rules do not run, nothing moves and [`tick`](Self::tick) stands still.
    /// The rules find what was chosen in [`menu_choice`](Self::menu_choice).
    ///
    /// A level entered in the same tick takes it away without a choice: to open one in the new level,
    /// do it in [`Game::enter`](crate::Game::enter). When the game ends in this tick, nobody can answer it.
    pub fn open_menu(&mut self, menu: &str) {
        assert!(self.menus.contains_key(menu), "the rules open the menu {menu:?}, not in `menus`");
        self.menu.open(menu);
        self.emit_at("menu_opened", menu, None);
    }

    /// The menu that is open and the number of the entry that would be chosen now.
    pub fn open_menu_entry(&self) -> Option<(&str, usize)> {
        self.menu.open.as_ref().map(|open| (open.name.as_str(), open.entry))
    }

    /// How the last menu was closed, only in the first tick after it.
    pub fn menu_choice(&self) -> Option<&MenuChoice> {
        self.menu.choice.as_ref()
    }

    /// Exchanges what a player sees for `view`.
    pub(crate) fn swap_view(&mut self, view: &mut View) {
        std::mem::swap(&mut self.camera, &mut view.camera);
        std::mem::swap(&mut self.look, &mut view.look);
        std::mem::swap(&mut self.texts, &mut view.texts);
    }

    /// Exchanges where some things are for `places`.
    pub(crate) fn swap_places(&mut self, places: &mut BTreeMap<String, (Vec3, Quat)>) {
        for (id, (position, rotation)) in places {
            if let Some(body) = self.bodies.get_mut(id) {
                std::mem::swap(&mut body.position, position);
                std::mem::swap(&mut body.rotation, rotation);
            }
        }
    }

    /// Ticks played so far, those of the menus included: the count of the input logs, the events and
    /// the commands. The rules use [`tick`](Self::tick).
    pub fn ticks_played(&self) -> u64 {
        self.tick.saturating_add(self.menu.ticks)
    }

    /// The clock of the game: ticks simulated so far, without those of the menus.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The entities that touch `id`, or are about to, in alphabetical order. The physics look for
    /// them before they move things, so the answer can be one tick late.
    pub fn touching(&self, id: &str) -> Vec<&str> {
        let mut found = self.physics.as_ref().map(|it| it.touching(id)).unwrap_or_default();
        found.retain(|other| self.bodies.contains_key(id) && self.bodies.contains_key(*other));
        found
    }

    /// Pairs of entities that began to touch in the last tick, each pair in alphabetical order. One
    /// that broke in that tick is here, but no longer in [`bodies`](Self::bodies).
    pub fn began_touching(&self) -> &[(String, String)] {
        self.physics.as_ref().map(Physics::began_touching).unwrap_or_default()
    }

    /// The entity that `id` is deepest inside of, and how deep, in metres. Things that rest are a
    /// few millimetres inside each other.
    pub fn overlap(&self, id: &str) -> Option<(f32, &str)> {
        let (depth, other) = self.physics.as_ref()?.overlap(id)?;
        (self.bodies.contains_key(id) && self.bodies.contains_key(other)).then_some((depth, other))
    }

    /// Where things fall to, in metres per second squared; nothing in a scene without physics.
    pub fn gravity(&self) -> Option<Vec3> {
        self.physics.as_ref().map(Physics::gravity)
    }

    /// The first entity with physics on the way of `ray`, as the physics left them. Sensors and the
    /// entity `ignored`, usually the one that looks, do not stop it.
    pub fn cast_ray(&self, ray: &Ray, ignored: &str) -> Option<RayHit> {
        let ignored = |id: &str| id == ignored || !self.bodies.contains_key(id);
        self.physics.as_ref()?.cast_ray(ray, &ignored)
    }

    /// What `id` stands on, as the physics left it: nothing when it is in the air, on a slope too
    /// steep for it or in a scene without gravity. A character may jump when there is something.
    pub fn ground_under(&self, id: &str) -> Option<Ground> {
        let ground = self.physics.as_ref()?.ground_under(id)?;
        (self.bodies.contains_key(id) && self.bodies.contains_key(&ground.entity)).then_some(ground)
    }

    /// The share of what is at `to` that is seen from `from` through the smoke, from 0 to 1. It knows
    /// nothing of walls: for those there is [`cast_ray`](Self::cast_ray).
    pub fn seen_through_smoke(&self, from: Vec3, to: Vec3) -> f32 {
        self.smokes.seen_through((from, to), &self.bodies)
    }

    /// How thick the smoke is at a point: 0 without any, and 1 deep inside it.
    pub fn smoke_at(&self, point: Vec3) -> f32 {
        self.smokes.at(point, &self.bodies)
    }

    /// Opens a hole in the smoke, for a shot or an explosion. It goes through walls: end it where
    /// [`cast_ray`](Self::cast_ray) says that the shot does.
    pub fn pierce_smoke(&mut self, hole: SmokeHole) {
        self.smokes.pierce(hole);
    }

    /// The smoke of each entity, to draw it.
    pub fn smoke_clouds(&self) -> impl Iterator<Item = SmokeCloud> {
        self.smokes.pictures(&self.bodies)
    }

    /// The holes in the smoke, as large as they are now.
    pub fn smoke_holes(&self) -> impl Iterator<Item = SmokeHole> {
        self.smokes.holes()
    }

    /// Names of the regions of the map that are there now, such as `3_5` for column 3 and row 5. Their
    /// entities are in `bodies` with the name before their id, such as `3_5.door`.
    ///
    /// An entity that the rules add with such an id goes away and comes back as the others, so its id
    /// has to be new in the whole game: look for it in [`body_away`](Self::body_away) too.
    pub fn regions(&self) -> impl Iterator<Item = String> {
        self.regions.here()
    }

    /// An entity of a region that is not there now, if it is not as its file says.
    pub fn body_away(&self, id: &str) -> Option<&Body> {
        self.regions.body_away(id)
    }

    /// Changes which regions of the map are there, before anything moves, so that who arrives finds
    /// the floor. `all` that are near come at once, instead of little by little.
    pub(crate) fn follow_regions(&mut self, scene: &Scene, all: bool) {
        if let Some(regions) = &scene.regions {
            self.soft.follow_wearers(&mut self.bodies);
            self.regions.follow(regions, &self.camera, &mut self.bodies, all);
        }
    }

    /// How the cloth or the hair of an entity is now.
    pub fn soft_thing(&self, id: &str) -> Option<SoftThing<'_>> {
        self.soft.get(id)
    }

    /// After the rules of a tick: the physics move everything, what was hit breaks, and then the smoke, the
    /// cloth and the hair move.
    pub(crate) fn advance(&mut self, seconds: f32) {
        self.soft.start(&self.bodies);
        if let Some(gravity) = self.gravity() {
            self.pools.advance(seconds, gravity, &mut self.bodies, &self.maps);
        }
        if let Some(physics) = &mut self.physics {
            physics.step(seconds, &mut solids_of(&self.lands, &mut self.bodies));
        }
        self.remove_old_pieces(seconds);
        self.break_what_was_hit();
        self.smokes.advance((self.tick, seconds), &self.bodies, self.physics.as_ref());
        self.soft.advance((self.tick, seconds), &mut self.bodies, self.wind.as_ref());
    }

    pub(crate) fn end_tick(&mut self, seconds: f32) {
        self.tick = self.tick.saturating_add(1);
        self.trails.record(self.tick, seconds, &self.bodies);
        self.ripples.record(self.tick, seconds, &self.bodies);
    }

    /// The rings on the water, from the oldest. Whatever moves in the water leaves them; no rule needs
    /// to ask for them.
    pub fn ripples(&self) -> impl Iterator<Item = &Ripple> {
        self.ripples.all.iter()
    }

    /// Moves the water at `place`, on its surface, for what is not an entity: rain, a shot or an oar.
    /// `radius` is the one of what falls, and `height` the one of the ripple at its start, in metres.
    /// Nothing happens unless all are numbers and both are more than 0.
    pub fn stir_water(&mut self, place: Vec3, radius: f32, height: f32) {
        let is_right = |it: f32| it.is_finite() && it > 0.0;
        if place.is_finite() && is_right(radius) && is_right(height) {
            let flow = Vec3::ZERO;
            let tick = self.tick;
            self.ripples.add(Ripple { tick, position: place, flow, radius, height });
        }
    }

    /// Where the entity `id` was, oldest first, while particles that it left behind may last.
    /// It went straight from each place to the next, and since the last it has not moved. Nothing
    /// for an entity whose particles go with it.
    pub fn trail(&self, id: &str) -> impl Iterator<Item = &Past> {
        self.trails.of.get(id).into_iter().flatten()
    }

    /// Reports that something happened to `entity`. Report it before removing the entity, so that
    /// the event, and its sound, have a place.
    pub fn emit(&mut self, kind: &'static str, entity: &str) {
        self.emit_at(kind, entity, self.bodies.get(entity).map(|body| body.position));
    }

    pub(crate) fn emit_at(&mut self, kind: &'static str, entity: &str, position: Option<Vec3>) {
        let tick = self.ticks_played().saturating_add(1);
        let event = Event { tick, kind, entity: entity.to_string(), position };
        let mut hash = Fnv1a(self.events_hash);
        for bytes in [&event.tick.to_le_bytes()[..], kind.as_bytes(), &[0], entity.as_bytes(), &[0]]
        {
            hash.add(bytes);
        }
        self.events_hash = hash.0;
        self.events_total = self.events_total.saturating_add(1);
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    /// The last [`MAX_EVENTS`] events, oldest first.
    pub fn events(&self) -> impl ExactSizeIterator<Item = &Event> {
        self.events.iter()
    }

    /// The events of the last tick played.
    pub fn new_events(&self) -> impl Iterator<Item = &Event> {
        let now = self.ticks_played();
        let older = self.events.partition_point(|event| event.tick < now);
        self.events.range(older..)
    }

    /// How many events happened, kept or not.
    pub fn events_total(&self) -> u64 {
        self.events_total
    }

    /// Fingerprint of everything the rules can change, past events included: equal worlds have equal hashes on
    /// every run. It reads the exact bits of each number, so NaN and infinity count as different.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn hash(&self) -> Result<u64, HashError> {
        postcard::to_io(self, Fnv1a::default()).map(|hash| hash.0).map_err(HashError)
    }
}

/// What pulls the cloth and the hair of `scene` down.
pub(crate) fn gravity_of(scene: &Scene) -> Vec3 {
    scene.physics.as_ref().map_or(EARTH, |physics| physics.gravity.into())
}

pub(crate) fn solids_of<'a>(
    lands: &'a BTreeMap<String, Land>,
    bodies: &'a mut BTreeMap<String, Body>,
) -> Vec<Solid<'a>> {
    let solids = bodies.iter_mut().filter_map(|(id, body)| {
        Some(Solid {
            id,
            settings: body.physics.as_ref()?,
            shape: body.shape,
            piece: body.piece.as_ref(),
            map: body.map.as_deref(),
            land: body.land.as_ref().and_then(|name| lands.get(name)?.read.as_ref()),
            tiles: &body.changed_tiles,
            size: body.size,
            position: &mut body.position,
            rotation: &mut body.rotation,
            velocity: &mut body.velocity,
            spin: &mut body.spin,
        })
    });
    solids.collect()
}

/// The game's own state cannot be serialized.
#[derive(Debug)]
pub struct HashError(postcard::Error);

impl std::fmt::Display for HashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the game's own state cannot be serialized: {}", self.0)
    }
}

impl std::error::Error for HashError {}

/// A white box of one metre that does not collide.
impl Default for Body {
    fn default() -> Self {
        Self {
            tags: BTreeSet::new(),
            values: BTreeMap::new(),
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            shape: Shape::Box,
            size: Vec3::ONE,
            color: [1.0; 3],
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            material: None,
            grid: None,
            model: None,
            animation: None,
            expression: BTreeMap::new(),
            sprite: None,
            puppet: None,
            map: None,
            land: None,
            copies: None,
            changed_tiles: TileChanges::default(),
            paint: Paint::default(),
            blocks_light: false,
            emitter: None,
            label: None,
            lamp: None,
            water: None,
            pool: None,
            room: false,
            smoke: None,
            cloth: None,
            hair: None,
            worn: None,
            physics: None,
            breaks: None,
            piece: None,
        }
    }
}

impl Body {
    /// Counts what its scene says that starts at a tick from `tick`, when the level is entered.
    pub(crate) fn start_at(&mut self, tick: u64) {
        let starts = [
            self.animation.as_mut().map(|it| &mut it.start),
            self.sprite.as_mut().map(|it| &mut it.start),
            self.emitter.as_mut().map(|it| &mut it.start),
            self.smoke.as_mut().map(|it| &mut it.start),
        ];
        for start in starts.into_iter().flatten() {
            *start = start.saturating_add(tick);
        }
    }
}

impl From<&Entity> for Body {
    fn from(entity: &Entity) -> Self {
        let [x, y, z] = entity.rotation.map(f32::to_radians);
        Self {
            tags: entity.tags.clone(),
            values: entity.values.clone(),
            position: entity.position.into(),
            rotation: Quat::from_euler(EulerRot::XYZEx, x, y, z),
            shape: entity.shape,
            size: entity.size.into(),
            color: entity.color,
            material: entity.material.clone(),
            grid: None,
            model: entity.model.clone(),
            animation: entity.animation.clone(),
            expression: entity.expression.clone(),
            sprite: entity.sprite.clone(),
            puppet: entity.puppet.clone(),
            map: entity.map.clone(),
            land: entity.land.clone(),
            copies: entity.copies.clone(),
            changed_tiles: TileChanges::default(),
            paint: entity.paint,
            blocks_light: entity.blocks_light,
            emitter: entity.emitter.clone(),
            label: entity.label.clone(),
            lamp: entity.lamp.clone(),
            water: entity.water.clone(),
            pool: entity.pool.clone(),
            room: entity.room,
            smoke: entity.smoke.clone(),
            cloth: entity.cloth.clone(),
            hair: entity.hair.clone(),
            worn: entity.worn.clone(),
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            physics: entity.physics.clone(),
            breaks: entity.breaks.clone(),
            piece: None,
        }
    }
}

impl Body {
    /// The number called `name`; nothing when there is none or it is not a number.
    pub fn number(&self, name: &str) -> Option<f64> {
        self.values.get(name)?.as_number()
    }

    /// Whether the value called `name` is `true`; nothing when there is none or it is of another
    /// kind.
    pub fn flag(&self, name: &str) -> Option<bool> {
        self.values.get(name)?.as_flag()
    }

    /// The text called `name`; nothing when there is none or it is not a text.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.values.get(name)?.as_text()
    }

    /// Gives the value called `name` a number, a flag or a text. The limits of a scene do not
    /// apply here.
    pub fn set(&mut self, name: &str, value: impl Into<Value>) {
        self.values.insert(name.to_string(), value.into());
    }

    /// Whether the boxes given by `size` share space, as if neither was turned; touching sides do
    /// not count.
    pub fn overlaps(&self, other: &Self) -> bool {
        let distance = (self.position - other.position).abs() * 2.0;
        distance.cmplt(self.size + other.size).all()
    }
}

/// FNV-1a: the standard library's hasher may change between Rust versions.
struct Fnv1a(u64);

impl Default for Fnv1a {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv1a {
    fn add(&mut self, bytes: &[u8]) {
        const PRIME: u64 = 0x0100_0000_01b3;
        self.0 = bytes.iter().fold(self.0, |hash, b| (hash ^ u64::from(*b)).wrapping_mul(PRIME));
    }
}

impl io::Write for Fnv1a {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.add(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(x: f32) -> Body {
        Body { position: Vec3::new(x, 0.0, 0.0), ..Body::default() }
    }

    fn world_with_a_coin() -> World<()> {
        let scene = forja_schema::parse_scene(
            r#"{"format": 2, "seed": 1, "background": [0, 0, 0], "camera": {"position": [0, 1, 1],
            "target": [0, 0, 0], "projection": {"kind": "orthographic", "height": 1}}, "entities":
            [{"id": "coin", "position": [3, 0, 0], "size": [1, 1, 1], "color": [1, 1, 0],
            "values": {"worth": 5}}]}"#,
        );
        World::new(&scene.unwrap(), ())
    }

    #[test]
    fn the_values_of_an_entity_reach_the_rules_and_the_replay_check() {
        let mut world = world_with_a_coin();
        let before = world.hash().unwrap();
        assert_eq!(world.bodies["coin"].number("worth"), Some(5.0));
        world.bodies.get_mut("coin").unwrap().set("worth", 6.0);
        assert_ne!(world.hash().unwrap(), before, "a value is part of the game");
        let mut hash_with = |value: Value| {
            world.bodies.get_mut("coin").unwrap().set("worth", value);
            world.hash().unwrap()
        };
        assert_ne!(hash_with(false.into()), hash_with("".into()), "and so is its kind");
    }

    #[test]
    fn touching_boxes_do_not_overlap() {
        assert!(body(0.0).overlaps(&body(0.99)));
        assert!(!body(0.0).overlaps(&body(1.0)));
    }

    #[test]
    fn rules_read_and_change_the_values_of_a_body() {
        let mut door = body(0.0);
        door.set("health", 3.0);
        door.set("locked", true);
        door.set("key", "gold");
        assert_eq!((door.number("health"), door.text("key")), (Some(3.0), Some("gold")));
        assert_eq!(
            (door.number("key"), door.number("missing"), door.text("health")),
            (None, None, None)
        );
        assert_eq!(
            [door.flag("locked"), door.flag("missing"), door.flag("key")],
            [Some(true), None, None]
        );
        door.set("health", 2);
        door.set("key", String::new());
        assert_eq!((door.number("health"), door.text("key")), (Some(2.0), Some("")));
    }

    #[test]
    fn turns_around_x_then_y_then_z_of_the_level() {
        let turned = |rotation: [f32; 3], point| {
            let entity = Entity {
                id: "a".to_string(),
                tags: BTreeSet::new(),
                values: BTreeMap::new(),
                position: [0.0; 3],
                rotation,
                shape: Shape::Box,
                size: [1.0; 3],
                color: [0.0; 3],
                material: None,
                model: None,
                animation: None,
                expression: BTreeMap::new(),
                sprite: None,
                puppet: None,
                map: None,
                land: None,
                copies: None,
                paint: Paint::default(),
                blocks_light: false,
                emitter: None,
                label: None,
                lamp: None,
                water: None,
                pool: None,
                room: false,
                smoke: None,
                cloth: None,
                hair: None,
                worn: None,
                physics: None,
                breaks: None,
            };
            Body::from(&entity).rotation * point
        };
        let cases = [
            ([90.0, 0.0, 0.0], Vec3::Y, Vec3::Z),
            ([0.0, 90.0, 0.0], Vec3::Z, Vec3::X),
            ([0.0, 0.0, 90.0], Vec3::X, Vec3::Y),
            ([90.0, 90.0, 0.0], Vec3::Y, Vec3::X),
            ([0.0, 90.0, 90.0], Vec3::Z, Vec3::Y),
        ];
        let bits = turned([10.0, 20.0, 30.0], Vec3::X).to_array().map(f32::to_bits);
        assert_eq!(bits, [0x3f50_550b, 0x3ef0_8fb1, 0xbeaf_1d44], "the same on every system");
        for (rotation, from, to) in cases {
            let found = turned(rotation, from);
            assert!(found.distance(to) < 1e-6, "{rotation:?}: {found}");
        }
    }

    #[test]
    fn hash_matches_the_published_fnv1a_values() {
        let mut hash = Fnv1a::default();
        assert_eq!(hash.0, 0xcbf2_9ce4_8422_2325);
        hash.add(b"foobar");
        assert_eq!(hash.0, 0x8594_4171_f739_67e8);
    }

    #[test]
    fn an_event_keeps_the_place_of_its_entity_and_is_new_for_one_tick() {
        let mut world = world_with_a_coin();
        world.emit("found", "coin");
        world.bodies.remove("coin");
        world.emit("gone", "coin");
        world.end_tick(0.1);
        let new = |world: &World<()>| -> Vec<_> {
            world.new_events().map(|event| (event.kind, event.position)).collect()
        };
        assert_eq!(new(&world), [("found", Some(Vec3::new(3.0, 0.0, 0.0))), ("gone", None)]);
        world.end_tick(0.1);
        assert_eq!(new(&world), []);
    }
}
