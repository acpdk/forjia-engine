struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) color: vec3f,
    @location(1) world: vec3f,
    @location(2) normal: vec3f,
}

fn corner_of(index: u32, item: Item) -> Corner {
    let placed = place_corner(index, item);
    var out: Corner;
    out.world = placed.world;
    out.clip = view.view_projection * vec4f(out.world, 1);
    out.normal = placed.normal;
    out.color = item.color;
    return out;
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, item: Item) -> Corner {
    return corner_of(index, item);
}

@vertex
fn vertex_moved(@builtin(vertex_index) index: u32, item: Item, step: Step) -> Moved {
    let corner = corner_of(index, item);
    return moved_from(corner.clip, corner.world, step);
}

fn color_of(in: Corner) -> vec4f {
    let normal = normalize(in.normal);
    let light = light_around(in.world, normal) * contact_at(in.clip) + sun_on(in.world, normal)
        + lamps_on(in.clip, in.world, normal);
    return vec4f(through_fog(in.color * light, in.world), 1);
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    var light = vec4f(0);
    if is_drawn() { light = color_of(in); }
    return light;
}

@fragment
fn fragment_in_room(in: Corner) -> Seen {
    return seen_in_room(color_of(in), in.color, in.world);
}

// For what has no holes.
@fragment
fn first_depth_whole() {}
