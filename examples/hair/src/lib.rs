//! Hairstyles: `styles.rs` says where each lock grows and how it is combed, and the engine moves them.

#![forbid(unsafe_code)]

mod styles;

use forja_core::{Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, Hair, HairGuide, Scene};
pub use styles::{parted, ponytail, tousled};

/// Each entity with a hairstyle, and what makes it.
const STYLES: [(&str, Style); 3] =
    [("parted", parted), ("ponytail", ponytail), ("tousled", tousled)];
type Style = fn(&Hair, Vec3) -> Vec<HairGuide>;

/// The rules: each head of the scene gets its hairstyle at the beginning.
pub struct Example;

impl Game for Example {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _scene: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn start(&self, _scene: &Scene) {}

    fn step(&self, world: &mut World<()>, _input: &Input<Self>) {
        for (name, style) in STYLES {
            let Some(body) = world.bodies.get_mut(name) else { continue };
            // New locks are combed again, so only once.
            if let Some(hair) = body.hair.as_mut().filter(|hair| hair.guides.is_empty()) {
                hair.guides = style(hair, body.size);
            }
        }
    }

    fn status(&self, _world: &World<()>) -> Status {
        Status::Playing
    }
}
