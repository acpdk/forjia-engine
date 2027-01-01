// The ground with a material of the game, which starts from how the ground looks. It goes after
// `land.wgsl` and beside `at.wgsl`.

// The heights are the only ones that say where its corners are.
fn bent_corner(rest: Bent, uv: vec2f, place: u32, is_last: bool) -> Bent {
    return rest;
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    var plain = ground_of(in, is_front);
    plain.opacity = 1;
    plain.cutoff = 0.5;
    return coated(plain, in.world, in.uv, in.kind.y);
}
