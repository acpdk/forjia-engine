use forja_physics::{Hit, Physics};
use forja_pieces::{Cell, Cut, Piece};
use forja_schema::{EntityPhysics, MIN_SOLID_SIZE, Motion, Shape};
use glam::Vec3;
use rand_core::Rng;
use serde::Serialize;

use crate::{Body, World};

/// The share of the speed of a hit that throws the pieces away from it.
const THROWN: f32 = 0.25;

impl<S: Serialize> World<S> {
    /// Breaks the entity `id`, if it has [`Body::breaks`], and gives the ids of its pieces. It is
    /// removed, with the event `broke`, and each piece is a new entity that goes on with its
    /// movement. `point` is where it was hit, in metres of the level: pieces are smaller there.
    ///
    /// The pieces are dynamic and have a [`Body::piece`], but not the tags and values of the whole.
    /// To throw them, for an explosion, change their velocity.
    pub fn break_apart(&mut self, id: &str, point: Option<Vec3>) -> Vec<String> {
        self.break_by(id, point, None)
    }

    /// Breaks what got a hit as strong as its [`Breaks::hit_speed`](forja_schema::Breaks).
    pub(crate) fn break_what_was_hit(&mut self) {
        let Some(physics) = &self.physics else { return };
        let hits = self.bodies.iter().filter_map(|(id, body)| {
            let speed = body.breaks.as_ref()?.hit_speed?;
            let mut hit = physics.hit(id)?;
            if physics.is_flat() {
                hit.point.z = body.position.z;
            }
            (hit.strength >= speed).then(|| (id.clone(), hit))
        });
        for (id, hit) in hits.collect::<Vec<_>>() {
            self.break_by(&id, Some(hit.point), Some(&hit));
        }
    }

    /// Removes the pieces whose time ends within `seconds`.
    pub(crate) fn remove_old_pieces(&mut self, seconds: f32) {
        self.bodies.retain(|_, body| {
            let left = body.piece.as_mut().and_then(|piece| piece.seconds_left.as_mut());
            left.is_none_or(|left| {
                *left -= seconds;
                *left > 0.0
            })
        });
    }

    fn break_by(&mut self, id: &str, point: Option<Vec3>, hit: Option<&Hit>) -> Vec<String> {
        let Some(breaks) = self.bodies.get(id).and_then(|body| body.breaks.clone()) else {
            return Vec::new();
        };
        self.emit("broke", id);
        let Some(whole) = self.bodies.remove(id) else { return Vec::new() };
        if let Some(hit) = hit.filter(|_| !is_free(&whole))
            && let Some(by) = self.bodies.get_mut(&hit.by).filter(|it| is_free(it))
        {
            // It hit something that nothing moves, which now gives way.
            by.velocity += hit.push;
        }
        let is_flat = self.physics.as_ref().is_some_and(Physics::is_flat);
        let mut size = whole.size;
        if is_flat && whole.shape == Shape::Box {
            // The depth only changes the picture, so the cuts do not know it.
            size.z = size.x.min(size.y);
        }
        let cut = Cut {
            shape: whole.shape,
            size,
            is_flat,
            pieces: breaks.pieces,
            seed: self.random.next_u32(),
            hit: point
                .map(|point| whole.rotation.conjugate() * (point - whole.position))
                .filter(|it| it.is_finite()),
        };
        let mut ids = Vec::new();
        for (number, cell) in (0..).zip(cut.shared_cells().iter()) {
            let piece = Piece { cut, number, seconds_left: breaks.lasts };
            let Some(body) = cell.as_ref().and_then(|it| piece_of(&whole, piece, it, hit)) else {
                continue;
            };
            // The rules may have an entity with that name, or give a new one the name of the whole.
            let mut names = (number..).map(|number| format!("{id}-piece-{number}"));
            let Some(name) = names.find(|name| !self.bodies.contains_key(name)) else { continue };
            self.bodies.insert(name.clone(), body);
            ids.push(name);
        }
        ids
    }
}

/// Whether hits move it.
fn is_free(body: &Body) -> bool {
    body.physics.as_ref().is_some_and(|it| it.motion == Motion::Dynamic)
}

fn piece_of(whole: &Body, piece: Piece, cell: &Cell, hit: Option<&Hit>) -> Option<Body> {
    let [low, high] = cell.bounds()?;
    let offset = whole.rotation * cell.middle()?;
    let position = whole.position + offset;
    let mut size = (high - low).max(Vec3::splat(MIN_SOLID_SIZE));
    if piece.cut.is_flat && whole.shape == Shape::Box {
        size.z = whole.size.z;
    }
    let mut velocity = whole.velocity + whole.spin.cross(offset);
    if let Some(hit) = hit {
        // The physics already gave the push to what is free.
        velocity += if is_free(whole) { Vec3::ZERO } else { hit.push };
        let away = (position - hit.point).normalize_or_zero();
        velocity += away * hit.push.length().min(hit.speed) * THROWN;
    }
    let physics = whole.physics.as_ref().map(|it| EntityPhysics {
        motion: Motion::Dynamic,
        sensor: false,
        turns: true,
        fast: false,
        drops: false,
        character: None,
        ..it.clone()
    });
    Some(Body {
        position,
        rotation: whole.rotation,
        size,
        color: whole.color,
        velocity,
        spin: whole.spin,
        physics,
        piece: Some(piece),
        ..Body::default()
    })
}
