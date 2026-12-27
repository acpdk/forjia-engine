struct Corner {
    @builtin(position) clip: vec4f,
    // From -1 to 1 to each side.
    @location(0) at: vec2f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) hides: f32,
    @location(3) world: vec3f,
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) centre: vec3f,
    @location(1) size: f32,
    @location(2) color: vec4f,
    // 0 when it adds its light to what is behind.
    @location(3) hides: f32,
) -> Corner {
    let at = vec2f(f32(index >> 1), f32(index & 1)) * 2 - 1;
    // The first two rows of the matrix are the right and the top of the picture.
    let rows = transpose(view.view_projection);
    let world = centre + (normalize(rows[0].xyz) * at.x + normalize(rows[1].xyz) * at.y) * size / 2;
    return Corner(view.view_projection * vec4f(world, 1), at, color, hides, world);
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let inside = saturate(1 - dot(in.at, in.at));
    var alpha = in.color.a * inside * inside;
    // When a fire burns in the middle of a room, all its reflections would be only flames.
    if view.sky_ground.w < 0 { alpha *= smoothstep(0.5, 1.5, distance(in.world, view.place.xyz)); }
    // Fog hides light, and only what hides something takes its colour.
    let light = through_fog(in.color.rgb, in.world) - through_fog(vec3f(0), in.world) * (1 - in.hides);
    return vec4f(light * alpha, alpha * in.hides);
}
