@group(0) @binding(0) var letters: texture_2d_array<f32>;
@group(0) @binding(1) var smoothly: sampler;

// Letters across and down in a layer, as in texts.rs.
const ACROSS = 8;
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
    @location(1) @interpolate(flat) layer: u32,
    @location(2) @interpolate(flat) color: vec3f,
    @location(3) @interpolate(flat) height: f32,
    @location(4) @interpolate(flat) grown: f32,
    @location(5) @interpolate(flat) softness: f32,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, letter: Letter) -> Pixel {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    let place = (letter.square.xy + corner * letter.square.z) / letter.window;
    let number = u32(letter.place.x);
    let cell = vec2f(f32(number % ACROSS), f32(number / ACROSS % ACROSS));
    var out: Pixel;
    out.position = vec4f(place.x * 2 - 1, 1 - place.y * 2, 0, 1);
    // Half a pixel of the 128 of a letter inside, so that the next letter is not read.
    let inset = 0.5 / 128.0;
    out.at = (cell + inset + corner * (1 - 2 * inset)) / f32(ACROSS);
    out.layer = number / (ACROSS * ACROSS);
    out.color = letter.color;
    out.height = letter.place.y;
    out.grown = letter.place.z;
    out.softness = letter.place.w;
    return out;
}

@fragment
fn fragment(pixel: Pixel) -> @location(0) vec4f {
    // Pixels from the edge, inwards.
    let read = textureSampleLevel(letters, smoothly, pixel.at, pixel.layer, 0).r;
    let inside = read * pixel.height + pixel.grown;
    let soft = saturate(inside + 0.5);
    // The furthest distance is not known: without this, tiny letters would show their square.
    let covers = select(step(0, inside), soft, pixel.softness > 0) * step(-FURTHEST, read);
    return vec4f(pixel.color * covers, covers);
}
