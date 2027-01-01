// Adds up the light that was computed before the game is played, each source with the colour that it has
// now, as `prepared.wgsl` reads it.

struct Step {
    // How much it changed since the last picture.
    color: vec3f,
    count: u32,
    is_sun: u32,
}

@group(0) @binding(0) var<uniform> step: Step;
// The places that this source lights, and its light there, as `pack_light` writes it.
@group(0) @binding(1) var<storage, read> places: array<u32>;
@group(0) @binding(2) var<storage, read> light: array<vec4u>;
// For each place, red, green and blue of all the light, and then of that of the sun alone.
@group(0) @binding(3) var<storage, read_write> sums: array<vec4f>;

fn unpacked(light: vec4u, color: u32) -> vec4f {
    let size = exp2(f32((light.x >> (color * 10)) & 1023) / 32 - 20);
    return unpack4x8snorm(light[color + 1]) * size;
}

@compute @workgroup_size(64)
fn add(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= step.count { return; }
    let place = places[id.x] * 6;
    for (var color = 0u; color < 3; color++) {
        let more = unpacked(light[id.x], color) * step.color[color];
        sums[place + color] += more;
        if step.is_sun > 0 { sums[place + 3 + color] += more; }
    }
}

// The cubes to write, and the places at the corners of the cells of all of them.
@group(0) @binding(0) var<storage, read> changed: array<u32>;
@group(0) @binding(1) var<storage, read> cubes: array<u32>;
@group(0) @binding(2) var<storage, read> sums_read: array<vec4f>;
// What `arrived.wgsl` says that changed in each place.
@group(0) @binding(3) var<storage, read> changes: array<vec4f>;
@group(0) @binding(4) var texture: texture_storage_2d<rgba16float, write>;

const PLACES = 5u;
const CUBES_ACROSS = 27u;

@compute @workgroup_size(5, 5, 5)
fn spread(@builtin(workgroup_id) id: vec3u, @builtin(local_invocation_id) at: vec3u) {
    let cube = changed[id.x];
    let place = cubes[cube * 125 + at.x + (at.y + at.z * PLACES) * PLACES];
    let corner = vec2u(cube % CUBES_ACROSS * PLACES * 3, cube / CUBES_ACROSS) * PLACES;
    for (var color = 0u; color < 3; color++) {
        let tile = vec2u((color * PLACES + at.z) * PLACES, 0);
        // More than this is no number in 16 bits.
        let light = clamp(sums_read[place * 6 + color] + changes[place * 3 + color], vec4f(-65000), vec4f(65000));
        textureStore(texture, corner + tile + at.xy, light);
    }
}
