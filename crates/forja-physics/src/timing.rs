//! Experiment: where the time of a step goes, and what can be changed from the environment.
#![allow(missing_docs, clippy::all, clippy::disallowed_methods, clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::sync::Mutex;
use std::time::Instant;

pub const PHASES: usize = 10;
pub const NAMES: [&str; PHASES] = ["follow", "walk", "rapier", "names", "report", "r.broad", "r.narrow", "r.islands", "r.solver", "r.ccd"];
static TIMES: Mutex<[f64; PHASES]> = Mutex::new([0.0; PHASES]);

pub fn take_times() -> [f64; PHASES] {
    std::mem::take(&mut *TIMES.lock().unwrap())
}

pub(crate) fn add(phase: usize, ms: f64) {
    TIMES.lock().unwrap()[phase] += ms;
}

pub(crate) struct Watch(Instant);

impl Watch {
    pub(crate) fn new() -> Self {
        Self(Instant::now())
    }
    pub(crate) fn lap(&mut self, phase: usize) {
        let now = Instant::now();
        add(phase, (now - self.0).as_secs_f64() * 1e3);
        self.0 = now;
    }
}

pub(crate) fn setting(name: &str) -> Option<f32> {
    std::env::var(name).ok()?.parse().ok()
}
