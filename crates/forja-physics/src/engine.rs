//! What 2D and 3D share. `super` is `flat` or `full`: it says which Rapier this is and how its
//! numbers become the game's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use forja_schema::{Character, EntityPhysics, Motion, Shape, TileMap};
use glam::{Quat, Vec3};

use super::paths::Search;
use super::rapier::{
    ActiveCollisionTypes, ActiveEvents, ActiveHooks, CoefficientCombineRule, Collider,
    ColliderBuilder, ColliderHandle, ColliderSet, CollisionEvent, ContactModificationContext,
    ContactPair, EventHandler, Group, InteractionGroups, InteractionTestMode, PhysicsHooks,
    PhysicsWorld, Pose, QueryFilter, Real, RigidBodyBuilder, RigidBodyHandle, RigidBodySet,
    SoftBodySet, SoftBodyTearEvent, Vector,
};
use super::surroundings::SKIN;
use super::walker::{Bump, Walker};
use super::{collider, moved, rapier, rotation, spin, spun, turned, vector, width};
use crate::tiles::Tiles;
use crate::{Ground, Path, Ray, RayHit, Solid, Trip};

pub(crate) struct Engine {
    world: PhysicsWorld,
    gravity: Vec3,
    maps: BTreeMap<String, TileMap>,
    members: BTreeMap<String, Member>,
    /// The number of a collider is its place in Rapier; two never share it at the same time.
    names: BTreeMap<u32, String>,
    tiles: AllTiles,
    began_touching: Vec<(String, String)>,
    /// What touched in the game that this one goes on from, until its first step.
    touched_before: Option<BTreeSet<(String, String)>>,
}

/// Rapier lets nothing go faster, in metres per second.
const MAX_SPEED: Real = 400.0;

/// What Rapier knows of a solid, to notice what the rules change.
struct Member {
    body: RigidBodyHandle,
    collider: ColliderHandle,
    shape: Shape,
    map: Option<String>,
    size: Vec3,
    settings: EntityPhysics,
    /// The velocity that the rules see of a character, which is not the one that climbs a step or
    /// follows a lift.
    walked: Vec3,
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
        let mut engine = Self {
            world,
            gravity,
            maps,
            members: BTreeMap::new(),
            names: BTreeMap::new(),
            tiles: AllTiles::default(),
            began_touching: Vec::new(),
            touched_before: None,
        };
        // Moves nothing, but finds what touches, so that the first tick can ask.
        engine.step(0.0, solids);
        engine
    }

    pub(crate) fn step(&mut self, seconds: f32, solids: &mut [Solid]) {
        let mut remade = BTreeSet::new();
        for solid in &*solids {
            solid.assert_moves();
            if self.members.get(solid.id).is_some_and(|member| !member.is_like(solid)) {
                remade.extend(self.touching(solid.id).into_iter().map(|it| pair(it, solid.id)));
            }
            self.follow(solid);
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
        let began = Began::default();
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
        for solid in solids {
            self.report(solid);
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
        let climbs = settings.character.clone().unwrap_or_default();
        self.walker_among(own, &climbs, QueryFilter::new())
    }

    fn walker_among<'a>(
        &'a self,
        own: ColliderHandle,
        climbs: &Character,
        others: QueryFilter<'a>,
    ) -> Option<Walker<'a>> {
        let world = &self.world;
        let query = world.broad_phase.as_query_pipeline(
            world.narrow_phase.query_dispatcher(),
            &world.bodies,
            &world.colliders,
            others.exclude_sensors().exclude_collider(own),
        );
        Some(Walker::new(query, world.colliders.get(own)?, self.gravity, climbs))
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
        let climbs = member.settings.character.clone().unwrap_or_default();
        let walker = self.walker_among(member.collider, &climbs, others)?;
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
        let is_character = settings.motion == Motion::Character;
        let collider = collider
            // It touches what it leaves a gap with.
            .contact_skin(if is_character { SKIN * 0.7 } else { 0.0 })
            .sensor(settings.sensor)
            .density(settings.density)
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
            map: solid.map.map(str::to_string),
            size: solid.size,
            settings: settings.clone(),
            walked: *solid.velocity,
        };
        self.members.insert(solid.id.to_string(), member);
    }

    fn report(&self, solid: &mut Solid) {
        let member = self.members.get(solid.id);
        if let Some(body) = member.and_then(|member| self.world.bodies.get(member.body)) {
            *solid.position = moved(*solid.position, body.translation());
            *solid.rotation = turned(*body.rotation());
            let is_fixed = solid.settings.motion == Motion::Fixed;
            let velocity = match (solid.settings.motion, member) {
                (Motion::Fixed, _) => Vector::ZERO,
                (Motion::Character, Some(member)) => vector(member.walked),
                _ => body.linvel(),
            };
            *solid.velocity = moved(*solid.velocity, velocity);
            *solid.spin = if is_fixed { Vec3::ZERO } else { spun(body.angvel()) };
        }
    }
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
    fn is_like(&self, solid: &Solid) -> bool {
        self.shape == solid.shape
            && self.map.as_deref() == solid.map
            && self.size == solid.size
            && self.settings == *solid.settings
    }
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
