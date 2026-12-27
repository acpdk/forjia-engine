@group(0) @binding(0) var larger: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

// One triangle that covers the whole target.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let uv = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return Corner(vec4f(uv.x * 2 - 1, 1 - uv.y * 2, 0, 1), uv);
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    return textureSample(larger, smooth_sampler, in.uv);
}
