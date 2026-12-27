@group(0) @binding(0) var letters: texture_2d_array<f32>;

// Letters across and down in a layer, as in texts.rs, and the pixels of the side of each one.
const ACROSS = 8;
const SIDE = 128;
// A little less than `LetterPicture::REACH`.
const FURTHEST = 0.099;

struct Letter {
    // Upper left corner and side of its square, in pixels.
    @location(0) square: vec3f,
    @location(1) color: vec3f,
    // Its place in the texture, the pixels in the height of a line, how many it grows, and
    // 1 when a pixel may be half covered.
    @location(2) place: vec4f,
    @location(3) window: vec2f,
}

struct Pixel {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) number: u32,
    @location(2) @interpolate(flat) color: vec3f,
    @location(3) @interpolate(flat) height: f32,
    @location(4) @interpolate(flat) grown: f32,
    @location(5) @interpolate(flat) softness: f32,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, letter: Letter) -> Pixel {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    let place = (letter.square.xy + corner * letter.square.z) / letter.window;
    var out: Pixel;
    out.position = vec4f(place.x * 2 - 1, 1 - place.y * 2, 0, 1);
    out.at = corner * f32(SIDE - 1);
    out.number = u32(letter.place.x);
    out.color = letter.color;
    out.height = letter.place.y;
    out.grown = letter.place.z;
    out.softness = letter.place.w;
    return out;
}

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

@fragment
fn fragment(pixel: Pixel) -> @location(0) vec4f {
    // Pixels from the edge, inwards.
    let read = distance_at(pixel.number, pixel.at);
    let inside = read * pixel.height + pixel.grown;
    let soft = saturate(inside + 0.5);
    // The furthest distance is not known: without this, tiny letters would show their square.
    let covers = select(step(0, inside), soft, pixel.softness > 0) * step(-FURTHEST, read);
    return vec4f(pixel.color * covers, covers);
}
