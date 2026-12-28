//! What cloth and hair rest on: the shapes of the entities with physics.

use std::collections::BTreeMap;

use forja_schema::Shape;
use glam::{Quat, Vec3};

use super::threads::Threads;
use crate::Body;

/// Metres between a surface and what rests on it, so that it is not seen through it.
pub(super) const GAP: f32 = 0.012;
/// How much of what presses keeps it from sliding.
const FRICTION: f32 = 0.4;

/// The things near a cloth or a hair.
pub(super) struct Solids(Vec<Thing>);

struct Thing {
    shape: Shape,
    middle: Vec3,
    rotation: Quat,
    half: Vec3,
    velocity: Vec3,
    spin: Vec3,
}

impl Solids {
    /// Those that `threads` may reach in the next `seconds`, but not the ones `left_out`.
    pub(super) fn near(
        threads: &Threads,
        seconds: f32,
        bodies: &BTreeMap<String, Body>,
        left_out: impl Fn(&str, &Body) -> bool,
    ) -> Self {
        let (middle, radius) = threads.ball();
        let reach = radius + GAP + threads.fastest() * seconds;
        let is_near = |(id, body): &(&String, &Body)| {
            let stops = body.physics.as_ref().is_some_and(|it| !it.sensor) && body.map.is_none();
            let gone = body.velocity.length() * seconds;
            let far = reach + body.size.length() / 2.0 + gone;
            stops && body.position.distance(middle) <= far && !left_out(id, body)
        };
        let thing = |(_, body): (&String, &Body)| Thing {
            shape: body.shape,
            middle: body.position,
            rotation: body.rotation,
            half: body.size / 2.0,
            velocity: body.velocity,
            spin: body.spin,
        };
        Self(bodies.iter().filter(is_near).map(thing).collect())
    }

    pub(super) fn none() -> Self {
        Self(Vec::new())
    }

    /// Where a point that was at `before` and wanted to go to `point` in `seconds` may be.
    pub(super) fn push(&self, before: Vec3, point: Vec3, seconds: f32) -> Vec3 {
        self.0.iter().fold(point, |point, thing| {
            let Some((outside, normal)) = thing.push(point) else { return point };
            let pressed = outside.distance(point);
            // It is carried by what it rests on.
            let carried = (thing.velocity + thing.spin.cross(point - thing.middle)) * seconds;
            let step = outside - before - carried;
            let along = step - normal * step.dot(normal);
            let slid = along.length();
            if slid <= f32::MIN_POSITIVE {
                return outside;
            }
            outside - along * (FRICTION * pressed / slid).min(1.0)
        })
    }
}

impl Thing {
    /// The nearest place outside, and where its surface looks there. Nothing for a point outside.
    fn push(&self, point: Vec3) -> Option<(Vec3, Vec3)> {
        let at = self.rotation.conjugate() * (point - self.middle);
        let (outside, normal) = match self.shape {
            Shape::Box => out_of_box(at, self.half + GAP)?,
            Shape::Ball => out_of_ball(at, Vec3::ZERO, self.half.x + GAP)?,
            Shape::Capsule => {
                let side = (self.half.y - self.half.x).max(0.0);
                let nearest = Vec3::new(0.0, at.y.clamp(-side, side), 0.0);
                out_of_ball(at, nearest, self.half.x + GAP)?
            }
        };
        Some((self.middle + self.rotation * outside, self.rotation * normal))
    }
}

fn out_of_box(at: Vec3, half: Vec3) -> Option<(Vec3, Vec3)> {
    let left = half - at.abs();
    if !left.cmpgt(Vec3::ZERO).all() {
        return None;
    }
    let axis = if left.x <= left.y && left.x <= left.z {
        Vec3::X
    } else if left.y <= left.z {
        Vec3::Y
    } else {
        Vec3::Z
    };
    let normal = axis * at.dot(axis).signum();
    Some((at + normal * left.dot(axis), normal))
}

fn out_of_ball(at: Vec3, middle: Vec3, radius: f32) -> Option<(Vec3, Vec3)> {
    let away = at - middle;
    if away.length_squared() >= radius * radius {
        return None;
    }
    let normal = away.normalize_or(Vec3::Y);
    Some((middle + normal * radius, normal))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(shape: Shape, half: Vec3) -> Thing {
        let rotation = Quat::from_rotation_z(0.5);
        let middle = Vec3::new(1.0, 2.0, 3.0);
        Thing { shape, middle, rotation, half, velocity: Vec3::ZERO, spin: Vec3::ZERO }
    }

    #[test]
    fn what_is_inside_goes_to_the_nearest_side() {
        let half = Vec3::new(1.0, 2.0, 1.0);
        for (shape, inside, outside) in [
            (Shape::Box, [0.9, 1.0, 0.2], [1.0 + GAP, 1.0, 0.2]),
            (Shape::Box, [-0.1, -1.9, 0.2], [-0.1, -2.0 - GAP, 0.2]),
            (Shape::Ball, [0.5, 0.0, 0.0], [1.0 + GAP, 0.0, 0.0]),
            (Shape::Capsule, [0.0, 0.7, -0.5], [0.0, 0.7, -1.0 - GAP]),
            (Shape::Capsule, [0.0, 1.5, 0.0], [0.0, 2.0 + GAP, 0.0]),
        ] {
            let thing = thing(shape, half);
            let place = |at: [f32; 3]| thing.middle + thing.rotation * Vec3::from(at);
            let (found, _) = thing.push(place(inside)).unwrap();
            assert!(found.distance(place(outside)) < 1e-5, "{shape:?} {inside:?}: {found}");
            assert!(thing.push(place([1.2, 2.2, 0.0])).is_none(), "{shape:?}");
        }
    }

    #[test]
    fn what_rests_goes_with_what_carries_it_and_slides_when_pushed_hard() {
        let velocity = Vec3::new(2.0, 0.0, 0.0);
        let floor = Thing { velocity, rotation: Quat::IDENTITY, ..thing(Shape::Box, Vec3::ONE) };
        let solids = Solids(vec![floor]);
        let on_top = Vec3::new(1.0, 3.0 + GAP, 3.0);
        let pressed = on_top - Vec3::Y * 0.05;
        // In a tenth of a second the floor goes 2 centimetres, all of which friction can give.
        let carried = solids.push(on_top, pressed, 0.01);
        assert!(carried.distance(on_top + Vec3::X * 0.02) < 1e-5, "{carried}");
        let slid = solids.push(on_top, pressed + Vec3::Z * 0.5, 0.01);
        assert!(slid.z > 3.4, "{slid}");
    }
}
