//! The menu that is open, and what the player does in it.

use std::collections::BTreeMap;

use forja_schema::Menu;
use serde::{Deserialize, Serialize};

/// The actions of a game that a menu listens to.
#[derive(Clone, Copy, Debug)]
pub struct MenuControls<A> {
    /// Goes to the entry above.
    pub previous: A,
    /// Goes to the entry below.
    pub next: A,
    /// Chooses the entry.
    pub accept: A,
    /// Leaves the menu without choosing. It may also be the one that opens it.
    pub back: A,
}

impl<A: Copy> MenuControls<A> {
    pub(crate) fn all(&self) -> [A; 4] {
        [self.previous, self.next, self.accept, self.back]
    }
}

/// How a menu was closed.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MenuChoice {
    /// The name of the menu.
    pub menu: String,
    /// The name of the entry; nothing when the player went back.
    pub entry: Option<String>,
}

/// What a menu does in a tick, to report it: the event and the entity that it names.
pub(crate) type MenuEvent = (&'static str, String);

#[derive(Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MenuState {
    /// Ticks with a menu open, in which the clock of the game stood still.
    pub(crate) ticks: u64,
    pub(crate) open: Option<OpenMenu>,
    /// For the first tick after it closes.
    pub(crate) choice: Option<MenuChoice>,
    /// Which of [`MenuControls::all`] are held since before they could mean anything.
    held: [bool; 4],
}

#[derive(PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenMenu {
    pub(crate) name: String,
    /// The number of the entry that would be chosen now.
    pub(crate) entry: usize,
}

impl MenuState {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn open(&mut self, name: &str) {
        self.open = Some(OpenMenu { name: name.to_string(), entry: 0 });
    }

    /// Once the tick that may have opened a menu ends: what is held already has to be released
    /// before it does anything in it.
    pub(crate) fn end_tick(&mut self) {
        if self.open.is_some() {
            self.held = [true; 4];
        }
    }

    /// Plays a tick of the open menu with the actions of [`MenuControls::all`] that are held,
    /// and with the name of the entry that the player points at.
    pub(crate) fn step(
        &mut self,
        menus: &BTreeMap<String, Menu>,
        held: [bool; 4],
        pointed: Option<&str>,
    ) -> Option<MenuEvent> {
        let before = std::mem::replace(&mut self.held, held);
        let OpenMenu { name, entry } = self.open.as_mut()?;
        let Some(menu) = menus.get(name.as_str()).filter(|menu| !menu.entries.is_empty()) else {
            // The rules took it away.
            return self.close(None);
        };
        let last = menu.entries.len().saturating_sub(1);
        *entry = (*entry).min(last);
        let start = *entry;
        let pointed = menu.entries.iter().position(|it| Some(it.name.as_str()) == pointed);
        *entry = pointed.unwrap_or(start);
        let mut pressed = held.into_iter().zip(before).map(|(now, before)| now && !before);
        let [previous, next, accept, back] = std::array::from_fn(|_| pressed.next() == Some(true));
        let name_of = |entry: usize| menu.entries.get(entry).map(|it| it.name.clone());
        if accept {
            let chosen = name_of(*entry);
            return self.close(chosen);
        }
        if back && menu.can_go_back {
            return self.close(None);
        }
        if previous != next {
            *entry = match (*entry, next) {
                (at, true) if at >= last => 0,
                (at, true) => at.saturating_add(1),
                (0, false) => last,
                (at, false) => at.saturating_sub(1),
            };
        }
        if *entry == start { None } else { Some(("menu_moved", name_of(*entry)?)) }
    }

    fn close(&mut self, entry: Option<String>) -> Option<MenuEvent> {
        let menu = self.open.take()?.name;
        let event = match &entry {
            Some(entry) => ("menu_chosen", entry.clone()),
            None => ("menu_left", menu.clone()),
        };
        self.choice = Some(MenuChoice { menu, entry });
        Some(event)
    }

    /// Which of the actions were held since the menu closed, so that the one that chose does not
    /// also make the player jump.
    pub(crate) fn still_held(&mut self, held: [bool; 4]) -> [bool; 4] {
        for (before, now) in self.held.iter_mut().zip(held) {
            *before &= now;
        }
        self.held
    }
}
