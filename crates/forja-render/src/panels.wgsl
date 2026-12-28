struct Panel {
    // Upper left corner and lower right one, in clip space.
    ends: vec4f,
    // Premultiplied.
    color: vec4f,
}

@group(0) @binding(0) var<uniform> panel: Panel;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    return vec4f(mix(panel.ends.xy, panel.ends.zw, corner), 0, 1);
}

@fragment
fn fragment() -> @location(0) vec4f {
    return panel.color;
}
