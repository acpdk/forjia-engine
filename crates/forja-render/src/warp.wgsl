// EXPERIMENT. Moves a finished picture to where the camera is now.
struct Eyes { from_old: mat4x4f, to_new: mat4x4f }
@group(0) @binding(0) var light: texture_2d<f32>;
@group(0) @binding(1) var depths: texture_depth_2d;
@group(0) @binding(2) var<uniform> eyes: Eyes;
@group(0) @binding(3) var smoothly: sampler;
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}
// Where what the old picture has at `at` is in the new one.
fn moved(at: vec2f, size: vec2f) -> vec2f {
    let depth = textureLoad(depths, vec2i(clamp(at, vec2f(0), vec2f(1)) * (size - 1)), 0);
    let world = eyes.from_old * vec4f(at.x * 2 - 1, 1 - at.y * 2, depth, 1);
    let clip = eyes.to_new * vec4f(world.xyz / world.w, 1);
    return vec2f(clip.x, -clip.y) / clip.w * 0.5 + 0.5;
}
@fragment
fn fragment(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(light));
    let wanted = clip.xy / size;
    var at = wanted;
    var best = at;
    var least = 1000.0;
    for (var turn = 0; turn < 6; turn++) {
        let miss = (wanted - moved(at, size)) * size;
        let far = dot(miss, miss);
        if far < least { least = far; best = at; }
        at += miss / size;
    }
    return textureSampleLevel(light, smoothly, best, 0);
}
