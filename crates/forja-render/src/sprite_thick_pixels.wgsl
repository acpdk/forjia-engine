// What a drawing in pixels has at a place, for `sprite_thick.wgsl`.
@group(1) @binding(1) var image: texture_2d<f32>;
@group(1) @binding(2) var relief: texture_2d<f32>;

struct Drawn {
    color: vec4f,
    bump: vec3f,
}

fn drawn_at(in: Corner) -> Drawn {
    let spot = spot_of(in);
    let cell = u32(max(spot.cell, 0));
    let within = vec2u(clamp(spot.within * vec2f(sheet.cell), vec2f(0), vec2f(sheet.cell - 1)));
    let pixel = vec2u(cell % sheet.columns, cell / sheet.columns) * sheet.cell + within;
    return Drawn(textureLoad(image, pixel, 0), textureLoad(relief, pixel, 0).xyz * 2 - 1);
}
