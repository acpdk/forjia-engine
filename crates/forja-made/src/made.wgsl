// The functions of `run.rs`, for the graphics card.

fn made_mix(cell: vec3i) -> u32 {
    let it = bitcast<vec3u>(cell) * vec3u(0x8da6b343u, 0xd8163841u, 0xcb1ab31fu);
    var bits = it.x ^ it.y ^ it.z;
    bits = (bits ^ (bits >> 15u)) * 0x2c1b3c6du;
    bits = (bits ^ (bits >> 12u)) * 0x297a2d39u;
    return bits ^ (bits >> 15u);
}

fn made_three(bits: u32) -> vec3f {
    return vec3f((vec3u(bits) >> vec3u(0u, 10u, 20u)) & vec3u(1023u)) * (1.0 / 1023.0);
}

// Noise and its three slopes, from the texture where they are computed once. It starts again after 16
// cells, as in `run.rs`.
fn made_noise(at: vec3f, left: f32) -> vec4f {
    if left <= 0 { return vec4f(0); }
    return textureSampleLevel(made_noises, made_sampler, at * (1.0 / 16.0), 0) * left;
}

struct MadeCells {
    a: vec4f,
    b: vec4f,
    c: vec4f,
}

fn made_cells(at: vec3f, left: f32) -> MadeCells {
    let mean = vec3f(0.51, 0.128, 0.5);
    if left <= 0 { return MadeCells(vec4f(mean, 0), vec4f(0), vec4f(0)); }
    let base = floor(at);
    let inside = at - base;
    let cell = vec3i(base);
    var away: array<vec4f, 27>;
    var nearest = 1e9;
    var first = vec3f(0);
    var which = 0;
    for (var index = 0; index < 27; index++) {
        let step = vec3i(index % 3, (index / 3) % 3, index / 9) - 1;
        let it = vec3f(step) + (0.1 + 0.8 * made_three(made_mix(cell + step))) - inside;
        let square = dot(it, it);
        away[index] = vec4f(it, square);
        if square < nearest { nearest = square; first = it; which = index; }
    }
    // The border with another point is in the middle of both.
    var edge = 1e9;
    var toward = vec3f(0);
    for (var index = 0; index < 27; index++) {
        if index == which { continue; }
        let it = away[index];
        let across = it.xyz - first;
        let turned = inverseSqrt(max(dot(across, across), 1e-6));
        let far = (it.w - nearest) * 0.5 * turned;
        if far < edge { edge = far; toward = across * turned; }
    }
    let far = sqrt(nearest);
    let slope = -first / max(far, 1e-4);
    let step = vec3i(which % 3, (which / 3) % 3, which / 9) - 1;
    let name = f32((made_mix(cell + step + 71) >> 7u) & 1023u) * (1.0 / 1023.0);
    return MadeCells(
        vec4f(mean + (vec3f(far, edge, name) - mean) * left, slope.x * left),
        vec4f(slope.yz * left, -toward.xy * left),
        vec4f(-toward.z * left, at + first));
}

fn made_hash(at: vec3f) -> f32 {
    return f32(made_mix(vec3i(floor(at * 16 + 0.5))) >> 8u) * (1.0 / 16777216.0);
}
