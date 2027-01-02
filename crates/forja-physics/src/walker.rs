//! How a character moves in one step: along the ground and the walls, up and down steps, and through
//! the air. `super` is `flat` or `full`, as in `engine.rs`.
//!
//! It keeps nothing between steps, so a saved game goes on the same way. Rapier has a controller
//! for this, but it takes any slope as ground and mixes the speed of a lift with that of the
//! character, so only its contacts are used.

use forja_schema::Character;
use glam::{Quat, Vec3};

use super::engine::AllTiles;
use super::parry::query::ShapeCastOptions;
use super::rapier::{Collider, ColliderHandle, Pose, QueryPipeline, Real};
use super::surroundings::{PARALLEL, SKIN, Surface, Surroundings};
use super::{crease, moved, rapier, vector};

/// Most surfaces that turn a character in one step.
const MAX_TURNS: usize = 5;
/// Degrees over its limit that a slope may have, because no normal is exact.
const TOLERANCE: Real = 0.05;
/// Least part of the movement that a step must win over staying below it.
const BETTER: Real = 1.01;

/// One character among the solids.
pub(crate) struct Walker<'a> {
    around: Surroundings<'a>,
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

/// A movement that follows the surfaces it meets.
struct Slide {
    to: Vec3,
    /// The one it started with, without what each surface stopped.
    velocity: Vec3,
    /// Whether something that cannot be walked on was in the way.
    is_blocked: bool,
    bumps: Vec<Bump>,
}

/// How a movement over the ground ends.
struct Ahead {
    to: Vec3,
    /// How far it came without climbing a step.
    level: Slide,
    is_blocked: bool,
    climbs: bool,
}

impl<'a> Walker<'a> {
    pub(crate) fn new(
        (query, tiles): (QueryPipeline<'a>, &'a AllTiles),
        own: &'a Collider,
        gravity: Vec3,
        climbs: &Character,
    ) -> Self {
        let up = (-gravity).try_normalize();
        let rotation = own.rotation();
        let place = Pose::from_parts(vector(Vec3::ZERO), rotation);
        let feet = |up: Vec3| {
            let shape = own.shape().as_support_map()?;
            let lowest = moved(Vec3::ZERO, shape.support_point(&place, vector(-up)));
            Some(-lowest.dot(up))
        };
        // Cosines of `glam` are the same on every system.
        let slope = Quat::from_rotation_z((climbs.slope + TOLERANCE).to_radians()) * Vec3::Y;
        Self {
            around: Surroundings { query, tiles, shape: own.shape(), rotation },
            up,
            half_height: up.and_then(feet).unwrap_or_default(),
            step: climbs.step,
            flattest: slope.y,
        }
    }

    /// Moves from `from` during `seconds`, with `velocity` and what gravity adds to it.
    pub(crate) fn walk(&self, from: Vec3, velocity: Vec3, fall: Vec3, seconds: Real) -> Walked {
        let start = self.around.pushed_out(from);
        let up = self.up.filter(|up| (velocity + fall).dot(*up) <= 0.0);
        match up.zip(self.ground(start)) {
            Some((up, ground)) => self.walk_on(&ground, up, start, velocity, seconds),
            None => self.fly(start, self.down_the_slope(start, velocity) + fall, seconds),
        }
    }

    /// What is under the feet and can be walked on, or the bottom between two steep slopes.
    pub(crate) fn ground(&self, at: Vec3) -> Option<Surface> {
        let up = self.up?;
        let touched = self.touched(at);
        let under = touched.iter().filter(|it| it.normal.dot(up) > PARALLEL);
        let grounds = under.filter_map(|it| self.walkable(it, at, up));
        let nearest = grounds.min_by(|one, other| one.distance.total_cmp(&other.distance));
        nearest.or_else(|| self.wedge(&touched, up))
    }

    fn wedge(&self, touched: &[Surface], up: Vec3) -> Option<Surface> {
        let slopes: Vec<_> = touched.iter().filter(|it| self.is_steep(it.normal, up)).collect();
        let holds = |one: &Surface, other: &Surface| {
            let way = crease(one.normal, other.normal);
            flat(one.normal, up).dot(flat(other.normal, up)) < 0.0
                // The way out between them is not a slope that it would slide down.
                && way.dot(up) * way.dot(up) <= 1.0 - self.flattest * self.flattest
        };
        let is_held = |(index, one): (usize, &&Surface)| {
            slopes.iter().skip(index).any(|other| holds(one, other))
        };
        let is_held = slopes.iter().enumerate().any(is_held);
        slopes.first().filter(|_| is_held).map(|slope| Surface { normal: up, ..**slope })
    }

    fn touched(&self, at: Vec3) -> Vec<Surface> {
        self.around.surfaces(at, &self.around.near(at, Vec3::ZERO), SKIN * 2.0)
    }

    fn is_steep(&self, normal: Vec3, up: Vec3) -> bool {
        (PARALLEL..self.flattest).contains(&normal.dot(up))
    }

    /// The velocity of something that slides down a slope, when the rules give it another one
    /// against the slope in every tick: it goes on as fast down as it was.
    fn down_the_slope(&self, at: Vec3, velocity: Vec3) -> Vec3 {
        let Some(up) = self.up.filter(|up| velocity.dot(*up) < 0.0) else { return velocity };
        let touched = self.touched(at);
        let slopes = touched.iter().filter(|it| self.is_steep(it.normal, up));
        let mut against = slopes.filter(|it| velocity.dot(it.normal) < 0.0);
        match (against.next(), against.next()) {
            (Some(slope), None) => {
                let away = flat(slope.normal, up).normalize_or_zero();
                velocity - away * (velocity.dot(slope.normal) / away.dot(slope.normal))
            }
            _ => velocity,
        }
    }

    /// What it finds first up to `reach` lower, if it can be walked on, and no higher than one step over the
    /// feet that a character has at `standing`.
    fn ground_within(&self, at: Vec3, reach: Real, standing: Vec3) -> Option<Surface> {
        let up = self.up?;
        let found = self.around.cast(at, -up, reach)?;
        self.walkable(&found, standing, up)
    }

    /// The surface with the normal of its face, if it can be walked on.
    fn walkable(&self, found: &Surface, standing: Vec3, up: Vec3) -> Option<Surface> {
        let height = (found.point - standing).dot(up) + self.half_height;
        let is_low = height <= self.step + SKIN * 2.0;
        let face = if is_low { self.face_over(found, up) } else { None };
        let normal = face.or_else(|| Some(found.normal).filter(|it| self.is_ground(*it)))?;
        Some(Surface { normal, ..*found })
    }

    /// The normal of the top of what is under the feet, if it can be walked on. The one of the cast
    /// is slanted when something round rests on an edge, and never exact.
    fn face_over(&self, edge: &Surface, up: Vec3) -> Option<Vec3> {
        const INWARDS: Real = 0.01;
        let away = flat(edge.normal, up).try_normalize().unwrap_or_default();
        let from = edge.point + (up - away) * INWARDS;
        let ray = rapier::Ray::new(vector(from), vector(-up));
        let (_, hit) = self.around.query.cast_ray_and_get_normal(&ray, INWARDS * 2.0, true)?;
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
        let Ahead { to, level, is_blocked, .. } = self.ahead(ground, up, start, own * seconds, own);
        // What it stands on moves after it does.
        let carried = self.movement_of(ground, seconds);
        let velocity = if is_blocked { flat(level.to - start, up) / seconds } else { own };
        Walked { to: self.carry(to, carried, ground), velocity, bumps: level.bumps }
    }

    /// `wanted` metres over the ground.
    fn ahead(&self, ground: &Surface, up: Vec3, start: Vec3, wanted: Vec3, own: Vec3) -> Ahead {
        let level = self.slide(start, tilted(wanted, ground.normal, up), own, Some(ground.normal));
        let climbed = if level.is_blocked { self.climb(start, wanted, up, &level) } else { None };
        let is_blocked = level.is_blocked && climbed.is_none();
        let mut to = climbed.unwrap_or(level.to);
        let lower = self.lowest(wanted) + SKIN * 2.0;
        let under = self.ground_within(to, self.step.max(lower), to);
        if let Some(under) = under.as_ref().filter(|it| it.free > SKIN) {
            to -= up * under.free;
        }
        Ahead { to, level, is_blocked, climbs: climbed.is_some() }
    }

    /// Where it ends after `wanted` metres over the ground, or through the air when there is none.
    /// What moves stays where it is now. It also says if it climbed a step.
    pub(crate) fn stepped(&self, from: Vec3, wanted: Vec3) -> (Vec3, bool) {
        match self.up.zip(self.ground(from)) {
            Some((up, ground)) => {
                let ahead = self.ahead(&ground, up, from, wanted, Vec3::ZERO);
                (ahead.to, ahead.climbs)
            }
            None => (self.slide(from, wanted, Vec3::ZERO, None).to, false),
        }
    }

    /// Where it stands when it falls from `from`, `reach` metres at most, on something that it can
    /// walk on.
    pub(crate) fn lowered(&self, from: Vec3, reach: Real) -> Option<Vec3> {
        let start = self.around.pushed_out(from);
        if self.ground(start).is_some() {
            return Some(start);
        }
        let to = start - self.up? * self.around.cast(start, -self.up?, reach)?.free;
        self.ground(to).map(|_| to)
    }

    /// Whether nothing is nearer than `reach`, except flat ground under the feet.
    pub(crate) fn is_open(&self, at: Vec3, reach: Real) -> bool {
        let surfaces = self.around.surfaces(
            at,
            &self.around.near(at - Vec3::ONE * reach, Vec3::ONE * (reach * 2.0)),
            reach,
        );
        let mut others = surfaces.iter().filter(|it| {
            let is_flat = self.up.is_some_and(|up| it.normal.dot(up) >= 1.0 - PARALLEL);
            !is_flat || it.distance < SKIN / 2.0 || it.distance > SKIN * 2.0
        });
        others.next().is_none()
    }

    /// Whether there is ground under `to` at the height of the feet, or no gravity.
    pub(crate) fn is_level_at(&self, to: Vec3) -> bool {
        let Some(up) = self.up else { return true };
        let ray = rapier::Ray::new(vector(to), vector(-up));
        let hit = self.around.query.cast_ray(&ray, self.half_height + SKIN * 2.0, true);
        hit.is_some_and(|(_, distance)| distance >= self.half_height)
    }

    /// Whether there is ground under the middle of its feet, and not only under a side of them.
    /// `foot` is half of its width.
    pub(crate) fn is_safe_at(&self, at: Vec3, foot: Real) -> bool {
        let Some(up) = self.up else { return true };
        // On the steepest slope the middle of a round foot is this much over the ground.
        let over = foot * (self.flattest.recip() - 1.0) + SKIN * 4.0;
        let ball = rapier::Ball::new(foot.min(self.half_height) / 2.0);
        let options = ShapeCastOptions {
            max_time_of_impact: self.half_height + self.step + over,
            ..Default::default()
        };
        let from = Pose::from_parts(vector(at), self.around.rotation);
        self.around.query.cast_shape(&from, vector(-up), &ball, options).is_some()
    }

    pub(crate) fn step(&self) -> Real {
        self.step
    }

    pub(crate) fn up(&self) -> Option<Vec3> {
        self.up
    }

    pub(crate) fn half_height(&self) -> Real {
        self.half_height
    }

    /// How much lower the steepest slope is after `wanted` metres.
    fn lowest(&self, wanted: Vec3) -> Real {
        let steepest = (1.0 - self.flattest * self.flattest).sqrt() / self.flattest;
        (wanted.length() * steepest).min(self.half_height)
    }

    /// Up, ahead and down again; nothing when it does not end further than `level` on some ground.
    fn climb(&self, start: Vec3, wanted: Vec3, up: Vec3, level: &Slide) -> Option<Vec3> {
        let raised = self.around.cast(start, up, self.step).map_or(self.step, |hit| hit.free);
        let over = self.slide(start + up * raised, wanted, Vec3::ZERO, Some(up));
        let far = |to: Vec3| (to - start).dot(wanted);
        let nearer = far(level.to).max(0.0) * BETTER;
        if far(over.to) <= nearer {
            return None;
        }
        let ground = self.ground_within(over.to, raised + SKIN, start)?;
        // It may have lost the gap to what comes after the step, which was under it.
        let to = self.around.pushed_out(over.to - up * ground.free);
        // It may end lower, over the edge of a slope that goes down.
        ((to - start).dot(up) > -self.lowest(wanted) && far(to) > nearer).then_some(to)
    }

    /// Moves with what it stands on, which is not in the way: it moves too.
    fn carry(&self, from: Vec3, carried: Vec3, ground: &Surface) -> Vec3 {
        let Some(direction) = carried.try_normalize() else { return from };
        let length = carried.length();
        let body = self.around.query.colliders.get(ground.collider).and_then(Collider::parent);
        let filter = self.around.query.filter;
        let others = self.around.only(body.map_or(filter, |it| filter.exclude_rigid_body(it)));
        from + direction * others.cast(from, direction, length).map_or(length, |hit| hit.free)
    }

    /// How far the place that it stands on goes in this step.
    fn movement_of(&self, ground: &Surface, seconds: Real) -> Vec3 {
        let body = self.around.query.colliders.get(ground.collider).and_then(Collider::parent);
        let body = body.and_then(|body| self.around.query.bodies.get(body));
        body.filter(|body| body.is_moving()).map_or(Vec3::ZERO, |body| {
            let next = body.predict_position_using_velocity(seconds);
            let point = body.position().inverse_transform_point(vector(ground.point));
            moved(Vec3::ZERO, next.transform_point(point)) - ground.point
        })
    }

    /// Through the air, or anywhere without gravity.
    fn fly(&self, start: Vec3, velocity: Vec3, seconds: Real) -> Walked {
        let slide = self.slide(start, velocity * seconds, velocity, None);
        let mut left = slide.velocity;
        if let Some(up) = self.up.filter(|up| velocity.dot(*up) <= 0.0) {
            left = if self.ground(slide.to).is_some() {
                flat(if slide.is_blocked { left } else { velocity }, up)
            } else {
                self.landed(slide.to, left, up)
            };
        }
        Walked { to: slide.to, velocity: left, bumps: slide.bumps }
    }

    /// The velocity along the steep slopes that it reaches, even when it still has room to its gap:
    /// in the next step `down_the_slope` takes what falls on a slope as what slides down it.
    fn landed(&self, at: Vec3, velocity: Vec3, up: Vec3) -> Vec3 {
        let mut left = velocity;
        let mut met = Vec::new();
        // More than `touched`, because of rounding.
        let reached = self.around.surfaces(at, &self.around.near(at, Vec3::ZERO), SKIN * 2.5);
        for slope in reached.iter().filter(|it| self.is_steep(it.normal, up)) {
            let upright = self.wall(slope, left, false);
            for normal in upright.into_iter().chain([slope.normal]) {
                left = self.turned(left, normal, &met);
                met.push(normal);
            }
        }
        left
    }

    /// Goes from `from` as far as `movement` says, turned by each surface on the way. On
    /// some `floor`, given by its normal, it is not lifted by what is steep nor lowered by a ceiling.
    fn slide(&self, from: Vec3, movement: Vec3, velocity: Vec3, mut floor: Option<Vec3>) -> Slide {
        let mut slide = Slide { to: from, velocity, is_blocked: false, bumps: Vec::new() };
        let mut left = movement;
        let mut met: Vec<Vec3> = Vec::new();
        for _ in 0..MAX_TURNS {
            let Some(direction) = left.try_normalize() else { break };
            let Some(hit) = self.around.cast(slide.to, direction, left.length()) else {
                slide.to += left;
                break;
            };
            slide.to += direction * hit.free;
            left -= direction * hit.free;
            let is_ground = self.is_ground(hit.normal);
            slide.is_blocked |= !is_ground;
            let normal = self.wall(&hit, left, floor.is_some()).unwrap_or(hit.normal);
            slide.bumps.push(Bump { collider: hit.collider, direction: -normal, velocity });
            left = self.turned(left, normal, &met);
            slide.velocity = self.turned(slide.velocity, normal, &met);
            if let Some((up, normal)) = self.up.zip(floor) {
                let normal = if is_ground { hit.normal } else { normal };
                let is_under_a_ceiling = hit.normal.dot(up) <= -1.0 + PARALLEL;
                let ahead = flat(left, up);
                if is_under_a_ceiling || ahead.dot(movement) <= 0.0 {
                    break;
                }
                left = tilted(ahead, normal, up);
                floor = Some(normal);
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
            return tilted(flat(left, up), normal, up);
        }
        let slid = left - normal * left.dot(normal).min(0.0);
        let enters = |other: &&Vec3| slid.dot(**other) < -PARALLEL * slid.length();
        let Some(other) = met.iter().find(enters) else { return slid };
        let way = crease(normal, *other);
        way * left.dot(way)
    }

    /// A steep surface stops like a vertical wall when it would lift the character, and so does a
    /// ceiling that would push down one that walks.
    fn wall(&self, hit: &Surface, left: Vec3, walks: bool) -> Option<Vec3> {
        let up = self.up?;
        let is_steep = self.is_steep(hit.normal, up);
        let slid = left - hit.normal * left.dot(hit.normal);
        let lifts = is_steep && slid.dot(up) > left.dot(up).max(0.0);
        let lowers = walks && hit.normal.dot(up) < 0.0;
        if lifts || lowers { flat(hit.normal, up).try_normalize() } else { None }
    }
}

/// A movement `ahead` over ground that faces `normal`, as long seen from above.
fn tilted(ahead: Vec3, normal: Vec3, up: Vec3) -> Vec3 {
    ahead - up * (ahead.dot(normal) / normal.dot(up))
}

/// The part of `vector` that is not along `up`.
pub(crate) fn flat(vector: Vec3, up: Vec3) -> Vec3 {
    vector - up * vector.dot(up)
}
