//! What the player can do. `forjia engine input.map` writes this file; do not edit it.

/// What the player does or does not do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {}

/// What the player does with a strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Axis {}

/// Every action with its name in `bindings.json` and in input logs.
pub const ACTIONS: &[(&str, Action)] = &[];

/// Every axis with its name in `bindings.json` and in input logs.
pub const AXES: &[(&str, Axis)] = &[];
