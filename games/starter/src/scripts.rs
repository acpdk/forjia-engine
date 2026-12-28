//! The parts of the rules, in the order they run. `forjia engine script.add` writes this file; do
//! not edit it.

use forja_core::{Input, World};

use crate::{Rules, State};

/// Runs every script once, in each tick.
pub fn step(_world: &mut World<State>, _input: &Input<Rules>) {}
