@group(0) @binding(0) var picture: texture_2d<f32>;

// One triangle that covers the whole window.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    return vec4f(corner * 4 - 1, 0, 1);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    return textureLoad(picture, vec2u(position.xy), 0);
}
