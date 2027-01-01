// The four corners of a drawing without thickness. It goes after `sprite_place.wgsl`.

fn corner_of(index: u32, place: Place) -> Corner {
    return corner_at(vec2f(f32(index >> 1), f32(index & 1)), vec3f(0), place);
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, place: Place) -> Corner {
    return corner_of(index, place);
}

@vertex
fn vertex_moved(@builtin(vertex_index) index: u32, place: Place, step: Step) -> Moved {
    let corner = corner_of(index, place);
    return moved_from(corner.clip, corner.world, step);
}
