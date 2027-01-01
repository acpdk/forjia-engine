use std::collections::BTreeMap;
use std::sync::Arc;

use forja_core::{Body, Vec3, World};
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::apart::messages::{News, Number, Told};
use crate::apart::motion::Motion;
use crate::apart::{BELIEVED, allowed_error, is_scenery};
use crate::messages::read;
use crate::ticks_in;

/// What a server says that is still is put back when it is this many times farther away than it may be.
const LOST: f32 = 3.0;
/// More than what any entity or state of a game for many should take.
const MOST_BYTES: usize = 4 * 1024 * 1024;

/// What the servers said of the things that are theirs.
pub(super) struct Heard {
    /// By the server that tells it and its number there.
    things: Vec<BTreeMap<Number, Thing>>,
    /// Who told of each, and last who told it last.
    tellers: BTreeMap<String, Vec<(usize, Number)>>,
    /// What only the rules of this computer put there, and since when.
    strange: BTreeMap<String, u64>,
    /// What is no more.
    ended: Vec<String>,
    /// As in the scene.
    start: Arc<BTreeMap<String, Body>>,
}

/// What is known of one thing.
#[derive(Default)]
struct Thing {
    version: u32,
    parts: Vec<Option<Vec<u8>>>,
    /// The last version of which nothing was missing.
    whole: u32,
    id: Option<String>,
    /// Nothing when the rules removed it from the scene.
    body: Option<Body>,
    /// The last that was told.
    motion: Option<Motion>,
    /// After which tick it was there.
    told_at: u64,
    /// Whether that was told after the last that was played.
    is_new: bool,
    /// From which version on it is of this server.
    yours: Option<u32>,
}

/// What a piece of news changed.
pub(super) enum Heeded {
    Nothing,
    /// Who tells it has this.
    Has(String),
    /// From now on this is of this server.
    Yours(String, Option<Box<Body>>),
}

impl Heard {
    /// Of `servers` that share a scene.
    pub(super) fn new(servers: usize, start: Arc<BTreeMap<String, Body>>) -> Self {
        Self {
            things: (0..servers).map(|_| BTreeMap::new()).collect(),
            tellers: BTreeMap::new(),
            strange: BTreeMap::new(),
            ended: Vec::new(),
            start,
        }
    }

    /// Whether a server said that it has it.
    pub(super) fn has(&self, id: &str) -> bool {
        self.tellers.contains_key(id)
    }

    /// Takes what `server` said `seconds` ago, with the places told from `origin`.
    pub(super) fn take(
        &mut self,
        server: usize,
        news: News,
        origin: [i32; 3],
        seconds: f32,
    ) -> Heeded {
        let Some(things) = self.things.get_mut(server) else { return Heeded::Nothing };
        match news {
            News::Moves(number, motion) => {
                let thing = things.entry(number).or_default();
                thing.motion = Some(motion.back_from(origin).later(seconds));
                thing.is_new = true;
                Heeded::Nothing
            }
            News::Is { number, version, place, of, bytes } => {
                let thing = things.entry(number).or_default();
                let Some(whole) = thing.part((version, place, of), bytes) else {
                    return Heeded::Nothing;
                };
                let Some(Told { id, changes }) = unpack(&whole) else { return Heeded::Nothing };
                let base = self.start.get(&id).cloned().unwrap_or_default();
                thing.body = changes.and_then(|changes| with_changes(&base, &changes));
                thing.is_new = true;
                thing.whole = version;
                thing.id = Some(id.clone());
                let given = thing.given();
                if thing.yours.is_some() {
                    return given;
                }
                let tellers = self.tellers.entry(id.clone()).or_default();
                tellers.retain(|it| *it != (server, number));
                tellers.push((server, number));
                Heeded::Has(id)
            }
            News::Yours(number, version, motion) => {
                let thing = things.entry(number).or_default();
                if thing.yours.is_some() {
                    return Heeded::Nothing;
                }
                thing.motion = Some(motion.back_from(origin).later(seconds));
                thing.yours = Some(version);
                let (id, given) = (thing.id.clone(), thing.given());
                if let Some(id) = id {
                    self.forget(server, number, &id);
                }
                given
            }
            News::Gone(number, goes_on) => {
                let id = things.remove(&number).and_then(|thing| thing.id);
                if let Some(id) = id
                    && self.forget(server, number, &id)
                    && !goes_on
                {
                    self.ended.push(id);
                }
                Heeded::Nothing
            }
            News::Does(..) | News::Lives(..) | News::At(_) | News::Grown(..) => Heeded::Nothing,
        }
    }

    /// Notes that `server` no longer tells of it. Returns whether it did and nobody else does.
    fn forget(&mut self, server: usize, number: Number, id: &str) -> bool {
        let Some(tellers) = self.tellers.get_mut(id) else { return false };
        let before = tellers.len();
        tellers.retain(|it| *it != (server, number));
        if let Some((server, number)) = tellers.last() {
            let thing = self.things.get_mut(*server).and_then(|it| it.get_mut(number));
            thing.into_iter().for_each(|thing| thing.is_new = true);
            return false;
        }
        self.tellers.remove(id);
        before > 0
    }

    /// Forgets all that `server` said.
    pub(super) fn forget_all(&mut self, server: usize) {
        let things = self.things.get_mut(server).map(std::mem::take).unwrap_or_default();
        for (number, thing) in things {
            if let Some(id) = thing.id {
                self.forget(server, number, &id);
            }
        }
    }

    /// What only `server` had, as it was after `tick` ticks. It is forgotten, with all that it said.
    pub(super) fn inherit(
        &mut self,
        server: usize,
        (tick, tick_seconds): (u64, f32),
    ) -> Vec<(String, Option<Body>)> {
        let things = self.things.get(server).into_iter().flat_map(BTreeMap::values);
        let left = things.filter_map(|thing| {
            let id = thing.id.clone()?;
            let is_only = self.tellers.get(&id)?.iter().all(|(teller, _)| *teller == server);
            let passed = tick.saturating_sub(thing.told_at) as f32 * tick_seconds;
            let body = thing.body.clone().zip(thing.motion).map(|(mut body, motion)| {
                motion.later(passed).put(&mut body);
                body
            });
            // What is not whole yet is as good as lost.
            (is_only && (body.is_some() || thing.body.is_none())).then_some((id, body))
        });
        let left = left.collect();
        self.forget_all(server);
        left
    }

    /// Makes `world` as the servers said that it is after `tick` ticks. What is `mine` stays as it is. `far` says how
    /// far something is from where it matters, and what is farther than `sight` is kept apart from the game.
    pub(super) fn put<S>(
        &mut self,
        world: &mut World<S>,
        (tick, ticks_per_second): (u64, u32),
        mine: impl Fn(&str) -> bool,
        (far, sight): (impl Fn(&Body) -> f32, f32),
    ) {
        for id in self.ended.drain(..).filter(|id| !mine(id)) {
            world.bodies.remove(&id);
        }
        for (id, tellers) in self.tellers.iter().filter(|(id, _)| !mine(id)) {
            let Some((server, number)) = tellers.last() else { continue };
            let thing = self.things.get_mut(*server).and_then(|it| it.get_mut(number));
            let now = (tick, ticks_per_second);
            thing.into_iter().for_each(|thing| thing.put(id, world, now, (&far, sight)));
        }
        let is_strange = |id: &String| {
            !self.tellers.contains_key(id)
                && !self.start.get(id).is_some_and(is_scenery)
                && !mine(id)
        };
        self.strange.retain(|id, _| world.bodies.contains_key(id) && is_strange(id));
        for id in world.bodies.keys().filter(|id| is_strange(id)) {
            self.strange.entry(id.clone()).or_insert(tick);
        }
        let longest = ticks_in(BELIEVED, ticks_per_second);
        world.bodies.retain(|id, _| {
            self.strange.get(id).is_none_or(|since| tick.saturating_sub(*since) < longest)
        });
    }
}

impl Thing {
    /// Takes one part, and gives the whole when none is missing.
    fn part(&mut self, (version, place, of): (u32, u16, u16), bytes: Vec<u8>) -> Option<Vec<u8>> {
        whole_of(&mut self.version, &mut self.parts, (version, place, of), bytes)
    }

    /// What it is, if it is of this server and nothing is missing.
    fn given(&self) -> Heeded {
        match (&self.id, self.yours) {
            (Some(id), Some(version)) if self.whole >= version => {
                let mut body = self.body.clone();
                if let Some((body, motion)) = body.as_mut().zip(self.motion) {
                    motion.put(body);
                }
                Heeded::Yours(id.clone(), body.map(Box::new))
            }
            _ => Heeded::Nothing,
        }
    }

    /// Puts it in `world` as it was told, and where it was told if that is new.
    fn put<S>(
        &mut self,
        id: &str,
        world: &mut World<S>,
        (tick, ticks_per_second): (u64, u32),
        (far, sight): (&impl Fn(&Body) -> f32, f32),
    ) {
        let Some(body) = &self.body else {
            world.bodies.remove(id);
            return;
        };
        let is_new = std::mem::take(&mut self.is_new);
        if is_new {
            self.told_at = tick;
        }
        let there = world.bodies.get_mut(id);
        // The rules here may have removed it, but the server did not.
        let Some(motion) = self.motion else { return };
        let passed = tick.saturating_sub(self.told_at) as f32 / ticks_per_second as f32;
        let motion = motion.later(if is_new { 0.0 } else { passed });
        let mut body = body.clone();
        body.position = motion.place();
        if far(&body) > sight {
            world.bodies.remove(id);
            return;
        }
        match there {
            Some(there) => {
                // The server would have said that it moved.
                let is_lost = || {
                    let error = there.position.distance(motion.place());
                    let rests = there.velocity == Vec3::ZERO && there.spin == Vec3::ZERO;
                    let allowed = if rests { 0.002 } else { allowed_error(far(there)) * LOST };
                    motion.is_still() && error > allowed
                };
                if is_new || is_lost() {
                    motion.put(there);
                }
                body.position = there.position;
                body.rotation = there.rotation;
                body.velocity = there.velocity;
                body.spin = there.spin;
                *there = body;
            }
            None => {
                motion.put(&mut body);
                world.bodies.insert(id.to_string(), body);
            }
        }
    }
}

/// Takes one part of a `version` that has `of`, and gives the whole when none is missing.
pub(super) fn whole_of(
    last: &mut u32,
    parts: &mut Vec<Option<Vec<u8>>>,
    (version, place, of): (u32, u16, u16),
    bytes: Vec<u8>,
) -> Option<Vec<u8>> {
    if version > *last {
        *last = version;
        *parts = vec![None; of.into()];
    }
    if version == *last
        && let Some(part) = parts.get_mut(usize::from(place))
    {
        *part = Some(bytes);
    }
    let whole: Option<Vec<Vec<u8>>> = parts.iter().cloned().collect();
    let whole = whole.filter(|_| version == *last && !parts.is_empty())?;
    parts.clear();
    Some(whole.concat())
}

pub(super) fn unpack<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    read(&decompress_to_vec_with_limit(bytes, MOST_BYTES).ok()?).ok()
}

/// `base` with the fields that `changes`, which is JSON, says.
pub(super) fn with_changes<T: Serialize + DeserializeOwned>(base: &T, changes: &str) -> Option<T> {
    let Ok(Value::Object(changes)) = serde_json::from_str(changes) else { return None };
    let mut whole = serde_json::to_value(base).ok()?;
    let fields = whole.as_object_mut()?;
    for (name, value) in changes {
        match value {
            Value::Null => drop(fields.remove(&name)),
            value => drop(fields.insert(name, value)),
        }
    }
    serde_json::from_value(whole).ok()
}
