// How what moves in a liquid moves its surface. A shader that uses this has `ripples`, as
// `ripples.wgsl` writes it, and `smoothing`.

struct Stirred {
    height: f32,
    slope: vec2f,
    // How the slope changes along x, along z, and along both.
    bend: vec3f,
    // How white it leaves it, from 0 to 1.
    white: f32,
}

// At a place along x and z. `map` is the lowest corner of the map, its side and 1 when there are any
// ripples. Rings shorter than `step`, which is how far the next place looked at is, would be noise.
fn stirred_at(map: vec4f, place: vec2f, step: f32) -> Stirred {
    let at = (place - map.xy) / map.z;
    if map.w == 0 || any(at <= vec2f(0)) || any(at >= vec2f(1)) {
        return Stirred(0, vec2f(0), vec3f(0), 0);
    }
    let edge = min(at, 1 - at);
    let share = smoothstep(0.0, 0.05, min(edge.x, edge.y)) * (1 - smoothstep(0.1, 0.6, step));
    let wide = 1 / f32(textureDimensions(ripples).x);
    let here = textureSampleLevel(ripples, smoothing, at, 0) * share;
    let right = textureSampleLevel(ripples, smoothing, at + vec2f(wide, 0), 0) * share;
    let front = textureSampleLevel(ripples, smoothing, at + vec2f(0, wide), 0) * share;
    let bend = vec3f(right.y - here.y, front.z - here.z, front.y - here.y) / (wide * map.z);
    return Stirred(here.x, here.yz, bend, saturate(here.w));
}
