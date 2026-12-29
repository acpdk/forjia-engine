// Draws the rings of what moves the water on a map of its height, seen from above, where they add up.

struct Map {
    // The lowest corner of the map along x and z, and the metres of its side.
    corner: vec4f,
}
@group(0) @binding(0) var<uniform> map: Map;

struct Ring {
    @builtin(position) clip: vec4f,
    // From its middle, in metres.
    @location(0) from_middle: vec2f,
    // The radius of what made it, how high it was, and its seconds.
    @location(1) @interpolate(flat) thing: vec3f,
}

// Seconds that a ring lasts, as in `forja-core`, and in which it loses most of its height.
const LIFE = 5.0;
const FADES = 1.4;
const GRAVITY = 9.81;

// The length of its waves.
fn length_of(radius: f32) -> f32 {
    return clamp(radius * 1.3, 0.16, 4.0);
}

// How far the middle of its waves has gone, and how wide they are around it. A group of waves goes at
// half the speed of each one.
fn group_of(radius: f32, age: f32) -> vec2f {
    let wave = length_of(radius);
    let speed = sqrt(GRAVITY * wave / 6.2831853);
    return vec2f(radius * 0.6 + speed * 0.5 * age, wave * (0.55 + 0.45 * age));
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) middle: vec2f,
    @location(1) thing: vec3f,
) -> Ring {
    let side = vec2f(f32(index & 1), f32(index >> 1)) * 2 - 1;
    let group = group_of(thing.x, thing.z);
    let from_middle = side * (group.x + group.y * 2.5);
    let at = (middle + from_middle - map.corner.xy) / map.corner.z;
    return Ring(vec4f(at.x * 2 - 1, 1 - at.y * 2, 0, 1), from_middle, thing);
}

// How high the water is, its slope along x and z, and how much foam there is.
@fragment
fn fragment(in: Ring) -> @location(0) vec4f {
    let radius = in.thing.x;
    let age = in.thing.z;
    let turns = 6.2831853 / length_of(radius);
    let group = group_of(radius, age);
    let away = length(in.from_middle);
    let apart = (away - group.x) / group.y;
    let around = exp(-apart * apart);
    let starts = saturate(0.3 + age * 6);
    let height = in.thing.y * starts * exp(-age / FADES) * saturate((LIFE - age) * 2)
        * sqrt(radius / (radius + group.x));
    let angle = turns * away - sqrt(GRAVITY * turns) * age;
    let slope = -height * around * (turns * sin(angle) + 2 * apart / group.y * cos(angle));
    let toward = in.from_middle / max(away, 0.0001) * smoothstep(0.0, 0.25 / turns, away);
    // What moves fast leaves white water where it was.
    let fast = 0.3 * smoothstep(0.1, 0.3, in.thing.y / min(radius, 1.0));
    let white = fast * exp(-age * 0.9) * (1 - smoothstep(0.3, 1.1 + age * 0.4, away / radius));
    return vec4f(height * around * cos(angle), slope * toward, white);
}
