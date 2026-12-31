// A cloth without a material. Goes after `sheet.wgsl`.

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
}

@vertex
fn vertex(in: Vertex, @location(4) color: vec3f) -> Corner {
    return Corner(view.view_projection * vec4f(in.position, 1), in.position, in.normal, color);
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    return plain_sheet(in.color, in.normal, is_front);
}

// For what has no holes.
@fragment
fn first_depth_whole() {}
