// How much of a light a surface takes. A material of the game with a function `light` has its own in
// place of this file, which `coats.rs` writes.

// Whether light may be on the side that looks away from it.
const LIGHTS_BEHIND = false;

// The share of a light that arrives at a surface which faces it so much, from -1 to 1, when `clear` of
// it is not in the shadow.
fn lit_share(facing: f32, clear: f32) -> f32 {
    return faced(facing) * unshaded(clear);
}
