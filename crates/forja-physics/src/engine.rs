//! What 2D and 3D share. `super` is `flat` or `full`: it says which Rapier this is and how its
//! numbers become the game's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use forja_pieces::{Cell, Cut, Piece};
use forja_schema::{EntityPhysics, Heights, Motion, Shape, TileMap};
use glam::{Quat, Vec3};

use super::calm::{Ballot, Calm};
use super::paths::Search;
use super::rapier::{
    ActiveCollisionTypes, ActiveEvents, ActiveHooks, CoefficientCombineRule, Collider,
    ColliderBuilder, ColliderHandle, ColliderSet, CollisionEvent, CollisionPipeline,
    ContactModificationContext, ContactPair, EventHandler, Group, InteractionGroups,
    InteractionTestMode, PairFilterContext, PhysicsHooks, PhysicsPipeline, PhysicsWorld, Pose,
    QueryFilter, QueryPipeline, Real, RigidBody, RigidBodyBuilder, RigidBodyHandle, RigidBodySet,
    SharedShape, SoftBodySet, SoftBodyTearEvent, SolverFlags, Vector,
};
use super::surroundings::SKIN;
use super::walker::{Bump, Walker};
use super::{
    collider, hull, land_collider, moved, rapier, rotation, slab, spin, spun, turned, vector,
    weighed, width,
};
use crate::in_order::InOrder;
use crate::solid::Place;
use crate::tiles::{Kind, Tiles, Visitor, looks_up};
use crate::{Ground, Hit, Path, Ray, RayHit, Solid, Trip};

pub(crate) struct Engine {
    world: PhysicsWorld,
    gravity: Vec3,
    maps: Arc<BTreeMap<String, TileMap>>,
    members: BTreeMap<String, Member>,
    /// The number of a collider is its place in Rapier; two never share it at the same time.
    names: BTreeMap<u32, String>,
    tiles: AllTiles,
    began_touching: Vec<(String, String)>,
    /// The pieces of what broke last, which come one after another.
    cells: Option<(Cut, Arc<[Option<Cell>]>)>,
    /// What touched in the game that this one goes on from, until its first step.
    touched_before: Option<BTreeSet<(String, String)>>,
    /// Whether a step longer than nothing was made.
    has_moved: bool,
    /// Which bodies were awake after the last step, by their place in Rapier.
    awake: Vec<bool>,
    /// Bodies that move from which several threads share the work, which has the same bits with any number
    /// of them. To wake them for fewer takes longer than what they save.
    #[cfg(not(target_arch = "wasm32"))]
    many: usize,
}

/// Rapier lets nothing go faster, in metres per second.
const MAX_SPEED: Real = 400.0;

/// What Rapier knows of a solid, to notice what the rules change.
#[derive(Clone)]
struct Member {
    body: RigidBodyHandle,
    /// The only one, or the first of a map.
    collider: ColliderHandle,
    /// The rest of a large map or one with platforms: in the same order as its parts, those of
    /// each kind.
    more: Vec<ColliderHandle>,
    shape: Shape,
    piece: Option<(Cut, u32)>,
    map: Option<String>,
    land: Option<Arc<Heights>>,
    size: Vec3,
    settings: EntityPhysics,
    /// Before the last step.
    velocity: Vec3,
    /// The velocity that the rules see of a character, which is not the one that climbs a step or
    /// follows a lift.
    walked: Vec3,
    /// What the game was told last.
    told: Place,
    /// Whether it was fixed or asleep when the game was told, and the rules did not change it since.
    rests: bool,
    calm: Calm,
}

/// The copy goes on exactly as the original.
impl Clone for Engine {
    fn clone(&self) -> Self {
        Self {
            world: PhysicsWorld {
                gravity: self.world.gravity,
                integration_parameters: self.world.integration_parameters,
                // Only the room to work in of a step: Rapier cannot copy them and fills them again.
                physics_pipeline: PhysicsPipeline::default(),
                collision_pipeline: CollisionPipeline::default(),
                islands: self.world.islands.clone(),
                broad_phase: self.world.broad_phase.clone(),
                narrow_phase: self.world.narrow_phase.clone(),
                bodies: self.world.bodies.clone(),
                colliders: self.world.colliders.clone(),
                impulse_joints: self.world.impulse_joints.clone(),
                multibody_joints: self.world.multibody_joints.clone(),
                soft_bodies: self.world.soft_bodies.clone(),
                ccd_solver: self.world.ccd_solver.clone(),
            },
            gravity: self.gravity,
            maps: Arc::clone(&self.maps),
            members: self.members.clone(),
            names: self.names.clone(),
            tiles: self.tiles.clone(),
            began_touching: self.began_touching.clone(),
            cells: self.cells.clone(),
            touched_before: self.touched_before.clone(),
            has_moved: self.has_moved,
            awake: self.awake.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            many: self.many,
        }
    }
}

impl Engine {
    pub(crate) fn new(
        gravity: Vec3,
        maps: Arc<BTreeMap<String, TileMap>>,
        solids: &mut [Solid],
    ) -> Self {
        let mut world = PhysicsWorld { gravity: vector(gravity), ..PhysicsWorld::default() };
        // In 3D it gives the touches of several boxes of a map to one of them, and [`AllTiles`]
        // has to know which box each one belongs to.
        world.integration_parameters.contact_clustering = false;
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
            awake: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            many: super::MANY,
        };
        // Moves nothing, but finds what touches, so that the first tick can ask.
        engine.step(0.0, solids);
        engine
    }

    pub(crate) fn step(&mut self, seconds: f32, solids: &mut [Solid]) {
        if seconds > 0.0 && !self.has_moved {
            if self.loses_any(solids) {
                self.start_again(solids);
            }
            self.has_moved = true;
        }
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
        if seconds > 0.0 {
            let is_character = |it: &&Solid| it.settings.motion == Motion::Character;
            let mut characters: Vec<_> = solids.iter().filter(is_character).collect();
            // One that carries another walks before it, whatever their names.
            let depth = |solid: &Solid| solid.position.dot(self.gravity);
            characters.sort_by(|one, other| depth(other).total_cmp(&depth(one)));
            characters.into_iter().for_each(|solid| self.walk(solid, seconds));
        }
        // Going from a part of a map to another one is not to begin to touch it.
        for (id, _) in self.members.iter().filter(|(_, member)| !member.more.is_empty()) {
            remade.extend(self.touching(id).into_iter().map(|it| pair(it, id)));
        }
        self.tiles.seconds = seconds;
        let began = Began::default();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let moving = self.awake.iter().filter(|is_awake| **is_awake).count();
            self.world.set_thread_pool(forja_work::crew(moving >= self.many));
        }
        self.world.step_with_events(&self.tiles, &began);
        self.assert_finite();
        let mut began = self.named(began);
        if let Some(before) = self.touched_before.take() {
            // Rapier already found these when the game was read, and does not say so again.
            began.extend(self.touching_pairs());
            remade.extend(before);
        }
        // What the rules change is made again; what it touched before did not begin now.
        self.began_touching = began.difference(&remade).cloned().collect();
        self.report(solids);
    }

    /// The solids that are new or that the rules may have changed since the last step. The others
    /// are as Rapier has them.
    fn changed<'s, 'a>(&mut self, solids: &'s [Solid<'a>]) -> Vec<&'s Solid<'a>> {
        let mut changed = Vec::new();
        let mut members = InOrder::of(&mut self.members);
        for solid in solids {
            let Some(member) = members.find(solid.id) else {
                changed.push(solid);
                continue;
            };
            // The game sees another velocity of a character than Rapier, and the rules may have
            // changed some tile of a map.
            let is_same = solid.settings.motion != Motion::Character
                && solid.map.is_none()
                && member.told == Place::of(solid)
                && member.is_like(solid);
            if is_same {
                member.velocity = *solid.velocity;
            } else {
                member.rests = false;
                changed.push(solid);
            }
        }
        changed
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
        let others = member.colliders().flat_map(|own| {
            let contacts = self.world.narrow_phase.contact_pairs_with(own);
            let contacts = contacts.filter(|pair| pair.has_any_active_contact());
            let contacts = contacts.map(|pair| (pair.collider1, pair.collider2));
            let overlaps = self.world.narrow_phase.intersection_pairs_with(own);
            let overlaps = overlaps.filter(|(.., overlap)| *overlap);
            let pairs = contacts.chain(overlaps.map(|(one, two, _)| (one, two)));
            pairs.map(move |(one, two)| if one == own { two } else { one })
        });
        let names: BTreeSet<&str> = others.filter_map(|other| self.name_of(other)).collect();
        names.into_iter().collect()
    }

    pub(crate) fn hit(&self, id: &str) -> Option<Hit> {
        let member = self.members.get(id)?;
        let body = self.world.bodies.get(member.body)?;
        // Rapier still has the last push of what sleeps, but nothing hits it now.
        if body.is_dynamic() && body.is_sleeping() {
            return None;
        }
        let hits = member.colliders().flat_map(|own| {
            let pairs = self.world.narrow_phase.contact_pairs_with(own);
            pairs.filter_map(move |pair| self.hit_of(pair, own, member.velocity))
        });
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

    /// The solid that `id` is deepest inside of, and how deep, in metres.
    pub(crate) fn overlap(&self, id: &str) -> Option<(Real, &str)> {
        let own = self.members.get(id)?.colliders();
        let pairs = own.flat_map(|own| {
            let pairs = self.world.narrow_phase.contact_pairs_with(own);
            pairs.map(move |it| (it, if it.collider1 == own { it.collider2 } else { it.collider1 }))
        });
        let depths = pairs.filter_map(|(pair, other)| {
            // One without these was ignored, such as the side of a tile that another one covers.
            let sides = pair.manifolds().iter().filter(|it| !it.data.solver_contacts.is_empty());
            let points = sides.flat_map(|side| &side.points);
            let depth = points.map(|point| -point.dist).max_by(Real::total_cmp)?;
            Some((depth, self.name_of(other)?))
        });
        depths.filter(|(depth, _)| *depth > 0.0).max_by(|one, other| one.0.total_cmp(&other.0))
    }

    pub(crate) fn gravity(&self) -> Vec3 {
        self.gravity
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
        let wanted = |handle: ColliderHandle, collider: &Collider| {
            self.name_of(handle).is_some_and(|name| !ignored(name))
                // A platform only stops what comes from above.
                && (!self.tiles.is_platform(handle) || direction.dot(up_of(collider)) < 0.0)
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
        self.walker_among(own, settings, QueryFilter::new())
    }

    fn walker_among<'a>(
        &'a self,
        own: ColliderHandle,
        settings: &EntityPhysics,
        others: QueryFilter<'a>,
    ) -> Option<Walker<'a>> {
        let world = &self.world;
        let query = world.broad_phase.as_query_pipeline(
            world.narrow_phase.query_dispatcher(),
            &world.bodies,
            &world.colliders,
            others.exclude_sensors().exclude_collider(own).groups(groups_of(settings)),
        );
        let climbs = settings.character.clone().unwrap_or_default();
        Some(Walker::new((query, &self.tiles), world.colliders.get(own)?, self.gravity, &climbs))
    }

    pub(crate) fn ground_under(&self, id: &str) -> Option<Ground> {
        let member = self.members.get(id)?;
        let place = moved(Vec3::ZERO, self.world.bodies.get(member.body)?.translation());
        let surface = self.walker(member.collider, &member.settings)?.ground(place)?;
        Some(Ground { entity: self.name_of(surface.collider)?.to_string(), normal: surface.normal })
    }

    /// Among what is `fixed` or `kinematic`: the rest will not be there when it arrives.
    pub(crate) fn find_path(
        &self,
        (id, from): (&str, Vec3),
        trip: Trip,
        ignored: &dyn Fn(&str) -> bool,
    ) -> Option<Path> {
        let is_character = |member: &&Member| member.settings.motion == Motion::Character;
        let member = self.members.get(id).filter(is_character)?;
        let leaves =
            |name: &str| ignored(name) || self.members.get(name).as_ref().is_some_and(is_character);
        let gone = self.names.iter().filter(|(_, name)| leaves(name));
        let gone: BTreeSet<u32> = gone.map(|(number, _)| *number).collect();
        let stays =
            |handle: ColliderHandle, _: &Collider| !gone.contains(&handle.into_raw_parts().0);
        let others = QueryFilter::exclude_dynamic().predicate(&stays);
        let walker = self.walker_among(member.collider, &member.settings, others)?;
        // In 2D everything is as deep as the character.
        let body = self.world.bodies.get(member.body)?;
        let from = moved(from, body.translation());
        let trip = Trip { to: moved(from, vector(trip.to)), ..trip }.sane()?;
        let up = walker.up().map(|up| turned(*body.rotation()).inverse() * up);
        Some(Search::new(&walker, from, width(member.size, up), trip)?.find())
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
            for collider in member.colliders() {
                let (number, _) = collider.into_raw_parts();
                self.names.remove(&number);
                self.tiles.parts.remove(&number);
                self.tiles.maps.remove(&number);
            }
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
                if let Some(map) = solid.map {
                    self.follow_tiles(solid, map);
                }
            }
            _ => {
                self.forget(solid.id);
                self.add(solid);
            }
        }
    }

    /// Makes again the parts of a map in which the rules changed some tile.
    fn follow_tiles(&mut self, solid: &Solid, name: &str) {
        let Some(member) = self.members.get_mut(solid.id) else { return };
        let (first, _) = member.collider.into_raw_parts();
        let Some(tiles) = self.tiles.maps.get_mut(&first) else { return };
        let changed = tiles.follow(name, solid.tiles);
        if changed.is_empty() {
            return;
        }
        let handles: Vec<_> = member.colliders().collect();
        for new in kinds_of(tiles).skip(handles.len()) {
            let collider = finished(tiles_collider(tiles, new, solid), solid.settings);
            let handle = self.world.insert_collider(collider, Some(member.body));
            member.more.push(handle);
            let (number, _) = handle.into_raw_parts();
            self.names.insert(number, solid.id.to_string());
            let (part, kind) = new;
            self.tiles.parts.insert(number, PartOf { first, part, kind });
        }
        for ((part, kind), handle) in kinds_of(tiles).zip(handles) {
            if !changed.has(part, kind) {
                continue;
            }
            // What rested on a tile sleeps, and would stay in the air.
            let pairs = self.world.narrow_phase.contact_pairs_with(handle);
            let near: Vec<_> = pairs.flat_map(|it| [it.collider1, it.collider2]).collect();
            let near = near.into_iter().filter_map(|it| self.world.colliders.get(it)?.parent());
            for body in near.filter(|it| *it != member.body).collect::<Vec<_>>() {
                self.world.wake_up(body, true);
            }
            if let Some(collider) = self.world.colliders.get_mut(handle) {
                let shape = shape_of(tiles, part, kind);
                collider.set_enabled(shape.is_some());
                shape.into_iter().for_each(|shape| collider.set_shape(shape));
            }
        }
    }

    fn add(&mut self, solid: &Solid) {
        let map = solid.map.and_then(|name| self.maps.get(name));
        let map = map.map(|it| solid.tiles.seen(it)).as_deref().cloned();
        let map = map.as_ref();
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
            .soft_ccd_prediction(look_ahead(settings, self.has_platforms()));
        let body = if settings.turns { body } else { body.lock_rotations() };
        let tiles =
            solid.map.zip(map).map(|(name, map)| Tiles::new(name, map, solid.size, solid.tiles));
        let mut parts = tiles.iter().flat_map(|tiles| {
            kinds_of(tiles).map(|(part, kind)| tiles_collider(tiles, (part, kind), solid))
        });
        let collider = parts.next().unwrap_or_else(|| {
            let whole = collider(solid.shape, solid.size).density(settings.density);
            whole.collision_groups(groups_of(settings))
        });
        let piece = solid.piece.and_then(|it| piece_collider(self.cell_of(it)?, settings.density));
        let piece = piece.map(|it| it.collision_groups(groups_of(settings)));
        let land = solid.land.map(|it| land_collider(it, solid.size));
        let land = land.map(|it| it.collision_groups(groups_of(settings)));
        let collider = land.or(piece).unwrap_or(collider);
        let piece_or_whole = collider;
        let finish = |collider| finished(collider, settings);
        let more: Vec<_> = parts.map(finish).collect();
        let (body, collider) = self.world.insert(body, finish(piece_or_whole));
        let more: Vec<_> =
            more.into_iter().map(|it| self.world.insert_collider(it, Some(body))).collect();
        let (first, _) = collider.into_raw_parts();
        let handles = || std::iter::once(collider).chain(more.iter().copied());
        for handle in handles() {
            self.names.insert(handle.into_raw_parts().0, solid.id.to_string());
        }
        if let Some(tiles) = tiles {
            for ((part, kind), handle) in kinds_of(&tiles).zip(handles()) {
                self.tiles.parts.insert(handle.into_raw_parts().0, PartOf { first, part, kind });
            }
            self.tiles.maps.insert(first, tiles);
        }
        let member = Member {
            body,
            collider,
            more,
            shape: solid.shape,
            piece: solid.piece.map(name_of_piece),
            map: solid.map.map(str::to_string),
            land: solid.land.cloned(),
            size: solid.size,
            settings: settings.clone(),
            velocity: *solid.velocity,
            walked: *solid.velocity,
            told: Place::of(solid),
            rests: false,
            calm: Calm::at(*solid.position, *solid.rotation),
        };
        self.members.insert(solid.id.to_string(), member);
    }

    fn has_platforms(&self) -> bool {
        self.maps.values().any(|map| !map.platforms.is_empty())
    }

    fn cell_of(&mut self, piece: &Piece) -> Option<&Cell> {
        if self.cells.as_ref().is_none_or(|(cut, _)| *cut != piece.cut) {
            self.cells = Some((piece.cut, piece.cut.shared_cells()));
        }
        let (_, cells) = self.cells.as_ref()?;
        cells.get(piece.number as usize)?.as_ref()
    }

    /// Tells the game where everything is now, except what rests where it was.
    fn report(&mut self, solids: &mut [Solid]) {
        self.awake.clear();
        for body in self.world.islands.active_bodies() {
            let number = place_of(body);
            if self.awake.len() <= number {
                self.awake.resize(number.saturating_add(1), false);
            }
            if let Some(is_awake) = self.awake.get_mut(number) {
                *is_awake = true;
            }
        }
        let mut ballot = Ballot::default();
        let lands: Vec<_> = self.members.values().filter_map(Hills::of).collect();
        let mut members = InOrder::of(&mut self.members);
        for solid in solids {
            let Some(member) = members.find(solid.id) else { continue };
            let is_awake = self.awake.get(place_of(member.body)).copied().unwrap_or_default();
            if member.rests && !is_awake {
                continue;
            }
            let Some(body) = self.world.bodies.get(member.body) else { continue };
            let before = *solid.position;
            tell(solid, body, member);
            member.told = Place::of(solid);
            // The ground is as thin as paper, and something fast may go through it. The next step
            // sees that it is in another place.
            for land in &lands {
                land.lift(solid, before);
            }
            member.rests = body.is_fixed() || body.is_sleeping();
            if !member.rests {
                let (place, reach) =
                    ((*solid.position, *solid.rotation), solid.size.length() / 2.0);
                ballot.ask(&mut self.world, member.body, &mut member.calm, place, reach);
            }
        }
        ballot.count(&mut self.world.bodies);
    }
}

/// A ground made of heights, with nothing under it.
struct Hills {
    heights: Arc<Heights>,
    place: HillPlace,
    size: Vec3,
}

type HillPlace = (Vec3, Quat);

impl Hills {
    fn of(member: &Member) -> Option<Self> {
        let place = member.told.of_solid();
        Some(Self { heights: member.land.clone()?, place, size: member.size })
    }

    /// How far above the ground a place is, and the way that the ground faces there.
    fn above(&self, at: Vec3) -> Option<(f32, Vec3)> {
        let (middle, turn) = self.place;
        let local = turn.conjugate() * (at - middle);
        let share = local / self.size;
        let [height, east, south] = self.heights.under(share.x, share.z)?;
        let slope =
            Vec3::new(-east * self.size.y / self.size.x, 1.0, -south * self.size.y / self.size.z);
        Some((local.y - height * self.size.y, turn * slope.normalize()))
    }

    /// Puts back over the ground what went through it since it was at `before`.
    fn lift(&self, solid: &mut Solid, before: Vec3) {
        if solid.land.is_some() || solid.settings.motion == Motion::Fixed {
            return;
        }
        let Some((now, normal)) = self.above(*solid.position) else { return };
        if now >= 0.0 || self.above(before).is_none_or(|(before, _)| before < 0.0) {
            return;
        }
        *solid.position += self.place.1 * Vec3::Y * (solid.size.y / 2.0 - now);
        *solid.velocity -= normal * solid.velocity.dot(normal).min(0.0);
    }
}

/// Writes where `body` is now in the solid of the game.
fn tell(solid: &mut Solid, body: &RigidBody, member: &Member) {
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

/// The place of a body in Rapier, which two bodies never share at the same time.
fn place_of(body: RigidBodyHandle) -> usize {
    body.into_raw_parts().0 as usize
}

/// No map stops another one, and comparing all their tiles is slow.
const MAPS: Group = Group::GROUP_2;
/// The platforms of the maps.
const PLATFORMS: Group = Group::GROUP_3;

/// What something that is not a map collides with.
fn groups_of(settings: &EntityPhysics) -> InteractionGroups {
    let with = if settings.drops { !PLATFORMS } else { Group::ALL };
    InteractionGroups::new(Group::ALL, with, InteractionTestMode::And)
}

/// What every collider of a solid has.
fn finished(collider: ColliderBuilder, settings: &EntityPhysics) -> ColliderBuilder {
    let is_character = settings.motion == Motion::Character;
    collider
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
        )
}

/// Each collider of a map, in order. The squares with dug tiles go last, so that a new one goes after
/// all of them.
fn kinds_of(tiles: &Tiles) -> impl Iterator<Item = (usize, Kind)> + '_ {
    let platforms = tiles.has_platforms().then_some(Kind::Platform);
    let kinds = tiles.parts().flat_map(move |part| {
        std::iter::once(Kind::Solid).chain(platforms).map(move |kind| (part, kind))
    });
    kinds.chain(tiles.squares().iter().map(|square| (*square, Kind::Dug)))
}

/// The tiles of one kind in a part of a map; nothing when it has none.
fn shape_of(tiles: &Tiles, part: usize, kind: Kind) -> Option<SharedShape> {
    let boxes: Vec<_> = if kind == Kind::Dug {
        let here = Pose::from_parts(vector(Vec3::ZERO), rotation(Quat::IDENTITY));
        tiles.pieces(part).map(|it| (here, slab(it, tiles.depth()))).collect()
    } else {
        let boxes = tiles.boxes(part, kind).map(|(centre, size)| {
            let place = Pose::from_parts(vector(centre), rotation(Quat::IDENTITY));
            (place, collider(Shape::Box, size).shape)
        });
        boxes.collect()
    };
    (!boxes.is_empty()).then(|| SharedShape::compound(boxes))
}

fn tiles_collider(tiles: &Tiles, (part, kind): (usize, Kind), solid: &Solid) -> ColliderBuilder {
    let shape = shape_of(tiles, part, kind);
    let is_there = shape.is_some();
    let (own, hooks) = if kind == Kind::Platform {
        (PLATFORMS, ActiveHooks::MODIFY_SOLVER_CONTACTS | ActiveHooks::FILTER_CONTACT_PAIRS)
    } else {
        (MAPS, ActiveHooks::MODIFY_SOLVER_CONTACTS)
    };
    let whole = collider(Shape::Box, solid.size);
    if solid.settings.motion == Motion::Dynamic {
        // A piece that fell is one more thing among the others.
        return shape
            .map_or(whole, ColliderBuilder::new)
            .density(solid.settings.density)
            .enabled(is_there)
            .collision_groups(groups_of(solid.settings))
            .active_hooks(hooks);
    }
    // Nothing pushes a map. Adding up all its tiles takes 40 ms in the largest one, and Rapier does it
    // again when one changes.
    let mass = whole.shape.mass_properties(solid.settings.density);
    shape
        .map_or(whole, ColliderBuilder::new)
        .mass_properties(mass)
        .enabled(is_there)
        .collision_groups(InteractionGroups::new(
            own,
            !(MAPS | PLATFORMS),
            InteractionTestMode::And,
        ))
        .active_hooks(hooks)
}

/// Where the top of a map looks.
fn up_of(map: &Collider) -> Vector {
    map.position().transform_vector(vector(Vec3::Y))
}

/// The tiles of every solid that has a map.
#[derive(Clone, Default)]
pub(crate) struct AllTiles {
    /// By the number of the first collider of each one.
    maps: BTreeMap<u32, Tiles>,
    /// By the number of each collider.
    parts: BTreeMap<u32, PartOf>,
    /// How long a step is.
    seconds: Real,
}

/// What a collider has of a map.
#[derive(Clone, Copy)]
struct PartOf {
    first: u32,
    part: usize,
    kind: Kind,
}

impl AllTiles {
    fn of(&self, collider: ColliderHandle) -> Option<(&Tiles, PartOf)> {
        let part = self.parts.get(&collider.into_raw_parts().0)?;
        Some((self.maps.get(&part.first)?, *part))
    }

    pub(crate) fn is_platform(&self, collider: ColliderHandle) -> bool {
        self.of(collider).is_some_and(|(_, part)| part.kind == Kind::Platform)
    }

    /// Whether a surface of a collider stops a character. The top of a platform only does when it was
    /// over it before the platform moved.
    pub(crate) fn stops(
        &self,
        collider: ColliderHandle,
        among: &QueryPipeline,
        (normal, distance): (Vec3, Real),
    ) -> bool {
        if self.maps.is_empty() || !self.is_platform(collider) {
            return true;
        }
        let Some(map) = among.colliders.get(collider) else { return true };
        let body = map.parent().and_then(|body| among.bodies.get(body));
        let speed = body.map_or(0.0, |body| moved(Vec3::ZERO, body.linvel()).dot(normal));
        let own = map.position().inverse_transform_vector(vector(normal));
        looks_up(moved(Vec3::ZERO, own)) && distance >= -SKIN - speed.max(0.0) * self.seconds
    }

    /// How a collider moves near the one of a map.
    fn visitor(
        (bodies, colliders): (&RigidBodySet, &ColliderSet),
        (visitor, map): (ColliderHandle, ColliderHandle),
    ) -> Option<Visitor> {
        let (visitor, map) = (colliders.get(visitor)?, colliders.get(map)?);
        let bounds = visitor.shape().compute_aabb(&map.position().inv_mul(visitor.position()));
        let middle = visitor.position().translation;
        let velocity = |it: &Collider| {
            let body = it.parent().and_then(|body| bodies.get(body));
            body.map_or(Vec3::ZERO, |body| moved(Vec3::ZERO, body.velocity_at_point(middle)))
        };
        let velocity = vector(velocity(visitor) - velocity(map));
        Some(Visitor {
            low: moved(Vec3::ZERO, bounds.mins),
            high: moved(Vec3::ZERO, bounds.maxs),
            velocity: moved(Vec3::ZERO, map.position().inverse_transform_vector(velocity)),
        })
    }
}

impl PhysicsHooks for AllTiles {
    /// Keeps the platforms that something crosses out of its way, also when it moves fast.
    fn filter_contact_pair(&self, context: &PairFilterContext) -> Option<SolverFlags> {
        let (one, two) = (context.collider1, context.collider2);
        let (map, other) = if self.is_platform(one) { (one, two) } else { (two, one) };
        let visitor = Self::visitor((context.bodies, context.colliders), (other, map));
        let holds = self.of(map).zip(visitor).is_none_or(|((tiles, part), visitor)| {
            part.kind != Kind::Platform || tiles.may_hold(&visitor, self.seconds)
        });
        holds.then(SolverFlags::default)
    }

    /// Forgets the contacts that [`Tiles::hides`] says are false, and those with a platform that does
    /// not hold.
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        // A piece that fell may lie on its map: then both are made of tiles.
        self.forget_false(context, true);
        self.forget_false(context, false);
    }
}

impl AllTiles {
    /// The same for the first or the second of what touches, if it is made of tiles.
    fn forget_false(&self, context: &mut ContactModificationContext, is_first: bool) {
        let (map, other) = (context.collider1, context.collider2);
        let (map, other) = if is_first { (map, other) } else { (other, map) };
        let Some((tiles, part)) = self.of(map) else { return };
        let Some(place) = context.colliders.get(map).map(|map| *map.position()) else { return };
        let visitor = if tiles.has_platforms() {
            Self::visitor((context.bodies, context.colliders), (other, map))
        } else {
            None
        };
        let Some(contacts) = context.rigid_mut() else { return };
        let (block, normal) = if is_first {
            (contacts.manifold.subshape1, contacts.manifold.local_n1)
        } else {
            (contacts.manifold.subshape2, contacts.manifold.local_n2)
        };
        let (block, normal) = ((part.part, block as usize), moved(Vec3::ZERO, normal));
        contacts.solver_contacts.retain(|contact| {
            let point = if is_first { contact.anchor1 } else { contact.anchor2 };
            let point = moved(Vec3::ZERO, place.inverse_transform_point(point));
            if part.kind == Kind::Platform {
                visitor.is_some_and(|it| tiles.holds(block, point, normal, &it))
            } else if part.kind == Kind::Dug {
                !tiles.is_inside(point, normal).unwrap_or_default()
            } else {
                !tiles.hides(block, point, normal, visitor.as_ref())
            }
        });
    }
}

/// How far ahead a solid looks for what it will hit, in metres; Rapier never looks further than it
/// moves in a step. Its other way to stop fast solids misses some 3D boxes when used alone.
///
/// Where there are platforms everything looks ahead: what falls would end inside one, and nothing
/// would tell it from what comes from below.
fn look_ahead(settings: &EntityPhysics, has_platforms: bool) -> Real {
    if settings.fast || has_platforms { MAX_SPEED } else { 0.0 }
}

impl Member {
    fn colliders(&self) -> impl Iterator<Item = ColliderHandle> + '_ {
        std::iter::once(self.collider).chain(self.more.iter().copied())
    }

    fn is_like(&self, solid: &Solid) -> bool {
        self.shape == solid.shape
            && self.piece == solid.piece.map(name_of_piece)
            && self.map.as_deref() == solid.map
            && self.land.as_ref().map(Arc::as_ptr) == solid.land.map(Arc::as_ptr)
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

    use forja_schema::TileChanges;

    use super::*;

    /// Where a heap of boxes and balls is after two seconds, bit by bit.
    fn heap_after(many: usize) -> Vec<[u32; 7]> {
        let settings = |motion| EntityPhysics::new(motion);
        let (fixed, dynamic) = (settings(Motion::Fixed), settings(Motion::Dynamic));
        let tiles = TileChanges::default();
        let ids: Vec<String> = (0..500).map(|index| format!("{index:03}")).collect();
        let mut places: Vec<[Vec3; 3]> = (0_u16..500)
            .map(|index| {
                let [x, y] = [index % 20, index / 20].map(f32::from);
                let lean = f32::from(index % 7) * 0.05;
                [Vec3::new(x * 1.05 + lean, 1.0 + y * 1.1, lean), Vec3::ZERO, Vec3::ZERO]
            })
            .collect();
        places[0][0] = Vec3::NEG_Y;
        let mut turns = vec![Quat::IDENTITY; places.len()];
        let mut play = |engine: Option<&mut Engine>| {
            let all = ids.iter().zip(&mut places).zip(&mut turns).enumerate();
            let mut solids: Vec<Solid> = all
                .map(|(index, ((id, [position, velocity, spin]), rotation))| Solid {
                    id,
                    settings: if index == 0 { &fixed } else { &dynamic },
                    shape: if index % 2 == 0 { Shape::Box } else { Shape::Ball },
                    piece: None,
                    map: None,
                    land: None,
                    tiles: &tiles,
                    size: if index == 0 { Vec3::new(90.0, 1.0, 90.0) } else { Vec3::ONE },
                    position,
                    rotation,
                    velocity,
                    spin,
                })
                .collect();
            let Some(engine) = engine else {
                return Some(Engine::new(Vec3::NEG_Y * 10.0, Arc::default(), &mut solids));
            };
            engine.step(1.0 / 120.0, &mut solids);
            None
        };
        let mut engine = play(None).unwrap();
        engine.many = many;
        for _ in 0..240 {
            play(Some(&mut engine));
        }
        let numbers = places.iter().zip(&turns);
        let bits = numbers.map(|([at, ..], turn)| {
            let ([x, y, z], [a, b, c, d]) = (at.to_array(), turn.to_array());
            [x, y, z, a, b, c, d].map(f32::to_bits)
        });
        bits.collect()
    }

    #[test]
    fn several_threads_give_the_same_bits_as_one() {
        let alone = heap_after(usize::MAX);
        assert!(alone == heap_after(0), "with several threads in every step");
        assert!(alone == heap_after(300), "with one thread in some steps and several in others");
    }
}
