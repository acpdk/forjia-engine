// A model with a material of the game, which starts from how the model looks. It goes after
// `model.wgsl` and beside `at.wgsl`.

// Nothing says how `uv` changes along a model.
fn bent_corner(rest: Bent, uv: vec2f, place: u32, is_last: bool) -> Bent {
    return bend(rest, uv, vec3f(0), vec3f(0), 0, place, select(0.0, coats.ago, is_last));
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    var plain = plain_surface(in, is_front);
    // A model without holes begins as a shape does, whatever its images have in their opacity.
    if !plain.is_thin && plain.cutoff == 0 {
        plain.opacity = 1;
        plain.cutoff = 0.5;
    }
    return coated(plain, in.world, in.uv, in.kind.y);
}

// Turns `v` by the unit quaternion `q`.
fn turn(q: vec4f, v: vec3f) -> vec3f {
    return v + 2 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}
