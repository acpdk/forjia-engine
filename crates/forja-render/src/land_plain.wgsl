// The ground without a material of the game.

const BENDS = false;

struct Bent {
    world: vec3f,
    normal: vec3f,
}

fn bent_corner(rest: Bent, uv: vec2f, place: u32, is_last: bool) -> Bent {
    return rest;
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    return ground_of(in, is_front);
}

// Leaves out the holes of the surface.
@fragment
fn shadow(in: Corner) {
    let base = textureSample(base_texture, base_sampler, in.uv).a * material.base_color.a * in.color.a;
    if base < material.alpha_cutoff { discard; }
}
