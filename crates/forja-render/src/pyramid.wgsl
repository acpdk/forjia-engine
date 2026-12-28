// Halves the depth of a picture again and again. Each number is the farthest of the four below it, so
// that what is behind it is behind all of them.

@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var wider: texture_2d<f32>;
@group(0) @binding(2) var farther: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn from_depth(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(depth);
    // Nothing is seen beyond the picture, so it does not count.
    var farthest = 0.0;
    for (var index = 0u; index < 4; index++) {
        let place = id.xy * 2 + vec2u(index & 1, index >> 1);
        if all(place < size) { farthest = max(farthest, textureLoad(depth, place, 0)); }
    }
    textureStore(farther, id.xy, vec4f(farthest));
}

@compute @workgroup_size(8, 8)
fn from_wider(@builtin(global_invocation_id) id: vec3u) {
    let last = textureDimensions(wider) - 1;
    var farthest = 0.0;
    for (var index = 0u; index < 4; index++) {
        let place = min(id.xy * 2 + vec2u(index & 1, index >> 1), last);
        farthest = max(farthest, textureLoad(wider, place, 0).x);
    }
    textureStore(farther, id.xy, vec4f(farthest));
}
