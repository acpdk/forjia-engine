//! What is around a character: how far it can go one way, and what it touches. `super` is `flat` or
//! `full`, as in `engine.rs`.

use glam::Vec3;

use super::parry::bounding_volume::BoundingVolume;
use super::parry::query::{DefaultQueryDispatcher, PersistentQueryDispatcher};
use super::rapier::{
    ColliderHandle, ContactManifold, Pose, QueryFilter, QueryFilterFlags, QueryPipeline, Real,
    Rotation, Shape, Vector,
};
use super::{moved, touch_mesh, vector};

/// The gap that a character leaves to everything, in metres, so that rounding never puts it inside.
pub(crate) const SKIN: Real = 0.005;
/// A movement that comes nearer to a surface than this share of its length is not along it.
pub(crate) const PARALLEL: Real = 1e-4;

/// What a character touches or meets.
#[derive(Clone, Copy)]
pub(crate) struct Surface {
    pub(crate) collider: ColliderHandle,
    /// The way it faces, towards the character. Of the ground, the one of its face even when the
    /// character is on its edge.
    pub(crate) normal: Vec3,
    /// How far the character goes until the gap.
    pub(crate) free: Real,
    /// From the character, less than 0 when it is inside.
    pub(crate) distance: Real,
    pub(crate) point: Vec3,
}

/// The shape of a character among the solids.
#[derive(Clone, Copy)]
pub(crate) struct Surroundings<'a> {
    pub(crate) query: QueryPipeline<'a>,
    pub(crate) shape: &'a dyn Shape,
    pub(crate) rotation: Rotation,
}

impl<'a> Surroundings<'a> {
    /// The same with only some of the solids.
    pub(crate) fn only(&self, filter: QueryFilter<'a>) -> Self {
        Self { query: self.query.with_filter(filter), ..*self }
    }

    /// The first surface on the way, and how far the character goes until the gap. Each surface is a
    /// plane that keeps the two things apart, so going as far as the nearest one allows, again and
    /// again, never enters anything.
    pub(crate) fn cast(&self, from: Vec3, direction: Vec3, length: Real) -> Option<Surface> {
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
    pub(crate) fn near(&self, from: Vec3, movement: Vec3) -> Vec<ColliderHandle> {
        let around = |at| self.shape.compute_aabb(&Pose::from_parts(vector(at), self.rotation));
        let space = around(from).merged(&around(from + movement)).loosened(SKIN);
        let mut found: Vec<_> =
            self.query.intersect_aabb_conservative(space).map(|(handle, _)| handle).collect();
        // The order of the tree depends on what moved before.
        found.sort_unstable_by_key(|handle| handle.into_raw_parts());
        found
    }

    /// The planes between the character and what is `near`, up to `reach` away. The
    /// normals of the contacts of Parry 0.31 are right here; its shape casts, distances and closest
    /// points are sometimes millimetres wrong, more than the gap.
    pub(crate) fn surfaces(&self, at: Vec3, near: &[ColliderHandle], reach: Real) -> Vec<Surface> {
        let place = Pose::from_parts(vector(at), self.rotation);
        let mut found = Vec::new();
        let mut manifolds: Vec<ContactManifold> = Vec::new();
        for collider in near {
            let Some(other) = self.query.colliders.get(*collider) else { continue };
            manifolds.clear();
            let between = place.inv_mul(other.position());
            // Every shape of the engine is known.
            if let Some(mesh) = other.shape().as_trimesh() {
                touch_mesh(mesh, (&between, self.shape), reach, &mut manifolds);
            } else if DefaultQueryDispatcher
                .contact_manifolds(
                    &between,
                    self.shape,
                    other.shape(),
                    reach,
                    &mut manifolds,
                    &mut None,
                )
                .is_err()
            {
                continue;
            }
            for manifold in &manifolds {
                let normal = -moved(Vec3::ZERO, place.transform_vector(manifold.local_n1));
                let nearest = self.nearest(manifold, &between, other.shape());
                let nearest = nearest.filter(|(distance, _)| *distance <= reach);
                found.extend(nearest.map(|(distance, point)| Surface {
                    collider: *collider,
                    normal,
                    free: 0.0,
                    distance,
                    point: moved(Vec3::ZERO, place.transform_point(point)) - normal * distance,
                }));
            }
        }
        found
    }

    /// How far apart the plane of `contact` keeps the two things, and the point of the character
    /// nearest to it. The points of a contact are only where the sides of the two face each other,
    /// so there may be none, or something nearer beside them.
    fn nearest(
        &self,
        contact: &ContactManifold,
        between: &Pose,
        other: &dyn Shape,
    ) -> Option<(Real, Vector)> {
        /// An angle that no normal is exact to: over a long floor it adds up to centimetres.
        const EXACT: Real = 1e-4;
        if contact.local_n1.length_squared() == 0.0 {
            return None;
        }
        let triangle = other.as_trimesh().map(|it| it.triangle(contact.subshape2));
        let other = triangle.as_ref().map_or(other, |it| it as &dyn Shape);
        let parts = other.as_compound().map(|it| it.shapes());
        let part = parts.and_then(|it| it.get(usize::try_from(contact.subshape2).ok()?));
        let (between, other) = match part {
            // `place` and then `between`.
            Some((place, shape)) => (between.inverse().inv_mul(place), &**shape),
            None => (*between, other),
        };
        let way = moved(Vec3::ZERO, contact.local_n1);
        let own = self.shape.as_support_map()?.local_support_point(contact.local_n1);
        let theirs = other.as_support_map()?.support_point(&between, vector(-way));
        let between = moved(Vec3::ZERO, theirs) - moved(Vec3::ZERO, own);
        let apart = between.dot(way);
        let nearest = contact.points.iter().min_by(|one, other| one.dist.total_cmp(&other.dist));
        let Some(nearest) = nearest else { return Some((apart, own)) };
        let is_exact = nearest.dist - apart <= between.length() * EXACT;
        Some((if is_exact { nearest.dist } else { apart }, nearest.local_p1))
    }

    /// Where it has its gap again, after something moved into it or a rule put it there. What the
    /// rules move never pushes it into something fixed, and a dynamic thing does not push it.
    pub(crate) fn pushed_out(&self, from: Vec3) -> Vec3 {
        let only = |flags| {
            let filter = self.query.filter;
            self.only(QueryFilter { flags: filter.flags | flags, ..filter })
        };
        let fixed = only(QueryFilterFlags::ONLY_FIXED);
        let pushed = only(QueryFilterFlags::ONLY_KINEMATIC).out_of_all(from);
        let push = pushed - from;
        let at = match push.try_normalize() {
            Some(direction) => {
                let free = fixed.cast(from, direction, push.length()).map(|hit| hit.free);
                free.map_or(pushed, |free| from + direction * free)
            }
            None => from,
        };
        fixed.out_of_all(at)
    }

    fn out_of_all(&self, from: Vec3) -> Vec3 {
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
