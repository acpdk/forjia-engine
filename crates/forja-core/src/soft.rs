//! Cloth and hair: points joined by threads that fall, move with the wind and rest on things.
//!
//! They are part of the world, so `capture` shows any tick and the rules can ask how they are, but
//! they never push anything: a game plays the same without them unless its rules read them.

mod air;
mod cloth;
mod hair;
mod solids;
mod threads;

use std::collections::BTreeMap;

use forja_schema::{Wind, Worn};
use forja_work::each_in_parallel;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use self::air::Air;
use self::cloth::Sheet;
use self::hair::Hairdo;
use self::solids::Solids;
use self::threads::{Place, Threads};
use crate::Body;

/// Metres per second above which a thing did not move but appeared somewhere else, so that its
/// cloth and hair go with it instead of being pulled.
const JUMP: f32 = 100.0;

/// All the cloth and hair of the world.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SoftThings {
    /// Left out of the hash: it comes from the scene and never changes.
    #[serde(skip)]
    gravity: Vec3,
    things: BTreeMap<String, Soft>,
    /// Where each one worn is, seen from who wears it.
    worn: BTreeMap<String, (Worn, Place)>,
}

/// The cloth or the hair of one entity.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Soft {
    pattern: Pattern,
    /// Where its entity was.
    place: Place,
    threads: Threads,
}

/// How its points are joined.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
enum Pattern {
    Cloth(Sheet),
    Hair(Hairdo),
}

/// The cloth or the hair of an entity at one tick.
#[derive(Clone, Copy, Debug)]
pub struct SoftThing<'a> {
    /// Where its points are, in metres. Those of a cloth go row by row from the upper left corner,
    /// and those of hair lock by lock from the root to the end. The locks grow where
    /// [`Hair::roots`](forja_schema::Hair::roots) says.
    pub points: &'a [Vec3],
    /// Points in each row of the cloth, or in each lock of hair.
    pub row: usize,
    speeds: &'a [Vec3],
    pattern: &'a Pattern,
}

/// How a cloth or a hair is, in a few numbers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SoftReport {
    /// The lowest corner of the box around it, in metres.
    pub low: Vec3,
    /// The highest corner of that box.
    pub high: Vec3,
    /// Metres per second of the fastest of its points. Near 0 it is at rest.
    pub fastest: f32,
    /// How much longer than it should be its most pulled thread is: 0.05 is 5 %.
    pub stretch: f32,
}

impl SoftThing<'_> {
    /// The numbers that `run --entity` shows.
    pub fn report(&self) -> SoftReport {
        let first = self.points.first().copied().unwrap_or_default();
        SoftReport {
            low: self.points.iter().copied().fold(first, Vec3::min),
            high: self.points.iter().copied().fold(first, Vec3::max),
            fastest: self.speeds.iter().map(|it| it.length()).fold(0.0, f32::max),
            stretch: self.pattern.stretch(self.points),
        }
    }
}

impl Pattern {
    /// That of what an entity has now.
    fn of(body: &Body) -> Option<Self> {
        let cloth = body.cloth.as_ref().map(|cloth| Self::Cloth(Sheet::new(cloth, body.size)));
        cloth.or_else(|| Some(Self::Hair(Hairdo::new(body.hair.as_ref()?, body.size))))
    }

    fn count(&self) -> usize {
        match self {
            Self::Cloth(sheet) => sheet.count(),
            Self::Hair(hairdo) => hairdo.count(),
        }
    }

    fn stretch(&self, points: &[Vec3]) -> f32 {
        match self {
            Self::Cloth(sheet) => sheet.stretch(points),
            Self::Hair(hairdo) => hairdo.stretch(points),
        }
    }
}

impl SoftThings {
    pub(crate) fn new(gravity: Vec3) -> Self {
        Self { gravity, things: BTreeMap::new(), worn: BTreeMap::new() }
    }

    /// Goes on from a saved game. What has not as many points as it should is hung again.
    pub(crate) fn resume(&mut self, gravity: Vec3) {
        self.gravity = gravity;
        self.things.retain(|_, Soft { pattern, threads, .. }| {
            let count = pattern.count();
            threads.points.len() == count && threads.speeds.len() == count
        });
    }

    /// Without any the world has the hash that it had before there were any.
    pub(crate) fn is_empty(&self) -> bool {
        self.things.is_empty() && self.worn.is_empty()
    }

    pub(crate) fn get(&self, id: &str) -> Option<SoftThing<'_>> {
        let Soft { pattern, threads, .. } = self.things.get(id)?;
        let row = match pattern {
            Pattern::Cloth(sheet) => sheet.row(),
            Pattern::Hair(_) => hair::POINTS,
        };
        Some(SoftThing { points: &threads.points, speeds: &threads.speeds, row, pattern })
    }

    /// Notices what is new, before anything moves: what the rules gave cloth, hair or who wears it.
    pub(crate) fn start(&mut self, bodies: &BTreeMap<String, Body>) {
        self.worn.retain(|id, (worn, _)| {
            bodies.get(id).is_some_and(|body| body.worn.as_ref() == Some(worn))
        });
        for (id, body) in bodies {
            let Some(worn) = body.worn.as_ref().filter(|_| !self.worn.contains_key(id)) else {
                continue;
            };
            if let Some(wearer) = bodies.get(&worn.by) {
                let beside = Place::of(wearer).inside(&Place::of(body));
                self.worn.insert(id.clone(), (worn.clone(), beside));
            }
        }
        self.things.retain(|id, _| bodies.contains_key(id));
        for (id, body) in bodies {
            let Some(pattern) = Pattern::of(body) else {
                self.things.remove(id);
                continue;
            };
            if self.things.get(id).is_some_and(|it| it.pattern == pattern) {
                continue;
            }
            let place = Place::of(body);
            let threads = match (&pattern, &body.hair) {
                (Pattern::Hair(hairdo), Some(hair)) => hairdo.comb(&place, hair, self.gravity),
                (Pattern::Cloth(sheet), _) => sheet.hang(&place),
                (Pattern::Hair(_), None) => continue,
            };
            self.things.insert(id.clone(), Soft { pattern, place, threads });
        }
    }

    /// Puts what is worn beside who wears it.
    pub(crate) fn follow_wearers(&self, bodies: &mut BTreeMap<String, Body>) {
        for (id, (worn, beside)) in &self.worn {
            let Some(wearer) = bodies.get(&worn.by).map(Place::of) else { continue };
            if let Some(body) = bodies.get_mut(id) {
                let Place { position, rotation } = wearer.outside(beside);
                (body.position, body.rotation) = (position, rotation);
            }
        }
    }

    /// Ends `tick`, which lasts `seconds`, once everything has moved.
    pub(crate) fn advance(
        &mut self,
        (tick, seconds): (u64, f32),
        bodies: &mut BTreeMap<String, Body>,
        wind: Option<&Wind>,
    ) {
        self.follow_wearers(bodies);
        let air = Air::new(wind, tick as f64 * f64::from(seconds));
        let (gravity, bodies) = (self.gravity, &*bodies);
        // None of them pushes another one, so their order does not matter.
        each_in_parallel(self.things.iter_mut().collect(), |(id, soft)| {
            let Some(body) = bodies.get(id) else { return };
            soft.advance((id, body), seconds, (gravity, &air), bodies);
        });
    }
}

impl Soft {
    fn advance(
        &mut self,
        (id, body): (&str, &Body),
        seconds: f32,
        (gravity, air): (Vec3, &Air),
        bodies: &BTreeMap<String, Body>,
    ) {
        let now = Place::of(body);
        if !now.is_finite() {
            return;
        }
        let gone = now.position.distance(self.place.position);
        let has_jumped = gone > JUMP * seconds;
        let from = if has_jumped { now } else { self.place };
        if has_jumped {
            self.threads.carry(&self.place, &now);
        }
        let solids = Solids::near(&self.threads, seconds, bodies, |other, solid| {
            // A head is inside the body that wears its hair, which would push the hair away.
            let is_wearer = body.worn.as_ref().is_some_and(|worn| worn.by == other);
            other == id || solid.cloth.is_some() || (is_wearer && body.hair.is_some())
        });
        let way = (from, now);
        match (&self.pattern, &body.cloth, &body.hair) {
            (Pattern::Cloth(sheet), Some(cloth), _) => {
                sheet.advance(&mut self.threads, (cloth, way, seconds), (gravity, air), &solids);
            }
            (Pattern::Hair(hairdo), _, Some(hair)) => {
                hairdo.advance(&mut self.threads, (hair, way, seconds), (gravity, air), &solids);
            }
            _ => {}
        }
        self.place = now;
    }
}

impl Place {
    fn of(body: &Body) -> Self {
        Self { position: body.position, rotation: body.rotation }
    }

    /// Where `other` is, seen from this place.
    fn inside(&self, other: &Self) -> Self {
        let back: Quat = self.rotation.conjugate();
        Self {
            position: back * (other.position - self.position),
            rotation: (back * other.rotation).normalize(),
        }
    }

    /// Where something seen from this place is.
    fn outside(&self, beside: &Self) -> Self {
        Self {
            position: self.position + self.rotation * beside.position,
            rotation: (self.rotation * beside.rotation).normalize(),
        }
    }
}
