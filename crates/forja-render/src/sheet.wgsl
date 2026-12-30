// What every cloth has, with a material of the game and without it.

struct Vertex {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) last: vec3f,
    // Metres along the cloth, to the right and down.
    @location(3) along: vec2f,
}

@vertex
fn vertex_moved(in: Vertex) -> Moved {
    let clip = view.view_projection * vec4f(in.position, 1);
    return Moved(clip, clip, view.last * vec4f(in.last, 1));
}

// One that says nothing else, which is matt.
fn plain_sheet(color: vec3f, normal: vec3f, is_front: bool) -> Surface {
    var plain: Surface;
    plain.color = color;
    plain.opacity = 1;
    plain.cutoff = 0.5;
    // Both sides are seen, and the triangles look away from the front.
    plain.normal = normalize(normal) * select(-1.0, 1.0, is_front);
    plain.roughness = 0.85;
    plain.shine = 0.02;
    plain.open = 1;
    return plain;
}
