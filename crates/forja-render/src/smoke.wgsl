// The smoke of an entity. A ray goes from the camera through its box and adds the smoke that it
// crosses. The rules say how much there is in each place, and noise gives it the shape of clouds.

struct Hole {
    // Where it starts, and its radius.
    from_: vec4f,
    to: vec4f,
}

struct Smoke {
    // The lowest corner of its box, and metres of a side of each place of `amounts`.
    corner: vec4f,
    // The size of the box, and how many holes there are.
    size: vec4f,
    // Its colour, and how much it hides in a metre, as the exponent of e.
    color: vec4f,
    // Seconds that the game has lasted, and what multiplies `amounts` while it fades.
    time: vec4f,
    holes: array<Hole, 64>,
}
@group(1) @binding(0) var<uniform> smoke: Smoke;
// How full each place is.
@group(1) @binding(1) var amounts: texture_3d<f32>;

// Of a cell, how full it has to be to hide something, and to hide as much as it can. As in the
// rules, which also know the part of a hole without smoke.
const EDGE = vec2f(0.2, 0.8);
const CLEAR = 0.6;

// Where a place of the scene is in the box, from 0 to 1.
fn in_box(place: vec3f) -> vec3f {
    return (place - smoke.corner.xyz) / smoke.size.xyz;
}

fn amount_at(place: vec3f) -> f32 {
    return textureSampleLevel(amounts, reflection_sampler, in_box(place), 0).r * smoke.time.y;
}
