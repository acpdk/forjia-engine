// EXPERIMENT: gives a large picture the depth of a small one, so that what does not matter hides what
// does.
@group(0) @binding(0) var small: texture_depth_2d;
override WIDTH: f32;
override HEIGHT: f32;
// What is left of 1 - depth. Less than 1 while something starts to matter: it is then in both pictures,
// and must not hide itself.
override LEFT: f32;

struct Out {
    @builtin(frag_depth) depth: f32,
    @location(0) color: vec4f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return vec4f(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1);
}

fn back(depth: f32) -> Out {
    return Out(1 - (1 - depth) * LEFT, vec4f(0));
}

@fragment
fn deepen(@builtin(position) clip: vec4f) -> Out {
    let size = vec2f(textureDimensions(small));
    let at = clip.xy * size / vec2f(WIDTH, HEIGHT) - 0.5;
    let start = vec2i(floor(at));
    let part = fract(at);
    let last = vec2i(size) - 1;
    var near: array<f32, 4>;
    for (var index = 0; index < 4; index++) {
        near[index] = textureLoad(small, clamp(start + vec2i(index & 1, index >> 1), vec2i(0), last), 0);
    }
    let low = min(min(near[0], near[1]), min(near[2], near[3]));
    let high = max(max(near[0], near[1]), max(near[2], near[3]));
    // 1 - depth is almost one over the distance: a plane is straight in it, and an edge is a jump.
    if 1 - high > (1 - low) * 0.95 {
        return back(mix(mix(near[0], near[1], part.x), mix(near[2], near[3], part.x), part.y));
    }
    let side = vec2i(round(part));
    return back(near[side.x + side.y * 2]);
}
