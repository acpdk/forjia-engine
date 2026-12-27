// Reads the pictures of letters. Put before the shaders that draw them, which have them in `letters`.

// Letters across and down in a layer, as in letters.rs, and the pixels of the side of each one.
const ACROSS = 8;
const SIDE = 128;
// A little less than `LetterPicture::REACH`.
const FURTHEST = 0.099;

// The distance at a point of a letter, in its own pixels. A sampler would round it differently at
// each place of the texture, and a picture would depend on the letters drawn before.
fn distance_at(number: u32, at: vec2f) -> f32 {
    let cell = vec2u(number % ACROSS, number / ACROSS % ACROSS) * SIDE;
    let layer = number / (ACROSS * ACROSS);
    let inside = clamp(at, vec2f(0), vec2f(f32(SIDE - 1)));
    let low = vec2u(inside);
    let high = min(low + 1, vec2u(SIDE - 1));
    let part = fract(inside);
    let above = mix(
        textureLoad(letters, cell + low, layer, 0).r,
        textureLoad(letters, cell + vec2u(high.x, low.y), layer, 0).r,
        part.x,
    );
    let below = mix(
        textureLoad(letters, cell + vec2u(low.x, high.y), layer, 0).r,
        textureLoad(letters, cell + high, layer, 0).r,
        part.x,
    );
    return mix(above, below, part.y);
}

