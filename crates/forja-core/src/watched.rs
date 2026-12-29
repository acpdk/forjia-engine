//! The entities and the state of a game, which can say which line of the rules changed them.
//!
//! Only `why` turns the notes on, in a play that it repeats. Otherwise a change costs one test of
//! an `Option`, and nothing is kept.

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::panic::Location;

use forja_schema::unique_names;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Body;

thread_local! {
    /// Which note came first, also between the entities and the state.
    static ORDER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn next_order() -> u64 {
    ORDER.with(|it| it.replace(it.get().wrapping_add(1)))
}

/// A line of the rules and its order.
pub(crate) type Line = (&'static Location<'static>, u64);

/// A place of the rules that was about to change something, and what it found.
pub(crate) enum Note {
    /// One entity, or nothing when there was none.
    One(Line, String, Option<Box<Body>>),
    /// Any of them.
    All(Line, BTreeMap<String, Body>),
    /// The rules ended and the physics begin.
    Physics(BTreeMap<String, Body>),
}

/// Every entity by id. It is used as the `BTreeMap` that it holds.
#[derive(Default)]
pub struct Bodies {
    map: BTreeMap<String, Body>,
    notes: Option<Vec<Note>>,
}

impl Bodies {
    /// As `BTreeMap::get_mut`.
    #[track_caller]
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Body> {
        if self.notes.is_some() {
            self.note(id, Location::caller());
        }
        self.map.get_mut(id)
    }

    /// As `BTreeMap::insert`.
    #[track_caller]
    pub fn insert(&mut self, id: String, body: Body) -> Option<Body> {
        if self.notes.is_some() {
            self.note(&id, Location::caller());
        }
        self.map.insert(id, body)
    }

    /// As `BTreeMap::remove`.
    #[track_caller]
    pub fn remove(&mut self, id: &str) -> Option<Body> {
        if self.notes.is_some() {
            self.note(id, Location::caller());
        }
        self.map.remove(id)
    }

    #[cold]
    fn note(&mut self, id: &str, line: &'static Location<'static>) {
        let before = self.map.get(id).cloned().map(Box::new);
        self.notes.get_or_insert_default().push(Note::One((line, next_order()), id.to_string(), before));
    }

    /// For the engine itself, which is not a line of the rules.
    pub(crate) fn unwatched(&mut self) -> &mut BTreeMap<String, Body> {
        &mut self.map
    }

    pub(crate) fn into_map(self) -> BTreeMap<String, Body> {
        self.map
    }

    pub(crate) fn rules_ended(&mut self) {
        if let Some(notes) = &mut self.notes {
            notes.push(Note::Physics(self.map.clone()));
        }
    }

    pub(crate) fn watch(&mut self) {
        self.notes = Some(Vec::new());
    }

    pub(crate) fn take_notes(&mut self) -> Vec<Note> {
        self.notes.as_mut().map(std::mem::take).unwrap_or_default()
    }
}

impl From<BTreeMap<String, Body>> for Bodies {
    fn from(map: BTreeMap<String, Body>) -> Self {
        Self { map, notes: None }
    }
}

impl Deref for Bodies {
    type Target = BTreeMap<String, Body>;
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl DerefMut for Bodies {
    #[track_caller]
    fn deref_mut(&mut self) -> &mut Self::Target {
        if let Some(notes) = &mut self.notes {
            notes.push(Note::All((Location::caller(), next_order()), self.map.clone()));
        }
        &mut self.map
    }
}

impl Serialize for Bodies {
    fn serialize<T: Serializer>(&self, serializer: T) -> Result<T::Ok, T::Error> {
        self.map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Bodies {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        unique_names(deserializer).map(|map: BTreeMap<String, Body>| Self::from(map))
    }
}

/// A line that was about to change the state, and the state that it found.
pub(crate) type StateNote = (Line, serde_json::Value);

/// The game's own state. It is used as the state itself; to replace all of it, write `*world.state`.
pub struct Watched<S> {
    inner: S,
    notes: Option<Vec<StateNote>>,
}

impl<S> Watched<S> {
    pub(crate) fn watch(&mut self) {
        self.notes = Some(Vec::new());
    }

    pub(crate) fn take_notes(&mut self) -> Vec<StateNote> {
        self.notes.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub(crate) fn unwatched(&mut self) -> &mut S {
        &mut self.inner
    }
}

impl<S> From<S> for Watched<S> {
    fn from(inner: S) -> Self {
        Self { inner, notes: None }
    }
}

impl<S> Deref for Watched<S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.inner
    }
}

impl<S: Serialize> DerefMut for Watched<S> {
    #[track_caller]
    fn deref_mut(&mut self) -> &mut S {
        if let Some(notes) = &mut self.notes {
            notes.push(((Location::caller(), next_order()), serde_json::to_value(&self.inner).unwrap_or_default()));
        }
        &mut self.inner
    }
}

impl<S: Serialize> Serialize for Watched<S> {
    fn serialize<T: Serializer>(&self, serializer: T) -> Result<T::Ok, T::Error> {
        self.inner.serialize(serializer)
    }
}

impl<'de, S: Deserialize<'de>> Deserialize<'de> for Watched<S> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        S::deserialize(deserializer).map(Self::from)
    }
}

impl std::fmt::Debug for Bodies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl PartialEq for Bodies {
    fn eq(&self, other: &Self) -> bool {
        self.map == other.map
    }
}

impl<S: std::fmt::Debug> std::fmt::Debug for Watched<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

impl<S: PartialEq> PartialEq for Watched<S> {
    fn eq(&self, other: &Self) -> bool {
        self.inner == other.inner
    }
}
