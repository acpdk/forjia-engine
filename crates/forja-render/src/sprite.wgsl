// Images in pixels: each one is drawn whole or not at all.
@group(1) @binding(1) var image: texture_2d<f32>;
@group(1) @binding(2) var relief: texture_2d<f32>;

// The pixel of the image to show. An empty tile shows none.
fn pixel_of(spot: Spot) -> vec2u {
    if spot.cell < 0 { discard; }
    let cell = u32(max(spot.cell, 0));
    let within = clamp(spot.within * vec2f(sheet.cell), vec2f(0), vec2f(sheet.cell - 1));
    return vec2u(cell % sheet.columns, cell / sheet.columns) * sheet.cell + vec2u(within);
}

// As `depth_of` in the middle of the pixel, which is there or not.
fn depth_at(spot: Spot) -> vec3f {
    let cell = vec2f(sheet.cell);
    let depth = depth_of(spot, (floor(clamp(spot.within * cell, vec2f(0), cell - 1)) + 0.5) / cell);
    if depth.x < 0 { discard; }
    return depth;
}

fn bump_at(pixel: vec2u) -> vec3f {
    return textureLoad(relief, pixel, 0).xyz * 2 - 1;
}

fn seen(in: Corner, is_front: bool) -> Seen {
    let spot = spot_of(in);
    let pixel = pixel_of(spot);
    let depth = depth_at(spot);
    var color = textureLoad(image, pixel, 0);
    if color.a < 0.5 { discard; }
    color = vec4f(color.rgb * rim_of(depth.x, 1000), color.a);
    let base = color.rgb * in.tint;
    if sheet.light == 0 { return Seen(vec4f(through_fog(base, in.world), 1), vec4f(0)); }
    let light = light_on(in, rounded(bump_at(pixel), depth), is_front, contact_at(in.clip));
    return seen_in_room(vec4f(through_fog(base * light, in.world), 1), base, in.world);
}

@fragment
fn fragment(in: Corner, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    return seen(in, is_front).light;
}

@fragment
fn fragment_in_room(in: Corner, @builtin(front_facing) is_front: bool) -> Seen {
    return seen(in, is_front);
}

// Mixed with what is behind.
@fragment
fn fragment_painted(in: Corner, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    let spot = spot_of(in);
    let pixel = pixel_of(spot);
    let depth = depth_at(spot);
    var color = textureLoad(image, pixel, 0);
    if color.a < 0.5 { discard; }
    color = vec4f(color.rgb * rim_of(depth.x, 1000), color.a);
    var light = vec3f(1);
    if sheet.light != 0 { light = light_on(in, rounded(bump_at(pixel), depth), is_front, 1); }
    return painted(in, vec4f(color.rgb * in.tint * light, 1));
}

@fragment
fn shadow(in: Corner) {
    let spot = spot_of(in);
    if textureLoad(image, pixel_of(spot), 0).a < 0.5 { discard; }
    _ = depth_at(spot);
}
