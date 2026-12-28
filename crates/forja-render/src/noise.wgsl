// A number from 0 to 1 for each whole place.
fn chance(place: vec3i) -> f32 {
    let bits = vec3u(place) * vec3u(1597334673, 3812015801, 2798796415);
    let mixed = (bits.x ^ bits.y ^ bits.z) * 1597334673;
    return f32((mixed ^ (mixed >> 15)) >> 8) / 16777216;
}

// The same with smooth changes between them.
fn smooth_chance(place: vec3f) -> f32 {
    let low = vec3i(floor(place));
    let part = fract(place);
    let s = part * part * (3 - 2 * part);
    let a = mix(chance(low), chance(low + vec3i(1, 0, 0)), s.x);
    let b = mix(chance(low + vec3i(0, 1, 0)), chance(low + vec3i(1, 1, 0)), s.x);
    let c = mix(chance(low + vec3i(0, 0, 1)), chance(low + vec3i(1, 0, 1)), s.x);
    let d = mix(chance(low + vec3i(0, 1, 1)), chance(low + vec3i(1, 1, 1)), s.x);
    return mix(mix(a, b, s.y), mix(c, d, s.y), s.z);
}

