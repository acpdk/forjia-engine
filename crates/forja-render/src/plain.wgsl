// How a model without a material of the game looks. It goes after `model.wgsl`.

fn surface_of(in: Corner, is_front: bool) -> Surface {
    return plain_surface(in, is_front);
}

// Leaves out the holes of the surface.
@fragment
fn shadow(in: Corner) {
    let base = textureSample(base_texture, base_sampler, in.uv).a * material.base_color.a * in.color.a;
    if base < material.alpha_cutoff { discard; }
}
