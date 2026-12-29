@group(0) @binding(0) var still: texture_depth_2d;

/// Pixels of a side of the maps that move, as in `shadows.rs`. The others start at 0.
const SIDE = vec2u(1024);

struct Place {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat, either) start: vec2u,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) start: u32) -> Place {
    let position = vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
    return Place(position, vec2u(start & 0xffff, start >> 16));
}

@fragment
fn copy(place: Place) -> @builtin(frag_depth) f32 {
    let pixel = vec2u(place.position.xy);
    let corner = pixel / SIDE * SIDE;
    return textureLoad(still, corner + (pixel + place.start) % SIDE, 0);
}
