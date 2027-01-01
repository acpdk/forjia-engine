//! Experiment: every entity with a value `from` only comes into the world at that tick.
use forja_core::{Body, Game, Input, Status, World};
use forja_schema::{Diagnostic, Scene};
use std::collections::BTreeMap;
struct Probe;
impl Game for Probe {
    type State = BTreeMap<String, Body>;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[("wait", ())];
    const AXES: &'static [(&'static str, ())] = &[];
    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> { Vec::new() }
    fn start(&self, _: &Scene) -> Self::State { BTreeMap::new() }
    fn step(&self, world: &mut World<Self::State>, _: &Input<Self>) {
        let tick = world.tick();
        if tick == 0 {
            let late: Vec<String> = world.bodies.iter().filter(|(_, b)| b.number("from").is_some()).map(|(n, _)| n.clone()).collect();
            for name in late { let body = world.bodies.remove(&name).unwrap(); world.state.insert(name, body); }
        }
        let due: Vec<String> = world.state.iter().filter(|(_, b)| b.number("from") == Some(tick as f64)).map(|(n, _)| n.clone()).collect();
        for name in due { let mut body = world.state.remove(&name).unwrap();
            if let Some(s) = body.smoke.as_mut() { s.start = tick; }
            if let Some(s) = body.emitter.as_mut() { s.start = tick; }
            world.bodies.insert(name, body); }
    }
    fn status(&self, _: &World<Self::State>) -> Status { Status::Playing }
}
fn main() -> std::process::ExitCode { forja_cli::run(&Probe) }
