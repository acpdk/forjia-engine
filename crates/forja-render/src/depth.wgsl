// Covers the whole viewport as far away as possible, to empty one map without touching the others.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 1, 1);
}
