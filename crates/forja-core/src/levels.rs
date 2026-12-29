use std::collections::BTreeMap;
use std::sync::LazyLock;

use forja_physics::Forms;
use forja_schema::{Diagnostic, Scene};

/// The levels of a game: the scene where it starts, and the others by name.
#[derive(Clone, Copy, Debug)]
pub struct Levels<'a> {
    /// Where the game starts.
    pub first: &'a Scene,
    /// Those that `levels` of any of them names.
    pub others: &'a BTreeMap<String, Scene>,
    /// What the models of any of them collide with, by file.
    pub forms: &'a Forms,
}

/// A game with one level.
impl<'a> From<&'a Scene> for Levels<'a> {
    fn from(first: &'a Scene) -> Self {
        static NONE: BTreeMap<String, Scene> = BTreeMap::new();
        static NO_FORMS: LazyLock<Forms> = LazyLock::new(Forms::default);
        Self { first, others: &NONE, forms: &NO_FORMS }
    }
}

impl<'a> Levels<'a> {
    /// The scene of a [`World::level`](crate::World::level).
    pub(crate) fn scene_of(&self, level: Option<&str>) -> Option<&'a Scene> {
        level.map_or(Some(self.first), |level| self.others.get(level))
    }

    /// The scene of the level `next`, which the rules enter from `now`.
    pub(crate) fn next(&self, now: Option<&str>, next: &str) -> &'a Scene {
        let is_named = self.scene_of(now).is_some_and(|scene| scene.levels.contains(next));
        let scene = self.others.get(next).filter(|_| is_named);
        scene.unwrap_or_else(|| {
            panic!("the rules enter the level {next:?}, which is not in `levels` of the scene")
        })
    }
}

/// A saved game in a level that the scene does not lead to.
pub(crate) fn unknown_level(level: &str) -> Diagnostic {
    Diagnostic::new(
        "unknown_level",
        "world.level",
        format!("no scene leads to the level {level:?}"),
        "Give the scene where the saved game started.",
    )
}
