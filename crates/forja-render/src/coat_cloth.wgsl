// A cloth with a material of the game. It goes beside `at.wgsl`.

struct Vertex {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) last: vec3f,
    // Metres along the cloth, to the right and down.
    @location(3) along: vec2f,
}

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) thing: u32,
}

// What a cloth that says nothing else is like.
const COTTON_ROUGHNESS = 0.85;
const COTTON_SHINE = 0.02;

@vertex
fn vertex(in: Vertex, @builtin(instance_index) thing: u32) -> Corner {
    let size = max(coats.all[thing - coats.first].size.xy, vec2f(0.001));
    return Corner(view.view_projection * vec4f(in.position, 1), in.position, in.normal, in.along / size, thing);
}

@vertex
fn vertex_moved(in: Vertex) -> Moved {
    let clip = view.view_projection * vec4f(in.position, 1);
    return Moved(clip, clip, view.last * vec4f(in.last, 1));
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    var plain: Surface;
    plain.color = coats.all[in.thing - coats.first].color.rgb;
    plain.opacity = 1;
    plain.cutoff = 0.5;
    // Both sides are seen, and the triangles look away from the front.
    plain.normal = normalize(in.normal) * select(-1.0, 1.0, is_front);
    plain.roughness = COTTON_ROUGHNESS;
    plain.shine = COTTON_SHINE;
    plain.open = 1;
    return coated(plain, in.world, in.uv, in.thing);
}

// Turns `v` by the unit quaternion `q`.
fn turn(q: vec4f, v: vec3f) -> vec3f {
    return v + 2 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}
