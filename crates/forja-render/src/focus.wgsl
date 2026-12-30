// EXPERIMENT. Which pixels of the picture are computed in this one. Joined before other shaders.

// For each tile of 16 x 16 pixels: how much to compute (0 all, 1 a half, 2 a quarter), and the step.
@group(0) @binding(8) var rates: texture_2d<f32>;

fn is_skipped(pixel: vec2i) -> bool {
    let size = vec2i(textureDimensions(rates));
    let tile = textureLoad(rates, clamp(pixel / 16, vec2i(0), size - 1), 0);
    if tile.r < 0.5 { return false; }
    let step = u32(tile.g);
    // Blocks of 2 x 2 pixels, because a graphics card always computes 4 at a time.
    let block = vec2u(pixel / 2);
    // The step of a half follows Thue and Morse, so that it is not tied to the shifts of `steady`.
    if tile.r < 1.5 { return ((block.x + block.y + countOneBits(step)) & 1) == 1; }
    let turn = (step + step / 4) & 3;
    return (block.x & 1) + 2 * ((block.y + block.x) & 1) != turn;
}
