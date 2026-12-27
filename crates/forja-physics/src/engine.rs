//! What 2D and 3D share. `super` is `flat` or `full`: it says which Rapier this is and how its
//! numbers become the game's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use forja_schema::{EntityPhysics, Motion, Shape};
use glam::Vec3;

use super::rapier::{
    ActiveCollisionTypes, ActiveEvents, CoefficientCombineRule, Collider, ColliderHandle,
    ColliderSet, CollisionEvent, ContactPair, EventHandler, PhysicsWorld, Pose, QueryFilter, Real,
    RigidBodyBuilder, RigidBodyHandle, RigidBodySet, SoftBodySet, SoftBodyTearEvent,
};
use super::{collider, moved, rapier, rotation, spin, spun, turned, vector};
use crate::{Ray, RayHit, Solid};

pub(crate) struct Engine {
    world: PhysicsWorld,
    members: BTreeMap<String, Member>,
    /// The number of a collider is its place in Rapier; two never share it at the same time.
    names: BTreeMap<u32, String>,
    began_touching: Vec<(String, String)>,
}

/// What Rapier knows of a solid, to notice what the rules change.
struct Member {
    body: RigidBodyHandle,
    collider: ColliderHandle,
    shape: Shape,
    size: Vec3,
    settings: EntityPhysics,
}

impl Engine {
    pub(crate) fn new(gravity: Vec3, solids: &mut [Solid]) -> Self {
        let world = PhysicsWorld { gravity: vector(gravity), ..PhysicsWorld::default() };
        let mut engine = Self {
            world,
            members: BTreeMap::new(),
            names: BTreeMap::new(),
            began_touching: Vec::new(),
        };
        // Moves nothing, but finds what touches, so that the first tick can ask.
        engine.step(0.0, solids);
        engine
    }

    pub(crate) fn step(&mut self, seconds: f32, solids: &mut [Solid]) {
        for solid in &*solids {
            solid.assert_possible();
            self.follow(solid);
        }
        if self.members.len() > solids.len() {
            self.forget_all_but(solids);
        }
        self.world.integration_parameters.dt = seconds;
        let began = Began::default();
        self.world.step_with_events(&(), &began);
        assert!(self.world.quarantine().is_empty(), "the physics gave a number that is not finite");
        self.began_touching = self.named(began);
        for solid in solids {
            self.report(solid);
        }
    }

    pub(crate) fn touching(&self, id: &str) -> Vec<&str> {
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

    pub(crate) fn cast_ray(&self, ray: &Ray, ignored: &dyn Fn(&str) -> bool) -> Option<RayHit> {
        let direction = vector(ray.direction).try_normalize()?;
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
            normal: moved(Vec3::ZERO, hit.normal),
        })
    }

    fn name_of(&self, collider: ColliderHandle) -> Option<&str> {
        self.names.get(&collider.into_raw_parts().0).map(String::as_str)
    }

    fn named(&self, began: Began) -> Vec<(String, String)> {
        let pairs = began.0.into_inner().unwrap_or_else(PoisonError::into_inner);
        let pairs = pairs.into_iter().filter_map(|(one, two)| {
            let (one, two) = (self.name_of(one)?.to_string(), self.name_of(two)?.to_string());
            Some(if one < two { (one, two) } else { (two, one) })
        });
        pairs.collect::<BTreeSet<_>>().into_iter().collect()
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
            self.names.remove(&member.collider.into_raw_parts().0);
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
        let settings = solid.settings;
        let body = match settings.motion {
            Motion::Fixed => RigidBodyBuilder::fixed(),
            Motion::Kinematic => RigidBodyBuilder::kinematic_velocity_based(),
            Motion::Dynamic => RigidBodyBuilder::dynamic(),
        };
        let body = body
            .pose(pose_of(solid))
            .linvel(vector(*solid.velocity))
            .angvel(spin(*solid.spin))
            .ccd_enabled(settings.fast);
        let body = if settings.turns { body } else { body.lock_rotations() };
        let collider = collider(solid.shape, solid.size)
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
        self.names.insert(collider.into_raw_parts().0, solid.id.to_string());
        let member = Member {
            body,
            collider,
            shape: solid.shape,
            size: solid.size,
            settings: settings.clone(),
        };
        self.members.insert(solid.id.to_string(), member);
    }

    fn report(&self, solid: &mut Solid) {
        let member = self.members.get(solid.id);
        if let Some(body) = member.and_then(|member| self.world.bodies.get(member.body)) {
            *solid.position = moved(*solid.position, body.translation());
            *solid.rotation = turned(*body.rotation());
            *solid.velocity = moved(*solid.velocity, body.linvel());
            *solid.spin = spun(body.angvel());
        }
    }
}

impl Member {
    fn is_like(&self, solid: &Solid) -> bool {
        self.shape == solid.shape && self.size == solid.size && self.settings == *solid.settings
    }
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
