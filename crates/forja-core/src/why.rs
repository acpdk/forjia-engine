//! Experiment: why something happened in a play. Nothing is kept while a game is played. To answer,
//! the play is repeated from its inputs with notes of which line changed what, and then single ticks
//! are played again with one thing changed: what makes the result different is a cause.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, missing_docs)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};

use forja_schema::{InputFrame, InputLog};
use serde_json::{Map, Value, json};

use crate::watched::{Line, Note};
use crate::{Body, Game, Input, Levels, Simulation, Status, World};

/// Something that can change: `state.caught`, `guard.position`, or an entity as a whole.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    State(String),
    Field(String, String),
    Entity(String),
}

pub enum Question {
    /// Why the game ended as it did, or did not end as it should.
    Status(Option<Status>),
    Event { kind: String, entity: Option<String> },
    Value(Key),
}

/// Changes of one thing by one line, tick after tick and all alike.
#[derive(Clone, Debug)]
pub struct Change {
    pub key: Key,
    pub line: String,
    pub first: u64,
    pub last: u64,
    pub old: Value,
    pub new: Value,
    /// When its line ran in the first tick.
    order: u64,
    /// How far a number went from `old`.
    far: f64,
    step: Option<Vec<f64>>,
}

/// The notes of a whole play.
#[derive(Default)]
pub struct History {
    pub changes: Vec<Change>,
    of: BTreeMap<Key, Vec<usize>>,
}

pub struct Answer {
    pub links: Vec<Value>,
    /// Ticks played again with something changed.
    pub trials: u32,
    pub changes: usize,
    /// Single ticks that did not give the same again when nothing was changed. Must be 0.
    pub unfaithful: u32,
}

#[derive(Clone, Debug)]
enum What {
    Put(Key, Value),
    Remove(Vec<String>),
    /// Puts back all that ever changed in some entities.
    Undo(Vec<(Key, Value)>),
    Release(String),
    Clock,
    Dice,
}

/// One cause: the change behind it, or the text for something that has none.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Cause {
    Change(usize),
    SameTick(usize),
    Known(String),
}

/// When something is changed to try it.
#[derive(Clone, Copy, PartialEq)]
enum When {
    /// Before the rules of the tick.
    Rules,
    /// Between the rules and the physics.
    Physics,
    /// After the tick, for what only reads the world.
    After,
}

const AXES: [&str; 3] = ["x", "y", "z"];
const PHYSICS: &str = "the physics";
const DEPTH: usize = 4;
const KEPT_WORLDS: u64 = 32;
const MAX_LINKS: usize = 12;

impl History {
    fn add(&mut self, tick: u64, key: Key, (line, order): (&str, u64), old: Value, new: Value) {
        let step = numbers(&old).zip(numbers(&new)).map(|(old, new)| {
            new.iter().zip(&old).map(|(new, old)| new - old).collect::<Vec<_>>()
        });
        let of = self.of.entry(key.clone()).or_default();
        if let Some(change) = of.last().map(|it| &mut self.changes[*it])
            && change.line == line
            && change.last + 1 >= tick
            && alike(change.step.as_deref(), step.as_deref())
        {
            change.far = change.far.max(distance(&change.old, &new));
            (change.last, change.new, change.step) = (tick, new, step);
            return;
        }
        of.push(self.changes.len());
        let (line, far) = (line.to_string(), distance(&old, &new));
        self.changes.push(Change { key, line, order, far, first: tick, last: tick, old, new, step });
    }

    fn compare(&mut self, tick: u64, id: &str, line: (&str, u64), old: Option<&Body>, new: Option<&Body>) {
        match (old, new) {
            (Some(old), Some(new)) if old != new => {
                let (old, new) = (fields(old), fields(new));
                let names: BTreeSet<_> = old.keys().chain(new.keys()).collect();
                for name in names {
                    let of = |fields: &Map<String, Value>| fields.get(name).cloned().unwrap_or_default();
                    if of(&old) != of(&new) {
                        let key = Key::Field(id.to_string(), name.clone());
                        self.add(tick, key, line, of(&old), of(&new));
                    }
                }
            }
            (None, Some(_)) => {
                self.add(tick, Key::Entity(id.to_string()), line, json!("absent"), json!("present"));
            }
            (Some(_), None) => {
                self.add(tick, Key::Entity(id.to_string()), line, json!("present"), json!("absent"));
            }
            _ => {}
        }
    }

    /// The last change of `key` that began before `tick`.
    fn before(&self, key: &Key, tick: u64) -> Option<usize> {
        let of = self.of.get(key)?;
        of.iter().rev().copied().find(|it| self.changes[*it].first < tick && self.changes[*it].far > 0.01)
    }

    /// Bytes that it takes, about.
    pub fn bytes(&self) -> usize {
        let of = |it: &Change| {
            size_of::<Change>() + it.line.len() + 24 + it.old.to_string().len() + it.new.to_string().len()
        };
        self.changes.iter().map(of).sum()
    }
}

fn numbers(value: &Value) -> Option<Vec<f64>> {
    match value {
        Value::Number(it) => Some(vec![it.as_f64()?]),
        Value::Array(all) if !all.is_empty() => all.iter().map(Value::as_f64).collect(),
        _ => None,
    }
}

/// Between two numbers or places; what is not a number is far from everything.
fn distance(one: &Value, other: &Value) -> f64 {
    match (numbers(one), numbers(other)) {
        (Some(one), Some(other)) if one.len() == other.len() => {
            one.iter().zip(&other).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
        }
        _ => f64::INFINITY,
    }
}

/// Whether two ticks changed something in about the same way.
fn alike(one: Option<&[f64]>, other: Option<&[f64]>) -> bool {
    let Some((one, other)) = one.zip(other) else { return false };
    let far = one.iter().zip(other).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    let size = one.iter().chain(other).fold(0.0_f64, |size, it| size.max(it.abs()));
    far <= size * 0.5 || far < 1e-3
}

fn same(one: &Value, other: &Value) -> bool {
    match (numbers(one), numbers(other)) {
        (Some(one), Some(other)) if one.len() == other.len() => {
            one.iter().zip(&other).all(|(a, b)| (a - b).abs() <= 1e-5 * (1.0 + a.abs()))
        }
        _ => one == other,
    }
}

/// The fields of an entity, and each of its `values` as `values.name`.
fn fields(body: &Body) -> Map<String, Value> {
    let Ok(Value::Object(mut all)) = serde_json::to_value(body) else { return Map::new() };
    if let Some(Value::Object(values)) = all.remove("values") {
        all.extend(values.into_iter().map(|(name, value)| (format!("values.{name}"), value)));
    }
    // The rules may write one axis and the physics another.
    for name in ["position", "velocity"] {
        if let Some(Value::Array(axes)) = all.remove(name) {
            all.extend(AXES.iter().zip(axes).map(|(axis, it)| (format!("{name}.{axis}"), it)));
        }
    }
    all
}

fn state_fields(state: Value) -> Map<String, Value> {
    match state {
        Value::Object(all) => all,
        whole => Map::from_iter([(String::new(), whole)]),
    }
}

fn name_of((line, _): Line) -> String {
    let file = line.file().rsplit('/').next().unwrap_or_default();
    format!("{file}:{}", line.line())
}

fn value_of<S: serde::Serialize>(world: &World<S>, key: &Key) -> Value {
    match key {
        Key::State(name) => serde_json::to_value(&world.state)
            .ok()
            .and_then(|it| state_fields(it).get(name).cloned())
            .unwrap_or_default(),
        Key::Field(id, name) => {
            world.bodies.get(id).and_then(|it| fields(it).get(name).cloned()).unwrap_or_default()
        }
        Key::Entity(id) => json!(if world.bodies.contains_key(id) { "present" } else { "absent" }),
    }
}

/// Repeats one play to ask about it.
pub struct Asker<'a, G: Game> {
    game: &'a G,
    levels: Levels<'a>,
    inputs: &'a InputLog,
    history: History,
    kept: BTreeMap<u64, World<G::State>>,
    end: u64,
    events: Vec<(u64, String, String)>,
    trials: std::cell::Cell<u32>,
    unfaithful: u32,
}

type Seen<'f, G> = &'f dyn Fn(&World<<G as Game>::State>) -> Value;

impl<'a, G: Game> Asker<'a, G> {
    /// Plays everything once, with notes.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, inputs: &'a InputLog) -> Self {
        let levels = levels.into();
        let mut asker = Self {
            game,
            levels,
            inputs,
            history: History::default(),
            kept: BTreeMap::new(),
            end: 0,
            events: Vec::new(),
            trials: Default::default(),
            unfaithful: 0,
        };
        let mut play = Simulation::new(game, levels);
        play.world.bodies.watch();
        play.world.state.watch();
        let mut state = serde_json::to_value(&play.world.state).unwrap_or_default();
        let mut known: BTreeMap<String, Body> = BTreeMap::clone(&play.world.bodies);
        let every = (inputs.ticks / KEPT_WORLDS).max(1);
        for tick in 0..inputs.ticks {
            if tick.is_multiple_of(every)
                && let Some(world) = play.world.fork()
            {
                asker.kept.insert(tick, world);
            }
            if !play.step(&Input::from(&inputs.at(tick))) {
                break;
            }
            asker.end = tick + 1;
            asker.note_tick(&mut play.world, &mut known, &mut state);
            let new = play.world.new_events();
            asker.events.extend(new.map(|it| (it.tick, it.kind.to_string(), it.entity.clone())));
        }
        asker
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    fn note_tick(
        &mut self,
        world: &mut World<G::State>,
        known: &mut BTreeMap<String, Body>,
        state: &mut Value,
    ) {
        let tick = self.end;
        let history = &mut self.history;
        let mut lines: BTreeMap<String, (String, u64)> = BTreeMap::new();
        let mut line_of_all = ("the engine".to_string(), 0);
        let mut see = |id: &str, now: Option<&Body>, line: &(String, u64)| {
            history.compare(tick, id, (&line.0, line.1), known.get(id), now);
            match now {
                Some(now) if known.get(id) != Some(now) => _ = known.insert(id.to_string(), now.clone()),
                None => _ = known.remove(id),
                _ => {}
            }
            known.len()
        };
        let mut ids: BTreeSet<String> = world.bodies.keys().cloned().collect();
        let mut all = |map: &BTreeMap<String, Body>, lines: &BTreeMap<String, (String, u64)>, other: &(String, u64),
                       see: &mut dyn FnMut(&str, Option<&Body>, &(String, u64)) -> usize| {
            ids.extend(map.keys().cloned());
            for id in &ids {
                see(id, map.get(id), lines.get(id).unwrap_or(other));
            }
        };
        for note in world.bodies.take_notes() {
            match note {
                Note::One(line, id, now) => {
                    see(&id, now.as_deref(), lines.get(&id).unwrap_or(&line_of_all));
                    lines.insert(id, (name_of(line), line.1));
                }
                Note::All(line, map) => {
                    all(&map, &lines, &line_of_all, &mut see);
                    lines.clear();
                    line_of_all = (name_of(line), line.1);
                }
                Note::Physics(map) => {
                    all(&map, &lines, &line_of_all, &mut see);
                    lines.clear();
                    line_of_all = ("the physics".to_string(), u64::MAX);
                }
            }
        }
        all(&world.bodies, &lines, &line_of_all, &mut see);

        let mut notes = world.state.take_notes().into_iter().peekable();
        while let Some((line, old)) = notes.next() {
            let new = match notes.peek() {
                Some((_, next)) => next.clone(),
                None => serde_json::to_value(&world.state).unwrap_or_default(),
            };
            if old != new {
                let (old, new) = (state_fields(old), state_fields(new));
                for (name, value) in &new {
                    let before = old.get(name).cloned().unwrap_or_default();
                    if before != *value {
                        let key = Key::State(name.clone());
                        self.history.add(tick, key, (&name_of(line), line.1), before, value.clone());
                    }
                }
            }
        }
        *state = Value::Null;
    }

    fn world_at(&self, tick: u64) -> Option<World<G::State>> {
        let (from, world) = self.kept.range(..=tick).next_back()?;
        let mut play = self.simulation(world.fork()?);
        for tick in *from..tick {
            play.step(&Input::from(&self.inputs.at(tick)));
        }
        Some(play.world)
    }

    fn simulation(&self, world: World<G::State>) -> Simulation<'a, G> {
        Simulation { game: self.game, levels: self.levels, world }
    }

    fn change(&self, world: &mut World<G::State>, input: &mut InputFrame, what: &What) {
        match what {
            What::Put(Key::State(name), value) => {
                let mut state = serde_json::to_value(&world.state).unwrap_or_default();
                match &mut state {
                    Value::Object(all) => _ = all.insert(name.clone(), value.clone()),
                    whole => *whole = value.clone(),
                }
                if let Ok(state) = serde_json::from_value(state) {
                    *world.state.unwatched() = state;
                }
            }
            What::Put(Key::Field(id, name), value) => {
                let Some(body) = world.bodies.unwatched().get_mut(id) else { return };
                let Ok(mut all) = serde_json::to_value(&*body) else { return };
                match name.split_once('.') {
                    Some(("values", name)) => all["values"][name] = value.clone(),
                    Some((name, axis)) => {
                        let axis = AXES.iter().position(|it| *it == axis).unwrap_or_default();
                        all[name][axis] = value.clone();
                    }
                    None => all[name] = value.clone(),
                }
                if let Ok(changed) = serde_json::from_value(all) {
                    *body = changed;
                }
            }
            What::Put(Key::Entity(_), _) => {}
            What::Undo(all) => {
                for (key, value) in all {
                    self.change(world, input, &What::Put(key.clone(), value.clone()));
                }
            }
            What::Remove(ids) => {
                ids.iter().for_each(|id| _ = world.bodies.unwatched().remove(id));
            }
            What::Release(name) => {
                input.actions.remove(name);
                input.axes.remove(name);
            }
            What::Clock => world.tick = world.tick.wrapping_sub(1),
            What::Dice => _ = world.random_u32(),
        }
    }

    /// What `seen` says after `tick` when `what` is different before it, or after it when `after`.
    fn try_out(
        &self,
        before: &World<G::State>,
        tick: u64,
        what: Option<&What>,
        when: When,
        seen: Seen<G>,
    ) -> Option<Value> {
        self.trials.set(self.trials.get() + 1);
        let world = before.fork()?;
        let mut play = self.simulation(world);
        let mut input = self.inputs.at(tick - 1);
        let work = || {
            if let Some(what) = what.filter(|_| when != When::Physics) {
                self.change(&mut play.world, &mut input, what);
            }
            if when == When::After {
                return Some(seen(&play.world));
            }
            let goes_on = play.step_with(&Input::from(&input), |world| {
                if let Some(what) = what.filter(|_| when == When::Physics) {
                    self.change(world, &mut InputFrame::default(), what);
                }
            });
            goes_on.then(|| seen(&play.world))
        };
        catch_unwind(AssertUnwindSafe(work)).unwrap_or(None)
    }

    /// The entities that make a difference when `without` takes something of them away.
    fn entities(
        &self,
        ids: &[String],
        without: &dyn Fn(&[String]) -> What,
        differs: &dyn Fn(&What) -> bool,
        found: &mut Vec<String>,
    ) {
        if ids.is_empty() || !differs(&without(ids)) {
            return;
        }
        if let [one] = ids {
            found.push(one.clone());
            return;
        }
        let (one, other) = ids.split_at(ids.len() / 2);
        self.entities(one, without, differs, found);
        self.entities(other, without, differs, found);
    }

    /// What `seen` depends on in one tick. With `after`, `seen` only reads the world that the tick left.
    fn causes(&mut self, seen: Seen<G>, tick: u64, own: Option<&Key>, when: When) -> BTreeSet<Cause> {
        let after = when == When::After;
        let mut found = BTreeSet::new();
        // The world whose changes are tried: before the tick, or after it.
        let Some(before) = self.world_at(if after { tick } else { tick - 1 }) else { return found };
        let limit = if when == When::Rules { tick } else { tick + 1 };
        let Some(real) = self.try_out(&before, tick, None, when, seen) else { return found };
        if self.world_at(tick).is_some_and(|world| !same(&seen(&world), &real)) {
            self.unfaithful += 1;
        }
        let differs = |what: &What| {
            self.try_out(&before, tick, Some(what), when, seen).is_some_and(|it| !same(&it, &real))
        };
        let own_entity = match own {
            Some(Key::Field(id, _) | Key::Entity(id)) => Some(id.clone()),
            _ => None,
        };

        let ids: Vec<_> =
            before.bodies.keys().filter(|id| Some(*id) != own_entity.as_ref()).cloned().collect();
        let mut involved = Vec::new();
        self.entities(&ids, &|ids| What::Remove(ids.to_vec()), &differs, &mut involved);
        // Some rules say the same of one that is gone, so what changed in them is also put back.
        let undo = |ids: &[String]| {
            let keys = self.history.of.keys().filter(|key| match key {
                Key::Field(id, _) => ids.contains(id),
                _ => false,
            });
            let old = keys.filter_map(|key| {
                let change = &self.history.changes[self.history.before(key, limit)?];
                (when != When::Physics || change.line != PHYSICS || change.first < tick)
                    .then(|| (key.clone(), change.old.clone()))
            });
            What::Undo(old.collect())
        };
        self.entities(&ids, &undo, &differs, &mut involved);
        involved.sort();
        involved.dedup();
        for id in involved.iter().chain(&own_entity) {
            let Some(body) = before.bodies.get(id) else { continue };
            let mut explained = false;
            for (name, value) in fields(body) {
                let key = Key::Field(id.clone(), name.clone());
                if Some(&key) == own {
                    continue;
                }
                let change = self.history.before(&key, limit);
                if when == When::Physics
                    && change.is_some_and(|it| {
                        self.history.changes[it].line == PHYSICS && self.history.changes[it].first >= tick
                    })
                {
                    continue;
                }
                if change.is_some() {
                    // The last change may be too small to matter: go back a few.
                    let mut limit = limit;
                    for _ in 0..DEPTH {
                        let Some(change) = self.history.before(&key, limit) else { break };
                        let it = &self.history.changes[change];
                        if differs(&What::Put(key.clone(), it.old.clone())) {
                            found.insert(Cause::Change(change));
                            explained = true;
                            break;
                        }
                        limit = it.first;
                    }
                } else if name == "size" || name.starts_with("values.") {
                    let Some(all) = numbers(&value) else { continue };
                    let half: Vec<_> = all.iter().map(|it| it / 2.0).collect();
                    let half = if value.is_array() { json!(half) } else { json!(half[0]) };
                    if differs(&What::Put(key, half)) {
                        found.insert(Cause::Known(format!("{id}.{name} = {} (scene)", short(&value))));
                        explained = true;
                    }
                }
            }
            if !explained && Some(id) != own_entity.as_ref() {
                found.insert(match self.history.before(&Key::Entity(id.clone()), limit) {
                    Some(change) => Cause::Change(change),
                    None => {
                        let at = short(&json!(body.position));
                        Cause::Known(format!("{id} is there, at {at}"))
                    }
                });
            }
        }
        let state = state_fields(serde_json::to_value(&before.state).unwrap_or_default());
        for name in state.keys() {
            let key = Key::State(name.clone());
            if Some(&key) != own
                && let Some(change) = self.history.before(&key, limit)
                && differs(&What::Put(key, self.history.changes[change].old.clone()))
            {
                found.insert(Cause::Change(change));
            }
        }
        if when == When::Rules {
            let input = self.inputs.at(tick - 1);
            for name in input.actions.iter().chain(input.axes.keys()) {
                if differs(&What::Release(name.clone())) {
                    let span = self.inputs.spans.iter().find(|it| {
                        it.from < tick && tick <= it.to
                            && (it.actions.contains(name) || it.axes.contains_key(name))
                    });
                    let (from, to) = span.map_or((tick - 1, tick), |it| (it.from, it.to));
                    found.insert(Cause::Known(format!("input `{name}` held in ticks {from}-{to}")));
                }
            }
            let begins = own.is_none_or(|key| {
                self.history.of[key].iter().any(|it| self.history.changes[*it].first == tick)
            });
            if begins && differs(&What::Dice) {
                found.insert(Cause::Known(format!("a random number in tick {tick}")));
            }
            if begins && differs(&What::Clock) {
                found.insert(Cause::Known(format!("the clock reached tick {tick}")));
            }
        }
        found
    }

    pub fn ask(&mut self, question: &Question) -> Answer {
        let game = self.game;
        let mut links = Vec::new();
        let mut waiting = VecDeque::new();
        let status_of = move |world: &World<G::State>| json!(game.status(world));
        let mut root = |asker: &mut Self, what: String, causes: BTreeSet<Cause>, tick: u64| {
            links.push(json!({ "tick": tick, "what": what, "because": asker.texts(&causes) }));
            waiting.extend(causes);
        };
        match question {
            Question::Status(wanted) => {
                let end = self.end;
                let status = self.world_at(end).map(|it| game.status(&it));
                let what = format!("status is {}", short(&json!(status)));
                if wanted.is_some() && *wanted != status && status != Some(Status::Lost) {
                    let causes = self.blockers(&json!(wanted));
                    root(self, format!("{what}, not {}", short(&json!(wanted))), causes, end);
                } else {
                    let causes = self.causes(&status_of, end, None, When::After);
                    root(self, what, causes, end);
                }
            }
            Question::Event { kind, entity } => {
                let is_it = |it: &&(u64, String, String)| {
                    it.1 == *kind && entity.as_ref().is_none_or(|id| *id == it.2)
                };
                match self.events.iter().find(is_it).cloned() {
                    None => root(self, format!("{kind} never happened"), BTreeSet::new(), self.end),
                    Some((tick, kind, id)) => {
                        let seen = |world: &World<G::State>| {
                            json!(world.new_events().any(|it| it.kind == kind && it.entity == id))
                        };
                        let causes = self.causes(&seen, tick, None, When::Rules);
                        root(self, format!("{kind} of {id}"), causes, tick);
                    }
                }
            }
            Question::Value(Key::Field(id, name)) if name == "position" || name == "velocity" => {
                for axis in AXES {
                    let key = Key::Field(id.clone(), format!("{name}.{axis}"));
                    waiting.extend(self.history.before(&key, u64::MAX).map(Cause::Change));
                }
            }
            Question::Value(key) => match self.history.before(key, u64::MAX) {
                None => {
                    let now = self.world_at(self.end).map(|it| value_of(&it, key));
                    let what = format!("{} = {}: no line ever changed it", text(key), short(&json!(now)));
                    root(self, what, BTreeSet::new(), self.end);
                }
                Some(change) => waiting.push_back(Cause::Change(change)),
            },
        }
        let mut done = BTreeSet::new();
        while let Some(cause) = waiting.pop_front() {
            let (Cause::Change(index) | Cause::SameTick(index)) = cause else { continue };
            if links.len() >= MAX_LINKS || !done.insert(index) {
                continue;
            }
            let change = self.history.changes[index].clone();
            let key = change.key.clone();
            let seen = move |world: &World<G::State>| value_of(world, &key);
            let when = if change.line == PHYSICS { When::Physics } else { When::Rules };
            let mut causes = self.causes(&seen, change.first, Some(&change.key), when);
            if change.last > change.first {
                let later = self.causes(&seen, change.first + 1, Some(&change.key), when);
                causes.extend(later);
            }
            // What changed first in the same tick cannot be tried alone.
            for (other, it) in self.history.changes.iter().enumerate() {
                let is_whole = matches!((&it.key, &change.key), (Key::Entity(_), Key::Entity(_)));
                if it.first == change.first
                    && it.order < change.order
                    && change.line != PHYSICS
                    && !is_whole
                    && !causes.contains(&Cause::Change(other))
                {
                    causes.insert(Cause::SameTick(other));
                }
            }
            causes.remove(&Cause::Change(index));
            let times = self.history.of[&change.key].len();
            let mut link = json!({
                "ticks": if change.first == change.last { json!(change.first) } else { json!([change.first, change.last]) },
                "what": format!("{}: {} -> {}", text(&change.key), short(&change.old), short(&change.new)),
                "line": change.line,
                "because": self.texts(&causes),
            });
            if times > 1 {
                link["changes_of_it"] = json!(times);
            }
            links.push(link);
            // Those that were tried go first.
            waiting.extend(causes);
        }
        let (trials, changes) = (self.trials.get(), self.history.changes.len());
        Answer { links, trials, changes, unfaithful: self.unfaithful }
    }

    /// The fewest entities without which the game would be as `wanted`.
    fn blockers(&mut self, wanted: &Value) -> BTreeSet<Cause> {
        let end = self.end;
        let Some(world) = self.world_at(end) else { return BTreeSet::new() };
        let game = self.game;
        let seen = move |world: &World<G::State>| json!(game.status(world));
        let works = |ids: &[String]| {
            self.try_out(&world, end, Some(&What::Remove(ids.to_vec())), When::After, &seen)
                .is_some_and(|it| same(&it, wanted))
        };
        let mut ids: Vec<String> = world.bodies.keys().cloned().collect();
        if !works(&ids) {
            let none = "taking away entities does not give it: something that has to happen did not";
            return [Cause::Known(none.to_string())].into();
        }
        let mut size = ids.len() / 2;
        while size > 0 {
            let mut at = 0;
            while at < ids.len() {
                let mut fewer = ids.clone();
                fewer.drain(at..(at + size).min(ids.len()));
                if works(&fewer) { ids = fewer } else { at += size }
            }
            size /= 2;
        }
        let known = ids.iter().map(|id| {
            let mut events: BTreeMap<&str, u32> = BTreeMap::new();
            self.events.iter().filter(|it| it.2 == *id).for_each(|it| *events.entry(&it.1).or_default() += 1);
            let at = short(&json!(world.bodies.get(id).map(|it| it.position)));
            let events: Vec<_> = events.iter().map(|(kind, times)| format!("{kind} x{times}")).collect();
            Cause::Known(format!("{id} is still there, at {at}, events: [{}]", events.join(", ")))
        });
        known.collect()
    }

    fn texts(&self, causes: &BTreeSet<Cause>) -> Vec<String> {
        let of = |index: usize| {
            let it = &self.history.changes[index];
            format!("{} ({}, tick {})", text(&it.key), it.line, it.first)
        };
        let texts = causes.iter().map(|cause| match cause {
            Cause::Change(index) => of(*index),
            Cause::SameTick(index) => format!("maybe {}", of(*index)),
            Cause::Known(text) => text.clone(),
        });
        texts.collect()
    }
}

fn text(key: &Key) -> String {
    match key {
        Key::State(name) => format!("state.{name}"),
        Key::Field(id, name) => format!("{id}.{name}"),
        Key::Entity(id) => id.clone(),
    }
}

fn short(value: &Value) -> String {
    let round = |it: f64| format!("{}", (it * 100.0).round() / 100.0);
    match (value, numbers(value)) {
        (Value::Array(_), Some(all)) => {
            format!("[{}]", all.into_iter().map(round).collect::<Vec<_>>().join(", "))
        }
        (_, Some(all)) => round(all[0]),
        _ => value.to_string().chars().take(80).collect(),
    }
}
