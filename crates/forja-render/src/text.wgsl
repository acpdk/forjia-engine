@group(0) @binding(0) var letters: texture_2d_array<f32>;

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
    @location(0) @interpolate(flat) square: vec3f,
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
    out.square = letter.square;
    out.number = u32(letter.place.x);
    out.color = letter.color;
    out.height = letter.place.y;
    out.grown = letter.place.z;
    out.softness = letter.place.w;
    return out;
}

@fragment
fn fragment(pixel: Pixel) -> @location(0) vec4f {
    // From the pixel itself: what goes from corner to corner is rounded more, and each graphics card would
    // show or leave out other rows of the edge of a letter.
    let at = (pixel.position.xy - pixel.square.xy) / pixel.square.z * f32(SIDE - 1);
    // Pixels from the edge, inwards.
    let read = distance_at(pixel.number, at);
    let inside = read * pixel.height + pixel.grown;
    let soft = saturate(inside + 0.5);
    // The furthest distance is not known: without this, tiny letters would show their square.
    let covers = select(step(0, inside), soft, pixel.softness > 0) * step(-FURTHEST, read);
    return vec4f(pixel.color * covers, covers);
}
