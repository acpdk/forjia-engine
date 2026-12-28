use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{check_color, check_name};
use crate::text::{MAX_LETTERS, MAX_SHARE, check_length, check_size, check_style};
use crate::{Diagnostic, Scene, TextPlace};

/// Most menus of one scene.
pub(crate) const MAX_MENUS: usize = 64;
/// Most entries of a menu.
const MAX_ENTRIES: usize = 50;

/// A list from which the player chooses. The rules open it, and the game waits until it closes.
///
/// It is written as a text, line by line: `offset` and `size` are as those of `texts`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    /// Its font, from `fonts`.
    pub font: String,
    /// The place of the picture where it is.
    #[serde(default = "middle")]
    pub place: TextPlace,
    /// Distance from that place, as in a text.
    #[serde(default)]
    #[schemars(inner(range(min = -MAX_SHARE, max = MAX_SHARE)))]
    pub offset: [f32; 2],
    /// Height of a line.
    #[schemars(range(min = 0, max = MAX_SHARE))]
    pub size: f32,
    /// Its colour.
    #[serde(default = "white")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: [f32; 3],
    /// The colour of the entry that would be chosen now.
    #[serde(default = "gold")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub chosen_color: [f32; 3],
    /// Colour of a line around each letter, so that it is read over anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(inner(range(min = 0, max = 1))))]
    pub outline: Option<[f32; 3]>,
    /// What it says over the entries, in one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = MAX_LETTERS))]
    pub title: Option<String>,
    /// What can be chosen, from the top to the bottom.
    #[schemars(length(min = 1, max = MAX_ENTRIES))]
    pub entries: Vec<MenuEntry>,
    /// Whether the player can leave it without choosing.
    #[serde(default = "yes")]
    pub can_go_back: bool,
}

/// One thing to choose in a menu.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MenuEntry {
    /// The name that the rules know, different in each entry of the menu.
    pub name: String,
    /// What the player reads, in one line.
    #[schemars(length(max = MAX_LETTERS))]
    pub text: String,
}

fn middle() -> TextPlace {
    TextPlace::Middle
}

fn white() -> [f32; 3] {
    [1.0; 3]
}

fn gold() -> [f32; 3] {
    [1.0, 0.7, 0.1]
}

fn yes() -> bool {
    true
}

impl Menu {
    /// Everything that it says, with its place in the menu.
    pub fn texts(&self) -> impl Iterator<Item = (String, &String)> {
        let title = self.title.iter().map(|title| ("title".to_string(), title));
        let entries = self.entries.iter().enumerate();
        title.chain(entries.map(|(index, entry)| (format!("entries[{index}].text"), &entry.text)))
    }

    fn validate(&self, path: &str, scene: &Scene, found: &mut Vec<Diagnostic>) {
        check_color(&format!("{path}.chosen_color"), self.chosen_color, found);
        check_size(path, (self.size, self.offset), found);
        check_style(path, (&self.font, &scene.fonts), (self.color, self.outline), found);
        for (at, text) in self.texts().take(MAX_ENTRIES.saturating_add(1)) {
            let at = format!("{path}.{at}");
            if text.contains('\n') {
                found.push(Diagnostic::new(
                    "bad_menu",
                    at.clone(),
                    "it has more than one line",
                    "Write it in one line, and what needs more in `texts`.",
                ));
            }
            check_length(at, text, found);
        }
        if !(1..=MAX_ENTRIES).contains(&self.entries.len()) {
            found.push(Diagnostic::new(
                "bad_menu",
                format!("{path}.entries"),
                format!("{} entries; a menu has 1 to {MAX_ENTRIES}", self.entries.len()),
                "Open another menu from one of its entries.",
            ));
            return;
        }
        let mut names = BTreeSet::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let at = format!("{path}.entries[{index}].name");
            check_name(&at, &entry.name, found);
            if !names.insert(&entry.name) {
                found.push(Diagnostic::new(
                    "duplicate_id",
                    at,
                    format!("`{}` is already used by another entry", entry.name),
                    "Give each entry its own name.",
                ));
            }
        }
    }
}

impl Scene {
    pub(crate) fn check_menus(&self, found: &mut Vec<Diagnostic>) {
        if self.menus.len() > MAX_MENUS {
            found.push(Diagnostic::new(
                "too_many_menus",
                "menus",
                format!("{} menus, the limit is {MAX_MENUS}", self.menus.len()),
                "Keep only the ones this level uses.",
            ));
            return;
        }
        for (name, menu) in &self.menus {
            check_name("menus", name, found);
            menu.validate(&format!("menus.{name}"), self, found);
        }
    }
}
