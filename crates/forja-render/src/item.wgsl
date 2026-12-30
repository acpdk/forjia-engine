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
    return color_of(in);
}

@fragment
fn fragment_in_room(in: Corner) -> Seen {
    return seen_in_room(color_of(in), in.color, in.world);
}

// EXPERIMENT, for `sparse.wgsl`.
@fragment
fn shiny(in: Corner) -> Seen {
    return Seen(vec4f(normalize(in.normal), 1), vec4f(in.color, 1));
}
