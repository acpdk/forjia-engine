// Colours count by their opacity, so that hidden ones do not darken the edges.
override IS_COLOR: bool;
@group(0) @binding(0) var larger: texture_2d<f32>;
// Each pixel of the copy to make, so that a leaf does not vanish in the air that is averaged with it.
@group(0) @binding(1) var opacity: texture_2d<f32>;

// One triangle that covers the whole target.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1;
    return vec4f(corner, 0, 1);
}

@fragment
fn plain(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return mean(at.xy);
}

@fragment
fn with_holes(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return vec4f(mean(at.xy).rgb, textureLoad(opacity, vec2u(at.xy), 0).r);
}

// Averages the pixels under this one, each by how much of it is there. An odd side has a pixel that
// two share. It reads exact pixels, so every graphics card gives the same.
fn mean(at: vec2f) -> vec4f {
    let size = vec2f(textureDimensions(larger));
    let scale = size / max(floor(size / 2), vec2f(1));
    let low = floor(at) * scale;
    let high = min(low + scale, size);
    var whole = vec4f(0);
    var opaque = vec3f(0);
    var total = 0.0;
    for (var y = floor(low.y); y < high.y; y += 1) {
        for (var x = floor(low.x); x < high.x; x += 1) {
            let covered = min(vec2f(x, y) + 1, high) - max(vec2f(x, y), low);
            let share = max(covered.x, 0) * max(covered.y, 0);
            let color = textureLoad(larger, vec2u(vec2f(x, y)), 0);
            whole += color * share;
            opaque += color.rgb * color.a * share;
            total += share;
        }
    }
    if IS_COLOR && whole.a > 0 { return vec4f(opaque / whole.a, whole.a / total); }
    return whole / total;
}
