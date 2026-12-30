// A cloth with a material of the game. It goes after `sheet.wgsl` and beside `at.wgsl`.

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) thing: u32,
}

@vertex
fn vertex(in: Vertex, @builtin(instance_index) thing: u32) -> Corner {
    let size = max(coats.all[thing - coats.first].size.xy, vec2f(0.001));
    return Corner(view.view_projection * vec4f(in.position, 1), in.position, in.normal, in.along / size, thing);
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    let plain = plain_sheet(coats.all[in.thing - coats.first].color.rgb, in.normal, is_front);
    return coated(plain, in.world, in.uv, in.thing);
}

// Turns `v` by the unit quaternion `q`.
fn turn(q: vec4f, v: vec3f) -> vec3f {
    return v + 2 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}
