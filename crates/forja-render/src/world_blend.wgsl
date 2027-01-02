// Goes little by little from the light that was shown to the new one, each probe from what it knew at
// the same place of the scene.

// The same as in `around.wgsl`.
const PROBES = vec3i(16, 8, 16);
const PROBE_SIDE = 8;
const PLACE_BITS = 5u;
const ROOM_BITS = 3u;

struct Change {
    // How many probes each box has moved since the light that was shown.
    moved: array<vec4i, 5>,
    // How much of the new light: 1 is all of it.
    share: vec4f,
}

@group(0) @binding(0) var before: texture_2d<f32>;
@group(0) @binding(1) var after: texture_2d<f32>;
@group(0) @binding(2) var written: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> change: Change;

fn square_of(probe: vec3i, row: i32) -> vec2i {
    return vec2i(probe.x + PROBES.x * probe.z, probe.y + PROBES.y * row) * PROBE_SIDE;
}

// What a probe tells: its place, or -1 when it has none, and how wide and how high its empty box is.
fn told_at(light: texture_2d<f32>, square: vec2i) -> vec3i {
    let number = textureLoad(light, square, 0).w;
    if number < 0 { return vec3i(-1, 0, 0); }
    let bits = u32(number + 0.5);
    let wide = extractBits(bits, PLACE_BITS, ROOM_BITS);
    return vec3i(vec3u(extractBits(bits, 0u, PLACE_BITS), wide, bits >> (PLACE_BITS + ROOM_BITS)));
}

@compute @workgroup_size(8, 8)
fn blend(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    let inside = pixel % PROBE_SIDE;
    let square = pixel / PROBE_SIDE;
    let row = square.y / PROBES.y;
    let probe = vec3i(square.x % PROBES.x, square.y % PROBES.y, square.x / PROBES.x);
    let old = probe + change.moved[row / 2].xyz;
    var light = textureLoad(after, pixel, 0);
    if all(old >= vec3i(0)) && all(old < PROBES) {
        // The last number of the light says where the probe is; from another place it knew other things.
        let of_light = row / 2 * 2;
        let new_told = told_at(after, square_of(probe, of_light));
        let old_told = told_at(before, square_of(old, of_light));
        if new_told.x == old_told.x {
            light = mix(textureLoad(before, square_of(old, row) + inside, 0), light, change.share.x);
            // While it goes from one to the other, it has empty only what both have.
            if row == of_light && new_told.x >= 0 {
                let room = min(new_told.yz, old_told.yz);
                light.w = f32(new_told.x + ((room.x + (room.y << ROOM_BITS)) << PLACE_BITS));
            }
        }
    }
    textureStore(written, pixel, light);
}
