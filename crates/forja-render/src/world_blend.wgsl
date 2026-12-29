// Goes little by little from the light that was shown to the new one, each probe from what it knew at
// the same place of the scene.

// The same as in `around.wgsl`.
const PROBES = vec3i(16, 8, 16);
const PROBE_SIDE = 8;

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
        let place = textureLoad(after, square_of(probe, of_light), 0).w;
        if textureLoad(before, square_of(old, of_light), 0).w == place {
            light = mix(textureLoad(before, square_of(old, row) + inside, 0), light, change.share.x);
        }
    }
    textureStore(written, pixel, light);
}
