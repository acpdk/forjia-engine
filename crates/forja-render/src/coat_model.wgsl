// A model with a material of the game, which starts from how the model looks. It goes after
// `model.wgsl` and beside `at.wgsl`.

// Nothing says how `uv` changes along a model.
fn bent_corner(rest: Bent, uv: vec2f, place: u32, is_last: bool) -> Bent {
    return bend(rest, uv, vec3f(0), vec3f(0), 0, place, select(0.0, coats.ago, is_last));
}

// Whether what the material of the game does moves it now.
fn is_bending() -> bool {
    return BENDS && coats.ago != 0;
}

// Finds which way the shapes of the model press its surface most: the steepest of two directions on it.
fn find_pressed(in: Corner) {
    let rest_x = dpdx(in.rest);
    let rest_y = dpdy(in.rest);
    let world_x = dpdx(in.world);
    let world_y = dpdy(in.world);
    model_rest = in.rest;
    model_pressed = 0;
    if all(in.along == vec3f(0)) { return; }
    let strain = mat3x3f(
        vec3f(in.along.x, in.between.x, in.between.y),
        vec3f(in.between.x, in.along.y, in.between.z),
        vec3f(in.between.y, in.between.z, in.along.z));
    let right = rest_x / max(length(rest_x), 0.0000001);
    let leaning = rest_y - right * dot(right, rest_y);
    let up = leaning / max(length(leaning), 0.0000001);
    let a = dot(right, strain * right);
    let b = dot(right, strain * up);
    let c = dot(up, strain * up);
    let half = (a - c) / 2;
    let away = sqrt(half * half + b * b);
    model_pressed = saturate(away - (a + c) / 2);
    // The one with the least stretch, as an angle on the surface.
    let turn = 0.5 * atan2(-b, -half);
    let way = vec2f(cos(turn), sin(turn));
    model_pressed_at_rest = right * way.x + up * way.y;
    // The same step in pixels goes along it in the scene.
    let down = way.y / max(length(leaning), 0.0000001);
    let across = (way.x - down * dot(right, rest_y)) / max(length(rest_x), 0.0000001);
    let along = world_x * across + world_y * down;
    model_pressed_along = along / max(length(along), 0.0000001);
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    find_pressed(in);
    var plain = plain_surface(in, is_front);
    // A model without holes begins as a shape does, whatever its images have in their opacity.
    if !plain.is_thin && plain.cutoff == 0 {
        plain.opacity = 1;
        plain.cutoff = 0.5;
    }
    return coated(plain, in.world, in.uv, in.kind.y);
}
