use std::collections::{BTreeMap, VecDeque};

use forja_schema::Water;
use glam::{Mat3, Vec3};
use serde::{Deserialize, Serialize};

use crate::Body;

/// Seconds that a ripple is seen.
const LIFE: f32 = 5.0;
/// Ripples at the same time; the oldest go first.
const MOST: usize = 256;
/// A thing leaves a ripple each time that it goes this part of its radius, and at least so many
/// metres.
const STEP: f32 = 0.4;
const LEAST_STEP: f32 = 0.06;
/// Metres per second at which a thing makes the highest ripples, and how high they are for its radius.
const FASTEST: f32 = 3.0;
const HIGHEST: f32 = 0.3;
/// Slower things leave the water as it is.
const SLOWEST: f32 = 0.03;

/// A ring that spreads over the water from where something moved it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ripple {
    /// The tick in which it starts.
    pub tick: u64,
    /// Its middle then, at the height of the still water, in metres.
    pub position: Vec3,
    /// Metres per second that the water takes it along.
    pub flow: Vec3,
    /// Radius of what moved the water, in metres.
    pub radius: f32,
    /// How high it is at the start, in metres.
    pub height: f32,
}

/// A thing over, in or under some water.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Known {
    /// Where it was after the last tick.
    position: Vec3,
    /// Whether it crossed the surface.
    crosses: bool,
    /// How far it has gone through the water since its last ripple, and the seconds that it took.
    gone: f32,
    seconds: f32,
}

/// What moves the water. The rules never see it, and only the picture depends on it.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Ripples {
    pub(crate) all: VecDeque<Ripple>,
    known: BTreeMap<String, Known>,
}

/// The water of an entity.
struct Pool {
    position: Vec3,
    half: Vec3,
    /// From the level to its box.
    turn: Mat3,
    flow: Vec3,
}

impl Pool {
    fn new(body: &Body, water: &Water) -> Self {
        let [x, z] = water.flow;
        let turn = Mat3::from_quat(body.rotation).transpose();
        Self { position: body.position, half: body.size / 2.0, turn, flow: Vec3::new(x, 0.0, z) }
    }

    /// How high a place is over the surface; nothing when it is out of the sides.
    fn height_of(&self, place: Vec3) -> Option<f32> {
        let inner = self.turn * (place - self.position);
        let is_in = inner.x.abs() <= self.half.x && inner.z.abs() <= self.half.z;
        is_in.then_some(inner.y - self.half.y)
    }
}

/// Half of the box around a turned one.
fn reach_of(body: &Body) -> Vec3 {
    let turn = Mat3::from_quat(body.rotation);
    let half = body.size.abs() / 2.0;
    turn.x_axis.abs() * half.x + turn.y_axis.abs() * half.y + turn.z_axis.abs() * half.z
}

/// Whether it is drawn as a thing that can move water. One with a model may carry a lamp too.
fn is_solid(body: &Body) -> bool {
    let is_only_light_or_smoke =
        body.emitter.is_some() || body.lamp.is_some() || body.smoke.is_some();
    let has_picture = body.sprite.is_some() || body.puppet.is_some();
    let has_shape = body.model.is_some() || body.piece.is_some() || has_picture;
    (has_shape || !is_only_light_or_smoke)
        && body.water.is_none()
        && body.map.is_none()
        && !body.room
}

impl Ripples {
    pub(crate) fn is_empty(&self) -> bool {
        self.all.is_empty() && self.known.is_empty()
    }

    /// Leaves out what a saved game could not have had.
    pub(crate) fn resume(mut self, tick: u64) -> Self {
        let is_right = |it: &Ripple| {
            let numbers = it.position.is_finite() && it.flow.is_finite() && it.height.is_finite();
            numbers && it.radius.is_finite() && it.radius > 0.0 && it.tick <= tick
        };
        self.all.retain(is_right);
        self.all.truncate(MOST);
        self
    }

    pub(crate) fn add(&mut self, ripple: Ripple) {
        if self.all.len() >= MOST {
            self.all.pop_front();
        }
        self.all.push_back(ripple);
    }

    /// Adds what moved in the water during the tick that ended in `tick`, and forgets old ripples.
    pub(crate) fn record(&mut self, tick: u64, seconds: f32, bodies: &BTreeMap<String, Body>) {
        let waters = bodies.values().filter_map(|body| Some(Pool::new(body, body.water.as_ref()?)));
        let pools: Vec<Pool> = waters.collect();
        if pools.is_empty() {
            *self = Self::default();
            return;
        }
        let is_seen = |it: &Ripple| tick.saturating_sub(it.tick) as f32 * seconds <= LIFE;
        self.all.retain(is_seen);
        let pool_of = |body: &Body| {
            let is_near = |it| Some((it, Pool::height_of(it, body.position)?));
            is_solid(body).then(|| pools.iter().find_map(is_near)).flatten()
        };
        self.known.retain(|id, _| bodies.get(id).is_some_and(|it| pool_of(it).is_some()));
        for (id, body) in bodies {
            let Some((pool, height)) = pool_of(body) else { continue };
            let reach = reach_of(body);
            let position = body.position;
            let Some(known) = self.known.get_mut(id) else {
                let crosses = height.abs() <= reach.y;
                let known = Known { position, crosses, gone: 0.0, seconds: 0.0 };
                self.known.insert(id.clone(), known);
                continue;
            };
            let moved = position - known.position;
            known.position = position;
            // Also what goes through the surface in one tick.
            let before = height - moved.y;
            let crosses =
                height.min(before) - reach.y <= 0.0 && height.max(before) + reach.y >= 0.0;
            let is_new = crosses && !known.crosses;
            known.crosses = crosses;
            if !crosses || seconds <= 0.0 {
                (known.gone, known.seconds) = (0.0, 0.0);
                continue;
            }
            known.gone += (moved - pool.flow * seconds).length();
            known.seconds += seconds;
            let radius = ((reach.x + reach.z) / 2.0).max(0.01);
            let speed = known.gone / known.seconds;
            let has_gone = known.gone >= (radius * STEP).max(LEAST_STEP);
            let ripple = Ripple {
                tick,
                position: position - Vec3::Y * height,
                flow: pool.flow,
                radius,
                height: radius.min(1.0) * HIGHEST * (speed / FASTEST).min(1.0),
            };
            // After a second, what it moved before is still again.
            if has_gone || is_new || known.seconds > 1.0 {
                (known.gone, known.seconds) = (0.0, 0.0);
            }
            if speed >= SLOWEST && (has_gone || is_new) {
                self.add(ripple);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f32 = 0.1;

    fn bodies(speed: f32) -> BTreeMap<String, Body> {
        let size = Vec3::new(20.0, 2.0, 40.0);
        let mut water: Water = serde_json::from_str("{}").unwrap();
        water.flow = [0.0, speed];
        let lake = Body { position: -Vec3::Y, size, water: Some(water), ..Body::default() };
        let ball = Body { position: Vec3::Y * 3.0, size: Vec3::ONE, ..Body::default() };
        [("lake".to_string(), lake), ("ball".to_string(), ball)].into()
    }

    /// Ripples after the ball goes through `places`.
    fn after(speed: f32, places: &[Vec3]) -> Vec<Ripple> {
        let (mut bodies, mut ripples) = (bodies(speed), Ripples::default());
        for (tick, place) in (0..).zip(places) {
            bodies.get_mut("ball").unwrap().position = *place;
            ripples.record(tick, TICK, &bodies);
        }
        ripples.all.into_iter().collect()
    }

    #[test]
    fn what_falls_or_goes_through_the_water_moves_it_and_what_is_still_does_not() {
        let place = |x, y| Vec3::new(x, y, 0.0);
        let falls = after(0.0, &[place(1.0, 3.0), place(1.0, 1.5), place(1.0, 0.2)]);
        assert_eq!(falls.len(), 1);
        assert_eq!(falls[0].tick, 2);
        assert!(falls[0].position.distance(place(1.0, 0.0)) < 0.001);
        let swims: Vec<_> = (0_u8..20).map(|it| place(f32::from(it) * 0.1, 0.0)).collect();
        let found = after(0.0, &swims);
        assert!((6..=10).contains(&found.len()), "{found:?}");
        assert!(found.iter().all(|it| it.height < falls[0].height));
        for still in [place(1.0, 0.0), place(1.0, 3.0), place(1.0, -1.4), place(11.0, 0.0)] {
            assert_eq!(after(0.0, &[still; 20]), []);
        }
        let above: Vec<_> = (0_u8..20).map(|it| place(f32::from(it) * 0.1, 1.0)).collect();
        assert_eq!(after(0.0, &above), []);
    }

    #[test]
    fn what_goes_with_a_river_leaves_no_ripples_and_a_stone_in_it_does() {
        let along: Vec<_> = (0_u8..20).map(|it| Vec3::Z * f32::from(it) * TICK).collect();
        assert_eq!(after(1.0, &along), []);
        let stone = after(1.0, &[Vec3::ZERO; 20]);
        assert!(stone.len() > 5 && stone[0].flow == Vec3::Z, "{stone:?}");
    }

    #[test]
    fn ripples_end_and_are_never_too_many() {
        let mut bodies = bodies(0.0);
        let mut ripples = Ripples::default();
        for tick in 0..2000_u16 {
            bodies.get_mut("ball").unwrap().position = Vec3::X * f32::from(tick % 2) * 3.0;
            ripples.record(tick.into(), 0.001, &bodies);
        }
        assert_eq!(ripples.all.len(), MOST);
        ripples.record(2000 + 6000, 0.001, &bodies);
        assert!(ripples.all.is_empty());
        bodies.remove("lake");
        ripples.record(8001, 0.001, &bodies);
        assert!(ripples.is_empty());
    }
}
