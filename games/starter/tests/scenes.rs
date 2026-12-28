//! Every scene of the game loads and plays the same way twice.
#![allow(clippy::unwrap_used)]

use std::fs;

use forja_core::{Game, controls_of, first_divergence};
use forja_schema::{parse_bindings, parse_input_log, parse_scene};
use rules::Rules;

const IDLE: &str = include_str!("../inputs/idle.json");
const BINDINGS: &str = include_str!("../bindings.json");

#[test]
fn every_scene_loads_and_repeats() {
    let idle = parse_input_log(IDLE, &controls_of::<Rules>()).unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes");
    let paths = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
    let scenes: Vec<_> =
        paths.filter(|path| path.extension().is_some_and(|it| it == "json")).collect();
    assert!(!scenes.is_empty());
    for path in scenes {
        let scene = parse_scene(&fs::read_to_string(&path).unwrap());
        let scene = scene.unwrap_or_else(|found| panic!("{}: {found:?}", path.display()));
        assert_eq!(Rules.check_scene(&scene), [], "{}", path.display());
        let divergence = first_divergence(&Rules, &scene, &idle).unwrap();
        assert_eq!(divergence, None, "{}", path.display());
    }
}

#[test]
fn every_control_is_bound() {
    parse_bindings(BINDINGS, &controls_of::<Rules>()).unwrap();
}
