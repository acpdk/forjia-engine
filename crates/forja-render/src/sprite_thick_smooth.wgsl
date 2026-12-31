// What a drawing in high resolution has at a place, for `sprite_thick.wgsl`.
@group(1) @binding(1) var images: texture_2d_array<f32>;
@group(1) @binding(2) var reliefs: texture_2d_array<f32>;
@group(1) @binding(3) var smoothing: sampler;

struct Drawn {
    color: vec4f,
    bump: vec3f,
}

fn drawn_at(in: Corner) -> Drawn {
    let layer = i32(in.cell);
    let image = textureSample(images, smoothing, in.tile, layer);
    let bump = textureSample(reliefs, smoothing, in.tile, layer).xyz * 2 - 1;
    // The image has its colours multiplied by their opacity.
    return Drawn(vec4f(image.rgb / max(image.a, 0.01), image.a), bump);
}
