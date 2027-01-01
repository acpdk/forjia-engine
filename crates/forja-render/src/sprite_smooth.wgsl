// Drawings in high resolution, always mixed with what is behind.

// Each cell in a layer of its own, so that none shows its neighbours, with its colours already
// multiplied by their opacity, so that those of clear pixels are not seen at the edges.
@group(1) @binding(1) var images: texture_2d_array<f32>;
@group(1) @binding(2) var reliefs: texture_2d_array<f32>;
@group(1) @binding(3) var smoothing: sampler;

// A little less than the size of a pixel, so that a drawing at about its size is read once, and not
// mixed with its half, which takes longer and is less sharp.
const SHARPER = 0.8;

@fragment
fn fragment_painted(in: Corner, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    // Before leaving out any pixel, and across the tiles, where nothing jumps.
    let across = dpdx(in.tile) * SHARPER;
    let down = dpdy(in.tile) * SHARPER;
    let spot = spot_of(in);
    if spot.cell < 0 { discard; }
    var image = textureSampleGrad(images, smoothing, spot.within, spot.cell, across, down);
    let depth = depth_of(spot, spot.within);
    if spot.dug != 0 {
        // The edge of what was dug is as wide as a pixel of the picture.
        let wide = max(length(vec2f(across.x, down.x)), length(vec2f(across.y, down.y))) * POINTS;
        image *= saturate(0.5 + depth.x / max(wide, 0.001));
        image = vec4f(image.rgb * rim_of(depth.x, 1), image.a);
    }
    if image.a == 0 { discard; }
    var light = vec3f(1);
    if sheet.light != 0 {
        let bump = textureSampleGrad(reliefs, smoothing, spot.within, spot.cell, across, down);
        light = light_on(in, rounded(bump.xyz * 2 - 1, depth), is_front, 1);
    }
    return painted(in, vec4f(image.rgb * in.tint * light, image.a));
}

@fragment
fn shadow(in: Corner) {
    let across = dpdx(in.tile) * SHARPER;
    let down = dpdy(in.tile) * SHARPER;
    let spot = spot_of(in);
    if spot.cell < 0 { discard; }
    if textureSampleGrad(images, smoothing, spot.within, spot.cell, across, down).a < 0.5 { discard; }
    if depth_of(spot, spot.within).x < 0 { discard; }
}
