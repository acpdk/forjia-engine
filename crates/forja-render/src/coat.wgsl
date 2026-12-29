// A shape with a material of the game. It goes beside `at.wgsl`.

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec3f,
    @location(4) @interpolate(flat) thing: u32,
}

fn corner_of(index: u32, instance: u32, item: Item) -> Corner {
    let placed = place_corner(index, item);
    let clip = view.view_projection * vec4f(placed.world, 1);
    return Corner(clip, placed.world, placed.normal, placed.uv, item.color, instance);
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32, item: Item,
) -> Corner {
    return corner_of(index, instance, item);
}

@vertex
fn vertex_moved(
    @builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32, item: Item, step: Step,
) -> Moved {
    let corner = corner_of(index, instance, item);
    return moved_from(corner.clip, corner.world, step);
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    var plain: Surface;
    plain.color = in.color;
    plain.opacity = 1;
    plain.cutoff = 0.5;
    plain.normal = normalize(in.normal);
    plain.roughness = 1;
    plain.open = 1;
    return coated(plain, in.world, in.uv, in.thing);
}
