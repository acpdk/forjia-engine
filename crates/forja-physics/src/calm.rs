//! Lets what trembles in its place sleep. `super` is `flat` or `full`, as in `engine.rs`.
//!
//! Rapier puts to sleep at once all the things that touch each other, and only looks at how fast each
//! one goes. In a heap of a thousand pieces there is always one that trembles, a few millimetres back
//! and forth, so the heap would never sleep and would cost the same forever.

use std::collections::BTreeMap;

use glam::{Quat, Vec3};

use super::rapier::{PhysicsWorld, Real, RigidBodyActivation, RigidBodyHandle, RigidBodySet};

/// How often the place of something is remembered, in seconds.
const OFTEN: Real = 0.5;
/// How far its farthest point may go from the oldest of the last two places, in metres. That is
/// never faster than what Rapier takes for rest in one step.
const FAR: Real = 0.05;
/// How long it has to tremble, in seconds: what just began to move has not gone far yet.
const GRACE: Real = 1.0;
/// How many times faster than usual something may go and sleep, if it stays in its place.
const TREMBLING: Real = 10.0;
/// One in how many may still tremble when the others are ready to sleep.
const FEW: usize = 50;

/// What is remembered of one solid to know whether it only trembles.
#[derive(Clone)]
pub(crate) struct Calm {
    /// Where it was, up to once and up to twice `OFTEN` ago: the oldest first.
    before: [(Vec3, Quat); 2],
    /// For how long the last of them has been remembered.
    since: Real,
    /// For how long it has been too fast to sleep. It goes down slowly while it is not.
    restless: Real,
}

impl Calm {
    pub(crate) fn at(position: Vec3, rotation: Quat) -> Self {
        Self { before: [(position, rotation); 2], since: 0.0, restless: 0.0 }
    }

    /// Whether it trembles in its place, now that it is at `position`. Its farthest point is at
    /// `reach` metres from its centre.
    fn trembles(
        &mut self,
        (position, rotation): (Vec3, Quat),
        reach: Real,
        is_ready: bool,
        seconds: Real,
    ) -> bool {
        self.restless += if is_ready { -seconds / 4.0 } else { seconds };
        self.restless = self.restless.clamp(0.0, GRACE * 2.0);
        let [(place, angle), next] = self.before;
        // Twice the sine of half the angle: about the angle, and the same bits on every system.
        let turned = 2.0 * (rotation * angle.conjugate()).xyz().length() * reach;
        let stays = position.distance(place) + turned <= FAR;
        self.since += seconds;
        if self.since >= OFTEN {
            self.before = [next, (position, rotation)];
            self.since = 0.0;
        }
        stays && self.restless >= GRACE
    }
}

/// What the solids that touch each other, which only sleep together, say about it.
#[derive(Default)]
struct Votes {
    all: usize,
    /// Those that only tremble.
    trembling: Vec<RigidBodyHandle>,
    /// Whether any of them goes somewhere.
    moves: bool,
}

/// The votes of one step, by the group that Rapier has each solid in.
#[derive(Default)]
pub(crate) struct Ballot(BTreeMap<u32, Votes>);

impl Ballot {
    /// Asks something awake, which was told to be at `place`.
    pub(crate) fn ask(
        &mut self,
        world: &mut PhysicsWorld,
        handle: RigidBodyHandle,
        calm: &mut Calm,
        place: (Vec3, Quat),
        reach: Real,
    ) {
        let seconds = world.integration_parameters.dt;
        let Some(body) = world.bodies.get_mut(handle).filter(|it| it.is_dynamic()) else { return };
        let is_ready = body.activation().is_eligible_for_sleep();
        let trembles = calm.trembles(place, reach, is_ready, seconds);
        body.activation_mut().normalized_linear_threshold = threshold(trembles);
        // Rapier has this for tests, and only promises that it is equal for what sleeps together.
        let Some(group) = world.islands.persistent_island_of(&world.bodies, handle) else { return };
        let votes = self.0.entry(group).or_default();
        votes.all = votes.all.saturating_add(1);
        if !is_ready && trembles {
            votes.trembling.push(handle);
        }
        votes.moves |= !is_ready && !trembles;
    }

    /// Where nearly all are ready to sleep and nothing goes anywhere, the others sleep too.
    pub(crate) fn count(self, bodies: &mut RigidBodySet) {
        for votes in self.0.into_values() {
            if votes.moves || votes.trembling.len().saturating_mul(FEW) > votes.all {
                continue;
            }
            for handle in votes.trembling {
                let Some(body) = bodies.get_mut(handle) else { continue };
                let activation = body.activation_mut();
                activation.time_since_can_sleep = activation.time_until_sleep;
            }
        }
    }
}

/// The speed under which Rapier takes something for rest.
fn threshold(trembles: bool) -> Real {
    let usual = RigidBodyActivation::default_normalized_linear_threshold();
    if trembles { usual * TREMBLING } else { usual }
}
