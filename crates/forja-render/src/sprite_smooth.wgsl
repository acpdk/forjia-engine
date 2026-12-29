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
    let image = textureSampleGrad(images, smoothing, spot.within, spot.cell, across, down);
    if image.a == 0 { discard; }
    var light = vec3f(1);
    if sheet.has_relief != 0 {
        let bump = textureSampleGrad(reliefs, smoothing, spot.within, spot.cell, across, down);
        light = lit_by_relief(in, bump.xyz * 2 - 1, is_front, 1);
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
}
