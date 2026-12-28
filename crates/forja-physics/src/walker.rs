//! How a character moves in one step: along the ground and the walls, up and down steps, and through
//! the air. `super` is `flat` or `full`, as in `engine.rs`.
//!
//! It keeps nothing between steps, so a saved game goes on the same way. Rapier has a controller
//! for this, but it takes any slope as ground and mixes the speed of a lift with that of the
//! character, so only its contacts are used.

use forja_schema::Character;
use glam::{Quat, Vec3};

use super::parry::bounding_volume::BoundingVolume;
use super::parry::query::{DefaultQueryDispatcher, PersistentQueryDispatcher};
use super::rapier::{
    Collider, ColliderHandle, ContactManifold, Pose, QueryPipeline, Real, Rotation, Shape,
};
use super::{crease, moved, rapier, vector};

/// The gap that a character leaves to everything, in metres, so that rounding never puts it inside.
pub(crate) const SKIN: Real = 0.005;
/// A movement that comes nearer to a surface than this share of its length is not along it.
const PARALLEL: Real = 1e-4;
/// Most surfaces that turn a character in one step.
const MAX_TURNS: usize = 5;
/// Least part of the movement that a step must win over staying below it.
const BETTER: Real = 1.01;

/// One character among the solids.
pub(crate) struct Walker<'a> {
    query: QueryPipeline<'a>,
    shape: &'a dyn Shape,
    rotation: Rotation,
    /// Against gravity; nothing without gravity, and then there is no ground.
    up: Option<Vec3>,
    /// From its centre to its feet.
    half_height: Real,
    /// Highest step.
    step: Real,
    /// Least upward part of the normal of what it can walk on.
    flattest: Real,
}

/// Where a step leaves a character.
pub(crate) struct Walked {
    pub(crate) to: Vec3,
    /// Its velocity over the ground.
    pub(crate) velocity: Vec3,
    pub(crate) bumps: Vec<Bump>,
}

/// Something on the way of a character.
pub(crate) struct Bump {
    pub(crate) collider: ColliderHandle,
    /// Where it is pushed; of length 1.
    pub(crate) direction: Vec3,
    /// The velocity of the character that pushes it.
    pub(crate) velocity: Vec3,
}

/// What a cast found.
pub(crate) struct Surface {
    pub(crate) collider: ColliderHandle,
    /// The way it faces, towards the character. Of the ground, the one of its face even when the
    /// character is on its edge.
    pub(crate) normal: Vec3,
    /// How far the character goes until the gap.
    free: Real,
    /// From the character, less than 0 when it is inside.
    distance: Real,
    point: Vec3,
}

/// A movement that follows the surfaces it meets.
struct Slide {
    to: Vec3,
    /// The one it started with, without what each surface stopped.
    velocity: Vec3,
    /// Whether something that cannot be walked on was in the way.
    is_blocked: bool,
    bumps: Vec<Bump>,
}

impl<'a> Walker<'a> {
    pub(crate) fn new(
        query: QueryPipeline<'a>,
        own: &'a Collider,
        gravity: Vec3,
        climbs: &Character,
    ) -> Self {
        let up = (-gravity).try_normalize();
        let rotation = own.rotation();
        let place = Pose::from_parts(vector(Vec3::ZERO), rotation);
        let half = moved(Vec3::ZERO, own.shape().compute_aabb(&place).half_extents());
        // Cosines of `glam` are the same on every system.
        let slope = Quat::from_rotation_z(climbs.slope.to_radians()) * Vec3::Y;
        Self {
            query,
            shape: own.shape(),
            rotation,
            up,
            half_height: up.map_or(0.0, |up| half.dot(up.abs())),
            step: climbs.step,
            flattest: slope.y,
        }
    }

    /// Moves from `from` with `velocity`, gravity included, during `seconds`.
    pub(crate) fn walk(&self, from: Vec3, velocity: Vec3, seconds: Real) -> Walked {
        let start = self.pushed_out(from);
        let up = self.up.filter(|up| velocity.dot(*up) <= 0.0);
        match up.zip(self.ground(start)) {
            Some((up, ground)) => self.walk_on(&ground, up, start, velocity, seconds),
            None => self.fly(start, velocity, seconds),
        }
    }

    /// What is under the feet and can be walked on.
    pub(crate) fn ground(&self, at: Vec3) -> Option<Surface> {
        self.ground_within(at, SKIN * 2.0, at)
    }

    /// Like [`ground`](Self::ground), up to `reach` lower, and no higher than one step over the
    /// feet that a character has at `standing`.
    fn ground_within(&self, at: Vec3, reach: Real, standing: Vec3) -> Option<Surface> {
        let up = self.up?;
        let found = self.cast(at, -up, reach)?;
        let height = (found.point - standing).dot(up) + self.half_height;
        let face = if height <= self.step + SKIN * 2.0 { self.face_over(&found, up) } else { None };
        match face {
            Some(normal) => Some(Surface { normal, ..found }),
            None => Some(found).filter(|found| self.is_ground(found.normal)),
        }
    }

    /// The normal of the top of what is under the feet, if it can be walked on. The one of the cast
    /// is slanted when something round rests on an edge, and never exact.
    fn face_over(&self, edge: &Surface, up: Vec3) -> Option<Vec3> {
        const INWARDS: Real = 0.01;
        let away = flat(edge.normal, up).try_normalize().unwrap_or_default();
        let from = edge.point + (up - away) * INWARDS;
        let ray = rapier::Ray::new(vector(from), vector(-up));
        let (_, hit) = self.query.cast_ray_and_get_normal(&ray, INWARDS * 2.0, true)?;
        let normal = moved(Vec3::ZERO, hit.normal);
        (hit.time_of_impact > 0.0 && self.is_ground(normal)).then_some(normal)
    }

    fn walk_on(
        &self,
        ground: &Surface,
        up: Vec3,
        start: Vec3,
        velocity: Vec3,
        seconds: Real,
    ) -> Walked {
        let own = flat(velocity, up);
        let wanted = own * seconds;
        let along = |normal: Vec3| wanted - up * (wanted.dot(normal) / normal.dot(up));
        let level = self.slide(start, along(ground.normal), own, true);
        let climbed = if level.is_blocked { self.climb(start, wanted, up, &level) } else { None };
        let is_blocked = level.is_blocked && climbed.is_none();
        let mut to = climbed.unwrap_or(level.to);
        let under = self.ground_within(to, self.step.max(SKIN * 2.0), to);
        if let Some(under) = under.as_ref().filter(|it| it.free > SKIN) {
            to -= up * under.free;
        }
        // What it stands on moves after it does.
        let carried = self.speed_of(ground) * seconds;
        let velocity = if is_blocked { flat(level.velocity, up) } else { own };
        Walked { to: self.carry(to, carried, ground), velocity, bumps: level.bumps }
    }

    /// Up, ahead and down again; nothing when it does not end further than `level` on some ground.
    fn climb(&self, start: Vec3, wanted: Vec3, up: Vec3, level: &Slide) -> Option<Vec3> {
        let raised = self.cast(start, up, self.step).map_or(self.step, |hit| hit.free);
        let over = self.slide(start + up * raised, wanted, Vec3::ZERO, true);
        let far = |to: Vec3| (to - start).dot(wanted);
        if far(over.to) <= far(level.to).max(0.0) * BETTER {
            return None;
        }
        let ground = self.ground_within(over.to, raised + SKIN, start)?;
        // It may have lost the gap to what comes after the step, which was under it.
        let to = self.pushed_out(over.to - up * ground.free);
        ((to - start).dot(up) > 0.0).then_some(to)
    }

    /// Moves with what it stands on, which is not in the way: it moves too.
    fn carry(&self, from: Vec3, carried: Vec3, ground: &Surface) -> Vec3 {
        let Some(direction) = carried.try_normalize() else { return from };
        let length = carried.length();
        let body = self.query.colliders.get(ground.collider).and_then(Collider::parent);
        let filter = body.map_or(self.query.filter, |it| self.query.filter.exclude_rigid_body(it));
        let others = Walker { query: self.query.with_filter(filter), ..*self };
        from + direction * others.cast(from, direction, length).map_or(length, |hit| hit.free)
    }

    fn speed_of(&self, ground: &Surface) -> Vec3 {
        let body = self.query.colliders.get(ground.collider).and_then(Collider::parent);
        let body = body.and_then(|body| self.query.bodies.get(body));
        body.map_or(Vec3::ZERO, |body| {
            moved(Vec3::ZERO, body.velocity_at_point(vector(ground.point)))
        })
    }

    /// Through the air, or anywhere without gravity.
    fn fly(&self, start: Vec3, velocity: Vec3, seconds: Real) -> Walked {
        let slide = self.slide(start, velocity * seconds, velocity, false);
        let mut left = slide.velocity;
        if let Some(up) = self.up.filter(|up| velocity.dot(*up) <= 0.0)
            && self.ground(slide.to).is_some()
        {
            left = flat(if slide.is_blocked { left } else { velocity }, up);
        }
        Walked { to: slide.to, velocity: left, bumps: slide.bumps }
    }

    /// Goes from `from` as far as `movement` says, turned by each surface on the way. One that
    /// `walks` is not lifted by what is steep nor lowered by a ceiling.
    fn slide(&self, from: Vec3, movement: Vec3, velocity: Vec3, walks: bool) -> Slide {
        let mut slide = Slide { to: from, velocity, is_blocked: false, bumps: Vec::new() };
        let mut left = movement;
        let mut met: Vec<Vec3> = Vec::new();
        for _ in 0..MAX_TURNS {
            let Some(direction) = left.try_normalize() else { break };
            let Some(hit) = self.cast(slide.to, direction, left.length()) else {
                slide.to += left;
                break;
            };
            slide.to += direction * hit.free;
            left -= direction * hit.free;
            slide.is_blocked |= !self.is_ground(hit.normal);
            let normal = self.wall(&hit, left, walks).unwrap_or(hit.normal);
            slide.bumps.push(Bump { collider: hit.collider, direction: -normal, velocity });
            left = self.turned(left, normal, &met);
            slide.velocity = self.turned(slide.velocity, normal, &met);
            if walks && left.dot(movement) <= 0.0 {
                slide.velocity = Vec3::ZERO;
                break;
            }
            met.push(normal);
        }
        slide
    }

    fn is_ground(&self, normal: Vec3) -> bool {
        self.up.is_some_and(|up| normal.dot(up) >= self.flattest)
    }

    /// What is left of a movement or a velocity after a surface, without entering those already
    /// `met`. Ground only changes its height, so that slopes do not change the speed.
    fn turned(&self, left: Vec3, normal: Vec3, met: &[Vec3]) -> Vec3 {
        if let Some(up) = self.up.filter(|up| self.is_ground(normal) && left.dot(*up) <= 0.0) {
            let ahead = flat(left, up);
            return ahead - up * (ahead.dot(normal) / normal.dot(up));
        }
        if let Some(away) = self.up.and_then(|up| self.slope_down(left, normal, up)) {
            return left - away * (left.dot(normal) / away.dot(normal));
        }
        let slid = left - normal * left.dot(normal).min(0.0);
        let enters = |other: &&Vec3| slid.dot(**other) < -PARALLEL * slid.length();
        let Some(other) = met.iter().find(enters) else { return slid };
        let way = crease(normal, *other);
        way * left.dot(way)
    }

    /// The way out of a steep slope for what falls on it. It keeps its speed down, so that it slides
    /// also when the rules give it a velocity against the slope in every tick.
    fn slope_down(&self, left: Vec3, normal: Vec3, up: Vec3) -> Option<Vec3> {
        let falls = left.dot(up) < 0.0 && left.dot(normal) < 0.0 && normal.dot(up) > PARALLEL;
        falls.then(|| flat(normal, up).try_normalize()).flatten()
    }

    /// A steep surface stops like a vertical wall when it would lift the character, and so does a
    /// ceiling that would push down one that walks.
    fn wall(&self, hit: &Surface, left: Vec3, walks: bool) -> Option<Vec3> {
        let up = self.up?;
        let slant = hit.normal.dot(up);
        let is_steep = slant > 0.0 && slant < self.flattest;
        let slid = left - hit.normal * left.dot(hit.normal);
        let lifts = is_steep && slid.dot(up) > left.dot(up).max(0.0);
        let lowers = walks && slant < 0.0;
        if lifts || lowers { flat(hit.normal, up).try_normalize() } else { None }
    }

    /// The first surface on the way, and how far the character goes until the gap. Each surface is a
    /// plane that keeps the two things apart, so going as far as the nearest one allows, again and
    /// again, never enters anything.
    fn cast(&self, from: Vec3, direction: Vec3, length: Real) -> Option<Surface> {
        const TRIES: usize = 16;
        const EXACT: Real = SKIN / 50.0;
        let near = self.near(from, direction * length);
        let mut free = 0.0;
        let mut first = None;
        for _ in 0..TRIES {
            let reach = length - free + SKIN;
            let surfaces = self.surfaces(from + direction * free, &near, reach);
            let ahead = surfaces.into_iter().filter_map(|surface| {
                let slant = -surface.normal.dot(direction);
                (slant > PARALLEL).then(|| ((surface.distance - SKIN).max(0.0) / slant, surface))
            });
            let (room, surface) = ahead.min_by(|one, other| one.0.total_cmp(&other.0))?;
            if free + room >= length {
                return None;
            }
            free += room;
            first = Some(Surface { free, ..surface });
            if room <= EXACT {
                break;
            }
        }
        first
    }

    /// What a movement from `from` may touch.
    fn near(&self, from: Vec3, movement: Vec3) -> Vec<ColliderHandle> {
        let around = |at| self.shape.compute_aabb(&Pose::from_parts(vector(at), self.rotation));
        let space = around(from).merged(&around(from + movement)).loosened(SKIN);
        let mut found: Vec<_> =
            self.query.intersect_aabb_conservative(space).map(|(handle, _)| handle).collect();
        // The order of the tree depends on what moved before.
        found.sort_unstable_by_key(|handle| handle.into_raw_parts());
        found
    }

    /// The planes between the character and what is `near`, up to `reach` away. The contacts of
    /// Parry 0.31 are exact here; its shape casts, distances and closest points are sometimes
    /// millimetres wrong, more than the gap.
    fn surfaces(&self, at: Vec3, near: &[ColliderHandle], reach: Real) -> Vec<Surface> {
        let place = Pose::from_parts(vector(at), self.rotation);
        let mut found = Vec::new();
        let mut manifolds: Vec<ContactManifold> = Vec::new();
        for collider in near {
            let Some(other) = self.query.colliders.get(*collider) else { continue };
            manifolds.clear();
            let between = place.inv_mul(other.position());
            let known = DefaultQueryDispatcher.contact_manifolds(
                &between,
                self.shape,
                other.shape(),
                reach,
                &mut manifolds,
                &mut None,
            );
            // Every shape of the engine is known.
            if known.is_err() {
                continue;
            }
            for manifold in &manifolds {
                let normal = -moved(Vec3::ZERO, place.transform_vector(manifold.local_n1));
                let nearest =
                    manifold.points.iter().min_by(|one, other| one.dist.total_cmp(&other.dist));
                found.extend(nearest.map(|nearest| Surface {
                    collider: *collider,
                    normal,
                    free: 0.0,
                    distance: nearest.dist,
                    point: moved(Vec3::ZERO, place.transform_point(nearest.local_p1))
                        - normal * nearest.dist,
                }));
            }
        }
        found
    }

    /// Where it has its gap again, after something moved into it or a rule put it there.
    fn pushed_out(&self, from: Vec3) -> Vec3 {
        const PASSES: usize = 8;
        let near = self.near(from, Vec3::ZERO);
        let mut at = from;
        for _ in 0..PASSES {
            let surfaces = self.surfaces(at, &near, SKIN);
            let deepest =
                surfaces.iter().min_by(|one, other| one.distance.total_cmp(&other.distance));
            let Some(deepest) = deepest.filter(|it| it.distance < SKIN / 2.0) else { break };
            at += deepest.normal * (SKIN - deepest.distance);
        }
        at
    }
}

/// The part of `vector` that is not along `up`.
fn flat(vector: Vec3, up: Vec3) -> Vec3 {
    vector - up * vector.dot(up)
}
