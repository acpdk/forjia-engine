//! What 2D and 3D share. `super` is `flat` or `full`: it says which Rapier this is and how its
//! numbers become the game's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use forja_pieces::{Cell, Cut, Piece};
use forja_schema::{EntityPhysics, Motion, Shape, TileMap};
use glam::{Quat, Vec3};

use super::rapier::{
    ActiveCollisionTypes, ActiveEvents, ActiveHooks, CoefficientCombineRule, Collider,
    ColliderBuilder, ColliderHandle, ColliderSet, CollisionEvent, ContactModificationContext,
    ContactPair, EventHandler, Group, InteractionGroups, InteractionTestMode, PhysicsHooks,
    PhysicsWorld, Pose, QueryFilter, Real, RigidBody, RigidBodyBuilder, RigidBodyHandle,
    RigidBodySet, SoftBodySet, SoftBodyTearEvent, Vector,
};
use super::surroundings::SKIN;
use super::walker::{Bump, Walker};
use super::{collider, hull, moved, rapier, rotation, spin, spun, turned, vector, weighed};
use crate::tiles::Tiles;
use crate::{Ground, Hit, Ray, RayHit, Solid};

pub(crate) struct Engine {
    world: PhysicsWorld,
    gravity: Vec3,
    maps: BTreeMap<String, TileMap>,
    members: BTreeMap<String, Member>,
    /// The number of a collider is its place in Rapier; two never share it at the same time.
    names: BTreeMap<u32, String>,
    tiles: AllTiles,
    began_touching: Vec<(String, String)>,
    /// The pieces of what broke last, which come one after another.
    cells: Option<(Cut, Vec<Option<Cell>>)>,
    /// What touched in the game that this one goes on from, until its first step.
    touched_before: Option<BTreeSet<(String, String)>>,
    /// Whether a step longer than nothing was made.
    has_moved: bool,
    calms: bool,
    /// The bodies that are awake, by their place in Rapier.
    awake: Vec<bool>,
    #[cfg(feature = "cores")]
    pools: Option<[std::sync::Arc<rapier3d::rayon::ThreadPool>; 2]>,
}

/// Experiment: what the environment changes.
fn tune(world: &mut PhysicsWorld) {
    use crate::timing::setting;
    let to = &mut world.integration_parameters;
    if let Some(it) = setting("ITERATIONS") { to.num_solver_iterations = it as usize }
    if let Some(it) = setting("RELAX") { to.num_internal_stabilization_iterations = it as usize }
    if let Some(it) = setting("CLUSTER") { to.contact_clustering = it > 0.0 }
    if let Some(it) = setting("RECYCLE") { to.contact_recycling = it > 0.0 }
    if let Some(it) = setting("RDIST") { to.normalized_contact_recycle_distance = it }
    if setting("BIASF").is_some() { to.friction_in_bias_pass = true }
    if let Some(it) = setting("PGS") { to.num_internal_pgs_iterations = it as usize }
    if let Some(it) = setting("HERTZ") { to.contact_softness.natural_frequency = it; to.static_contact_softness.natural_frequency = it * 2.0 }
    if let Some(it) = setting("PUSH") { to.normalized_max_corrective_velocity = it }
    if let Some(it) = setting("WARM") { to.warmstart_coefficient = it }
    super::friction(to);
    if let Some(it) = setting("CCD") { to.max_ccd_substeps = it as usize }
}

/// Threads for a step with little work and for one with much. The answer is the same with any number.
#[cfg(feature = "cores")]
fn pools() -> Option<[std::sync::Arc<rapier3d::rayon::ThreadPool>; 2]> {
    let cores = crate::timing::setting("CORES").map_or(4, |it| it as usize);
    Some([1, cores].map(|it| {
        std::sync::Arc::new(rapier3d::rayon::ThreadPoolBuilder::new().num_threads(it).build().unwrap())
    }))
}

/// Rapier lets nothing go faster, in metres per second.
const MAX_SPEED: Real = 400.0;

/// What Rapier knows of a solid, to notice what the rules change.
struct Member {
    body: RigidBodyHandle,
    collider: ColliderHandle,
    shape: Shape,
    piece: Option<(Cut, u32)>,
    map: Option<String>,
    size: Vec3,
    settings: EntityPhysics,
    /// Before the last step.
    velocity: Vec3,
    /// The velocity that the rules see of a character, which is not the one that climbs a step or
    /// follows a lift.
    walked: Vec3,
    /// What the game was told last.
    told: Place,
    /// Whether it is fixed or asleep, and the game knows where: until something changes it there is
    /// nothing to tell.
    rests: bool,
    /// Where it was when it last went somewhere, and for how long it has not since.
    around: [Place; 2],
    restless: Real,
    stays: Real,
    slow: bool,
}

/// How much faster than usual something at rest may tremble.
const TREMBLING: Real = 10.0;

fn usual_tremble() -> Real {
    rapier::RigidBodyActivation::default_normalized_linear_threshold()
}

/// What the things that touch each other say about going to sleep.
#[derive(Default)]
struct Votes {
    all: usize,
    against: Vec<RigidBodyHandle>,
    moves: bool,
}

/// Where something is and how it moves.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    position: Vec3,
    rotation: Quat,
    velocity: Vec3,
    spin: Vec3,
}

impl Place {
    fn of(solid: &Solid) -> Self {
        Self {
            position: *solid.position,
            rotation: *solid.rotation,
            velocity: *solid.velocity,
            spin: *solid.spin,
        }
    }
}

impl Engine {
    pub(crate) fn new(
        gravity: Vec3,
        maps: BTreeMap<String, TileMap>,
        solids: &mut [Solid],
    ) -> Self {
        let mut world = PhysicsWorld { gravity: vector(gravity), ..PhysicsWorld::default() };
        // In 3D it gives the touches of several boxes of a map to one of them, and [`AllTiles`]
        // has to know which box each one belongs to.
        world.integration_parameters.contact_clustering = false;
        tune(&mut world);
        let mut engine = Self {
            world,
            gravity,
            maps,
            members: BTreeMap::new(),
            names: BTreeMap::new(),
            tiles: AllTiles::default(),
            began_touching: Vec::new(),
            cells: None,
            touched_before: None,
            has_moved: false,
            calms: crate::timing::setting("CALM").is_none_or(|it| it > 0.0),
            awake: Vec::new(),
            #[cfg(feature = "cores")]
            pools: pools(),
        };
        // Moves nothing, but finds what touches, so that the first tick can ask.
        engine.step(0.0, solids);
        if crate::timing::setting("ASLEEP").is_some() {
            for member in engine.members.values() {
                let Some(body) = engine.world.bodies.get_mut(member.body) else { continue };
                if member.settings.motion == Motion::Dynamic && member.velocity == Vec3::ZERO {
                    body.sleep();
                }
            }
        }
        engine
    }

    pub(crate) fn step(&mut self, seconds: f32, solids: &mut [Solid]) {
        if seconds > 0.0 && !self.has_moved {
            if self.loses_any(solids) {
                self.start_again(solids);
            }
            self.has_moved = true;
        }
        let mut watch = crate::timing::Watch::new();
        let mut remade = BTreeSet::new();
        for solid in self.changed(solids) {
            solid.assert_moves();
            if self.members.get(solid.id).is_some_and(|member| !member.is_like(solid)) {
                remade.extend(self.touching(solid.id).into_iter().map(|it| pair(it, solid.id)));
            }
            self.follow(solid);
            if let Some(member) = self.members.get_mut(solid.id) {
                member.velocity = *solid.velocity;
            }
        }
        if self.members.len() > solids.len() {
            self.forget_all_but(solids);
        }
        self.world.integration_parameters.dt = seconds;
        watch.lap(0);
        if seconds > 0.0 {
            let is_character = |it: &&Solid| it.settings.motion == Motion::Character;
            let mut characters: Vec<_> = solids.iter().filter(is_character).collect();
            // One that carries another walks before it, whatever their names.
            let depth = |solid: &Solid| solid.position.dot(self.gravity);
            characters.sort_by(|one, other| depth(other).total_cmp(&depth(one)));
            characters.into_iter().for_each(|solid| self.walk(solid, seconds));
        }
        watch.lap(1);
        let began = Began::default();
        #[cfg(feature = "cores")]
        if let Some([one, many]) = &self.pools {
            let many_from = crate::timing::setting("MANY").unwrap_or(500.0) as usize;
            let is_much = self.world.islands.num_active_bodies() >= many_from;
            self.world.physics_pipeline.set_thread_pool(Some(if is_much { many } else { one }.clone()));
        }
        self.world.step_with_events(&self.tiles, &began);
        watch.lap(2);
        let counters = &self.world.physics_pipeline.counters;
        for (phase, ms) in [
            (5, counters.cd.broad_phase_time.time_ms() + counters.cd.final_broad_phase_time.time_ms()),
            (6, counters.cd.narrow_phase_time.time_ms()),
            (7, counters.stages.island_construction_time.time_ms()
                + counters.stages.island_constraints_collection_time.time_ms()),
            (8, counters.stages.solver_time.time_ms()),
            (9, counters.stages.ccd_time.time_ms()),
        ] {
            crate::timing::add(phase, ms);
        }
        self.assert_finite();
        let mut began = self.named(began);
        if let Some(before) = self.touched_before.take() {
            // Rapier already found these when the game was read, and does not say so again.
            began.extend(self.touching_pairs());
            remade.extend(before);
        }
        // What the rules change is made again; what it touched before did not begin now.
        self.began_touching = began.difference(&remade).cloned().collect();
        watch.lap(3);
        self.report_all(solids, seconds);
        watch.lap(4);
    }

    /// The solids that the rules changed since the last step, or that are new. Both lists are in the
    /// order of the names, so no name has to be searched.
    fn changed<'s, 'a>(&mut self, solids: &'s [Solid<'a>]) -> Vec<&'s Solid<'a>> {
        let mut members = self.members.iter_mut().peekable();
        let is_same = |solid: &&Solid| {
            while members.next_if(|(id, _)| id.as_str() < solid.id).is_some() {}
            let Some((_, member)) = members.next_if(|(id, _)| id.as_str() == solid.id) else {
                return false;
            };
            let is_same = solid.settings.motion != Motion::Character
                && member.told == Place::of(solid)
                && member.is_like(solid);
            member.rests &= is_same;
            if is_same {
                member.velocity = *solid.velocity;
            }
            is_same
        };
        let mut is_same = is_same;
        solids.iter().filter(|solid| !is_same(solid)).collect()
    }

    fn report_all(&mut self, solids: &mut [Solid], seconds: Real) {
        self.awake.clear();
        for handle in self.world.islands.active_bodies() {
            let number = handle.into_raw_parts().0 as usize;
            if self.awake.len() <= number {
                self.awake.resize(number + 1, false);
            }
            self.awake[number] = true;
        }
        let mut votes = BTreeMap::new();
        let mut members = self.members.iter_mut().peekable();
        for solid in solids {
            while members.next_if(|(id, _)| id.as_str() < solid.id).is_some() {}
            let Some((_, member)) = members.next_if(|(id, _)| id.as_str() == solid.id) else {
                continue;
            };
            let is_awake = self.awake.get(member.body.into_raw_parts().0 as usize);
            if member.rests && !is_awake.copied().unwrap_or_default() {
                continue;
            }
            let Some(body) = self.world.bodies.get_mut(member.body) else { continue };
            let rests = body.is_fixed() || body.is_sleeping();
            member.rests = rests;
            report(member, body, solid);
            member.told = Place::of(solid);
            if self.calms && !rests && body.is_dynamic() {
                member.calm_down(body, seconds);
                let (ready, slow, handle) =
                    (body.activation().is_eligible_for_sleep(), member.slow, member.body);
                let island = self.world.islands.persistent_island_of(&self.world.bodies, handle);
                if let Some(island) = island {
                    let votes: &mut Votes = votes.entry(island).or_default();
                    votes.all += 1;
                    if !ready {
                        votes.against.push(handle);
                        votes.moves |= !slow;
                    }
                }
            }
        }
        /// One in how many may still tremble.
        const FEW: usize = 50;
        for votes in votes.into_values() {
            if votes.moves || votes.against.len() * FEW > votes.all {
                continue;
            }
            for handle in votes.against {
                if let Some(body) = self.world.bodies.get_mut(handle) {
                    let activation = body.activation_mut();
                    activation.time_since_can_sleep = activation.time_until_sleep;
                    activation.normalized_linear_threshold = usual_tremble() * TREMBLING;
                }
            }
        }
    }

    fn assert_finite(&self) {
        let broken = self.world.quarantine().bodies();
        let is_broken = |member: &Member| broken.contains(&member.body);
        let names = self.members.iter().filter(|(_, member)| is_broken(member));
        let names: Vec<&str> = names.map(|(id, _)| id.as_str()).collect();
        assert!(
            self.world.quarantine().is_empty(),
            "the physics cannot follow {names:?}: use smaller sizes, densities or speeds"
        );
    }

    pub(crate) fn touching(&self, id: &str) -> Vec<&str> {
        if let Some(before) = &self.touched_before {
            let others = before.iter().filter_map(|(one, two)| {
                if one == id { Some(two.as_str()) } else { (two == id).then_some(one.as_str()) }
            });
            return others.collect();
        }
        let Some(member) = self.members.get(id) else { return Vec::new() };
        let own = member.collider;
        let contacts = self.world.narrow_phase.contact_pairs_with(own);
        let contacts = contacts.filter(|pair| pair.has_any_active_contact());
        let contacts = contacts.map(|pair| (pair.collider1, pair.collider2));
        let overlaps = self.world.narrow_phase.intersection_pairs_with(own);
        let overlaps = overlaps.filter(|(.., overlap)| *overlap).map(|(one, two, _)| (one, two));
        let others = contacts.chain(overlaps).map(|(one, two)| if one == own { two } else { one });
        let names: BTreeSet<&str> = others.filter_map(|other| self.name_of(other)).collect();
        names.into_iter().collect()
    }

    /// How deep `id` is inside another solid, in metres, and in which.
    pub(crate) fn deepest(&self, id: &str) -> Option<(f32, String)> {
        let own = self.members.get(id)?.collider;
        let pairs = self.world.narrow_phase.contact_pairs_with(own);
        let depths = pairs.filter_map(|pair| {
            let other = if pair.collider1 == own { pair.collider2 } else { pair.collider1 };
            let points = pair.manifolds().iter().flat_map(|it| &it.points);
            let depth = points.map(|it| -it.dist).max_by(f32::total_cmp)?;
            Some((depth, self.name_of(other)?.to_string()))
        });
        depths.max_by(|one, other| one.0.total_cmp(&other.0)).filter(|it| it.0 > 0.0)
    }

    pub(crate) fn sleeps(&self, id: &str) -> bool {
        let body = self.members.get(id).and_then(|it| self.world.bodies.get(it.body));
        body.is_some_and(|body| body.is_sleeping())
    }

    pub(crate) fn hit(&self, id: &str) -> Option<Hit> {
        let member = self.members.get(id)?;
        let body = self.world.bodies.get(member.body)?;
        // Rapier still has the last push of what sleeps, but nothing hits it now.
        if body.is_dynamic() && body.is_sleeping() {
            return None;
        }
        let own = member.collider;
        let hits = self.world.narrow_phase.contact_pairs_with(own);
        let hits = hits.filter_map(|pair| self.hit_of(pair, own, member.velocity));
        let mut hit = hits.max_by(|a, b| a.push.length().total_cmp(&b.push.length()))?;
        if body.is_dynamic() {
            // What rests is held up by a push in every step.
            let weight = self.world.gravity.length() * self.world.integration_parameters.dt;
            hit.strength = (hit.strength - weight).max(0.0);
        }
        Some(hit)
    }

    /// What `pair` did to one of its two solids.
    fn hit_of(&self, pair: &ContactPair, own: ColliderHandle, velocity: Vec3) -> Option<Hit> {
        let is_first = pair.collider1 == own;
        let other = if is_first { pair.collider2 } else { pair.collider1 };
        let by = self.name_of(other)?;
        let speed = velocity.distance(self.members.get(by)?.velocity);
        let (own, other) = (self.world.colliders.get(own)?, self.world.colliders.get(other)?);
        let contacts = pair.manifolds().iter().flat_map(|manifold| &manifold.points);
        let zero = Vec3::ZERO;
        let (mut sum, mut whole) = (zero, 0.0);
        for contact in contacts {
            let point = if is_first { contact.local_p1 } else { contact.local_p2 };
            sum += moved(zero, point) * contact.data.impulse;
            whole += contact.data.impulse;
        }
        if whole <= 0.0 {
            return None;
        }
        // The impulse pushes the second one.
        let impulse = moved(zero, pair.total_impulse()) * if is_first { -1.0 } else { 1.0 };
        let is_held = |it: &Collider| {
            let body = it.parent().and_then(|body| self.world.bodies.get(body));
            !body.is_some_and(RigidBody::is_dynamic)
        };
        // What nothing moves gives back the whole hit, and two free solids would share it.
        let shared = if is_held(own) { other.mass() } else { 0.0 };
        let push = impulse / (own.mass() + shared);
        let point = own.position().transform_point(vector(sum / whole));
        let (by, point, strength) = (by.to_string(), moved(zero, point), push.length());
        Some(Hit { by, point, push, strength, speed })
    }

    pub(crate) fn began_touching(&self) -> &[(String, String)] {
        &self.began_touching
    }

    pub(crate) fn touching_pairs(&self) -> BTreeSet<(String, String)> {
        let touched = self
            .members
            .keys()
            .flat_map(|id| self.touching(id).into_iter().map(move |other| pair(id, other)));
        touched.collect()
    }

    pub(crate) fn go_on_from(
        &mut self,
        began_touching: Vec<(String, String)>,
        touching: BTreeSet<(String, String)>,
    ) {
        self.began_touching = began_touching;
        self.touched_before = Some(touching);
    }

    pub(crate) fn cast_ray(&self, ray: &Ray, ignored: &dyn Fn(&str) -> bool) -> Option<RayHit> {
        let longest_side = ray.direction.abs().max_element();
        let direction = vector(ray.direction / longest_side).try_normalize()?;
        if !ray.from.is_finite() || ray.length.is_nan() {
            return None;
        }
        let wanted = |handle: ColliderHandle, _: &Collider| {
            self.name_of(handle).is_some_and(|name| !ignored(name))
        };
        let world = &self.world;
        let query = world.broad_phase.as_query_pipeline(
            world.narrow_phase.query_dispatcher(),
            &world.bodies,
            &world.colliders,
            QueryFilter::new().exclude_sensors().predicate(&wanted),
        );
        let line = rapier::Ray::new(vector(ray.from), direction);
        let (handle, hit) =
            query.cast_ray_and_get_normal(&line, ray.length.min(Real::MAX), true)?;
        Some(RayHit {
            entity: self.name_of(handle)?.to_string(),
            distance: hit.time_of_impact,
            normal: if hit.time_of_impact > 0.0 {
                moved(Vec3::ZERO, hit.normal)
            } else {
                Vec3::ZERO
            },
        })
    }

    /// Decides where a character goes in this step, and pushes what is in its way.
    fn walk(&mut self, solid: &Solid, seconds: Real) {
        let Some(member) = self.members.get(solid.id) else { return };
        let (body, own) = (member.body, member.collider);
        let Some(walker) = self.walker(own, solid.settings) else { return };
        // In 2D nothing moves along z.
        let velocity = moved(Vec3::ZERO, vector(*solid.velocity));
        let from = *solid.position;
        let walked = walker.walk(
            from,
            velocity.clamp_length_max(MAX_SPEED),
            self.gravity * seconds,
            seconds,
        );
        if let Some(body) = self.world.bodies.get_mut(body) {
            body.set_linvel(vector((walked.to - from) / seconds), true);
        }
        if let Some(member) = self.members.get_mut(solid.id) {
            member.walked = walked.velocity;
        }
        for bump in walked.bumps {
            self.push(body, &bump, seconds);
        }
    }

    /// A character pushes with its own weight on Earth, whatever the gravity of the level.
    fn push(&mut self, pusher: RigidBodyHandle, bump: &Bump, seconds: Real) {
        const STRENGTH: Real = 9.81;
        let strength = self.world.bodies.get(pusher).map_or(0.0, |body| body.mass()) * STRENGTH;
        let Some(other) = self.world.colliders.get(bump.collider).and_then(Collider::parent) else {
            return;
        };
        let Some(other) = self.world.bodies.get_mut(other).filter(|it| it.is_dynamic()) else {
            return;
        };
        let speed = moved(Vec3::ZERO, other.linvel());
        let missing = (bump.velocity - speed).dot(bump.direction);
        let impulse = (missing * other.mass()).min(strength * seconds);
        if impulse > 0.0 {
            other.apply_impulse(vector(bump.direction * impulse), true);
        }
    }

    fn walker(&self, own: ColliderHandle, settings: &EntityPhysics) -> Option<Walker<'_>> {
        let world = &self.world;
        let query = world.broad_phase.as_query_pipeline(
            world.narrow_phase.query_dispatcher(),
            &world.bodies,
            &world.colliders,
            QueryFilter::new().exclude_sensors().exclude_collider(own),
        );
        let climbs = settings.character.clone().unwrap_or_default();
        Some(Walker::new(query, world.colliders.get(own)?, self.gravity, &climbs))
    }

    pub(crate) fn ground_under(&self, id: &str) -> Option<Ground> {
        let member = self.members.get(id)?;
        let place = moved(Vec3::ZERO, self.world.bodies.get(member.body)?.translation());
        let surface = self.walker(member.collider, &member.settings)?.ground(place)?;
        Some(Ground { entity: self.name_of(surface.collider)?.to_string(), normal: surface.normal })
    }

    fn name_of(&self, collider: ColliderHandle) -> Option<&str> {
        self.names.get(&collider.into_raw_parts().0).map(String::as_str)
    }

    fn named(&self, began: Began) -> BTreeSet<(String, String)> {
        let pairs = began.0.into_inner().unwrap_or_else(PoisonError::into_inner);
        let pairs = pairs
            .into_iter()
            .filter_map(|(one, two)| Some(pair(self.name_of(one)?, self.name_of(two)?)));
        pairs.collect()
    }

    /// Whether something that is here is not in `solids`, or has to be made again.
    fn loses_any(&self, solids: &[Solid]) -> bool {
        let stays = |solid: &&Solid| self.members.get(solid.id).is_some_and(|it| it.is_like(solid));
        solids.iter().filter(stays).count() < self.members.len()
    }

    /// Rapier 0.36.1 stops the program when something was removed before its first step that moves
    /// things: it numbers its islands again and goes on with the old numbers.
    fn start_again(&mut self, solids: &mut [Solid]) {
        solids.iter().for_each(Solid::assert_moves);
        let touching = self.touching_pairs();
        *self = Self::new(self.gravity, std::mem::take(&mut self.maps), solids);
        self.go_on_from(Vec::new(), touching);
    }

    fn forget_all_but(&mut self, solids: &[Solid]) {
        let present: BTreeSet<&str> = solids.iter().map(|solid| solid.id).collect();
        let gone = self.members.keys().filter(|id| !present.contains(id.as_str()));
        for id in gone.cloned().collect::<Vec<_>>() {
            self.forget(&id);
        }
    }

    fn forget(&mut self, id: &str) {
        if let Some(member) = self.members.remove(id) {
            let (number, _) = member.collider.into_raw_parts();
            self.names.remove(&number);
            self.tiles.0.remove(&number);
            self.world.remove_body(member.body);
        }
    }

    /// Copies what the rules changed since the last step. Setting a value wakes a solid up, so
    /// equal values are left alone.
    fn follow(&mut self, solid: &Solid) {
        match self.members.get(solid.id) {
            Some(member) if member.is_like(solid) => {
                let Some(body) = self.world.bodies.get_mut(member.body) else { return };
                let stays = moved(*solid.position, body.translation()) == *solid.position
                    && turned(*body.rotation()) == *solid.rotation;
                if !stays {
                    body.set_position(pose_of(solid), true);
                }
                if body.linvel() != vector(*solid.velocity) {
                    body.set_linvel(vector(*solid.velocity), true);
                }
                if body.angvel() != spin(*solid.spin) {
                    body.set_angvel(spin(*solid.spin), true);
                }
            }
            _ => {
                self.forget(solid.id);
                self.add(solid);
            }
        }
    }

    fn add(&mut self, solid: &Solid) {
        let map = solid.map.and_then(|name| self.maps.get(name));
        solid.assert_collides(map);
        let settings = solid.settings;
        let body = match settings.motion {
            Motion::Fixed => RigidBodyBuilder::fixed(),
            Motion::Kinematic | Motion::Character => RigidBodyBuilder::kinematic_velocity_based(),
            Motion::Dynamic => RigidBodyBuilder::dynamic(),
        };
        let body = body
            .pose(pose_of(solid))
            .linvel(vector(*solid.velocity))
            .angvel(spin(*solid.spin))
            // A ball sweeps nothing new when it turns, so a wheel may turn as fast as it likes.
            .allow_fast_rotation(solid.shape == Shape::Ball)
            .ccd_enabled(settings.fast)
            .soft_ccd_prediction(look_ahead(settings));
        let body = if settings.turns { body } else { body.lock_rotations() };
        let tiles = map.map(|map| Tiles::new(map, solid.size));
        let collider = match &tiles {
            Some(tiles) => tiles_collider(tiles, solid.size),
            None => collider(solid.shape, solid.size),
        };
        let collider = collider.density(settings.density);
        let piece = solid.piece.and_then(|it| piece_collider(self.cell_of(it)?, settings.density));
        let collider = piece.unwrap_or(collider);
        let is_character = settings.motion == Motion::Character;
        let collider = collider
            // It touches what it leaves a gap with.
            .contact_skin(if is_character { SKIN * 0.7 } else { 0.0 })
            .sensor(settings.sensor)
            .friction(settings.friction)
            .restitution(settings.bounce)
            .restitution_combine_rule(CoefficientCombineRule::Max)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            // Without this a kinematic player would never notice a fixed coin.
            .active_collision_types(
                ActiveCollisionTypes::all().difference(ActiveCollisionTypes::FIXED_FIXED),
            );
        let (body, collider) = self.world.insert(body, collider);
        let (number, _) = collider.into_raw_parts();
        self.names.insert(number, solid.id.to_string());
        if let Some(tiles) = tiles {
            self.tiles.0.insert(number, tiles);
        }
        let member = Member {
            body,
            collider,
            shape: solid.shape,
            piece: solid.piece.map(name_of_piece),
            map: solid.map.map(str::to_string),
            size: solid.size,
            settings: settings.clone(),
            velocity: *solid.velocity,
            walked: *solid.velocity,
            told: Place::of(solid),
            rests: false,
            around: [Place::of(solid); 2],
            restless: 0.0,
            stays: 0.0,
            slow: false,
        };
        self.members.insert(solid.id.to_string(), member);
    }

    fn cell_of(&mut self, piece: &Piece) -> Option<&Cell> {
        if self.cells.as_ref().is_none_or(|(cut, _)| *cut != piece.cut) {
            self.cells = Some((piece.cut, piece.cut.cells()));
        }
        let (_, cells) = self.cells.as_ref()?;
        cells.get(piece.number as usize)?.as_ref()
    }
}

fn report(member: &Member, body: &RigidBody, solid: &mut Solid) {
    *solid.position = moved(*solid.position, body.translation());
    *solid.rotation = turned(*body.rotation());
    let is_fixed = solid.settings.motion == Motion::Fixed;
    let velocity = match solid.settings.motion {
        Motion::Fixed => Vector::ZERO,
        Motion::Character => vector(member.walked),
        _ => body.linvel(),
    };
    *solid.velocity = moved(*solid.velocity, velocity);
    *solid.spin = if is_fixed { Vec3::ZERO } else { spun(body.angvel()) };
}

/// Every tile in one collider.
fn tiles_collider(tiles: &Tiles, size: Vec3) -> ColliderBuilder {
    /// No map stops another one, and comparing all their tiles is slow.
    const MAPS: Group = Group::GROUP_2;
    let boxes = tiles.boxes().map(|(centre, size)| {
        let place = Pose::from_parts(vector(centre), rotation(Quat::IDENTITY));
        (place, collider(Shape::Box, size).shape)
    });
    let boxes: Vec<_> = boxes.collect();
    if boxes.is_empty() {
        return collider(Shape::Box, size).enabled(false);
    }
    ColliderBuilder::compound(boxes)
        .collision_groups(InteractionGroups::new(MAPS, !MAPS, InteractionTestMode::And))
        .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS)
}

/// The tiles of every solid that has a map, by the number of its collider.
#[derive(Default)]
struct AllTiles(BTreeMap<u32, Tiles>);

impl PhysicsHooks for AllTiles {
    /// Forgets the contacts that [`Tiles::hides`] says are false.
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        let tiles_of = |collider: ColliderHandle| self.0.get(&collider.into_raw_parts().0);
        let (one, two) = (tiles_of(context.collider1), tiles_of(context.collider2));
        let is_first = one.is_some();
        let handle = if is_first { context.collider1 } else { context.collider2 };
        let Some(place) = context.colliders.get(handle).map(|map| *map.position()) else { return };
        let (Some(tiles), Some(contacts)) = (one.or(two), context.rigid_mut()) else { return };
        let (block, normal) = if is_first {
            (contacts.manifold.subshape1, contacts.manifold.local_n1)
        } else {
            (contacts.manifold.subshape2, contacts.manifold.local_n2)
        };
        let normal = moved(Vec3::ZERO, normal);
        contacts.solver_contacts.retain(|contact| {
            let point = if is_first { contact.anchor1 } else { contact.anchor2 };
            let point = moved(Vec3::ZERO, place.inverse_transform_point(point));
            !tiles.hides(block as usize, point, normal)
        });
    }
}

/// How far ahead a solid looks for what it will hit, in metres; Rapier never looks further than it
/// moves in a step. Its other way to stop fast solids misses some 3D boxes when used alone.
fn look_ahead(settings: &EntityPhysics) -> Real {
    if settings.fast { MAX_SPEED } else { 0.0 }
}

impl Member {
    /// Lets something sleep that trembles in its place. Rapier only looks at how far it goes in one
    /// step, and one thing that trembles keeps awake everything that touches it, however far.
    fn calm_down(&mut self, body: &mut RigidBody, seconds: Real) {
        /// How often it remembers where it is, in seconds, and how far its farthest point may go from
        /// the oldest of two places: at most as fast as what Rapier takes as rest in one step.
        const OFTEN: Real = 0.5;
        const FAR: Real = 0.05;
        /// How long it has to tremble before the others may decide for it. What just began to move
        /// has not gone far yet.
        const GRACE: Real = 1.0;
        let reach = self.size.length() / 2.0;
        let is_ready = body.activation().is_eligible_for_sleep();
        self.restless = if is_ready { self.restless - seconds / 4.0 } else { self.restless + seconds };
        self.restless = self.restless.clamp(0.0, GRACE * 2.0);
        // Twice the sine of half the angle: about the angle, and the same on every system.
        let turn = self.told.rotation * self.around[0].rotation.conjugate();
        let turned = 2.0 * turn.xyz().length() * reach;
        let stays = self.told.position.distance(self.around[0].position) + turned <= FAR;
        self.stays += seconds;
        if self.stays >= OFTEN {
            self.around = [self.around[1], self.told];
            self.stays = 0.0;
        }
        self.slow = stays && self.restless >= GRACE;
        let usual = usual_tremble();
        body.activation_mut().normalized_linear_threshold =
            if self.slow { usual * TREMBLING } else { usual };
    }

    fn is_like(&self, solid: &Solid) -> bool {
        self.shape == solid.shape
            && self.piece == solid.piece.map(name_of_piece)
            && self.map.as_deref() == solid.map
            && self.size == solid.size
            && self.settings == *solid.settings
    }
}

/// The shape of a piece, measured from its centre. Nothing when Rapier cannot follow it, such as a
/// sheet thousands of times wider than thick.
fn piece_collider(cell: &Cell, density: f32) -> Option<ColliderBuilder> {
    /// Rapier pushes apart what touches exactly, as the pieces do before they move.
    const LOOSE: f32 = 0.999;
    let middle = cell.middle()?;
    let place = |points: &[Vec3]| -> Vec<Vector> {
        points.iter().map(|it| vector((it - middle) * LOOSE)).collect()
    };
    let places = place(&cell.points());
    let first = places.first()?;
    if places.iter().all(|it| it == first) {
        return None;
    }
    Some(weighed(hull(cell, place)?, cell, middle, density))
}

/// What decides the shape of a piece.
fn name_of_piece(piece: &Piece) -> (Cut, u32) {
    (piece.cut, piece.number)
}

/// Both names in alphabetical order.
fn pair(one: &str, two: &str) -> (String, String) {
    (one.min(two).to_string(), one.max(two).to_string())
}

fn pose_of(solid: &Solid) -> Pose {
    Pose::from_parts(vector(*solid.position), rotation(*solid.rotation))
}

/// Pairs that begin to touch during a step, also those that stop before it ends.
#[derive(Default)]
struct Began(Mutex<Vec<(ColliderHandle, ColliderHandle)>>);

impl EventHandler for Began {
    fn handle_collision_event(
        &self,
        _: &RigidBodySet,
        _: &ColliderSet,
        event: CollisionEvent,
        _: Option<&ContactPair>,
    ) {
        if event.started() {
            let mut pairs = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            pairs.push((event.collider1(), event.collider2()));
        }
    }

    fn handle_contact_force_event(
        &self,
        _: Real,
        _: &RigidBodySet,
        _: &ColliderSet,
        _: &ContactPair,
        _: Real,
    ) {
    }

    fn handle_soft_body_tear_event(&self, _: &SoftBodySet, _: &SoftBodyTearEvent) {}
}
