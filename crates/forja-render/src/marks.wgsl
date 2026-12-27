struct Mark {
    @location(0) centre: vec2f,
    @location(1) radius: f32,
    // How visible the inside is: more while a finger holds it.
    @location(2) inside: f32,
    // The knob of a stick, in radii from the centre. A button has a size of 0.
    @location(3) knob: vec2f,
    @location(4) knob_size: f32,
    @location(5) window: vec2f,
}

struct Pixel {
    @builtin(position) position: vec4f,
    // From the centre, in radii.
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) knob: vec3f,
    @location(2) @interpolate(flat) inside: f32,
    // Pixels in a radius.
    @location(3) @interpolate(flat) radius: f32,
}

const LINE = 0.05;
// Dark around the light line, so that one of them shows on any picture.
const EDGE = 0.03;
const LINE_ALPHA = 0.6;

@vertex
fn vertex(@builtin(vertex_index) index: u32, mark: Mark) -> Pixel {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2 - 1;
    // A knob at the end of its way sticks out. One more pixel is for the soft edge.
    let at = corner * (1 + EDGE + mark.knob_size + 1 / mark.radius);
    let place = (mark.centre + at * mark.radius) / mark.window;
    let position = vec4f(place.x * 2 - 1, 1 - place.y * 2, 0, 1);
    return Pixel(position, at, vec3f(mark.knob, mark.knob_size), mark.inside, mark.radius);
}

// A light disc with a dark edge around it, over what is `under`; colours are premultiplied.
fn disc(under: vec4f, distance: f32, size: f32, alpha: f32, radius: f32) -> vec4f {
    let covers = saturate((size - distance) * radius + 0.5);
    let edge_covers = saturate((size + EDGE - distance) * radius + 0.5) - covers;
    let over = vec4f(vec3f(alpha * covers), alpha * covers + LINE_ALPHA * edge_covers);
    return over + under * (1 - over.a);
}

@fragment
fn fragment(pixel: Pixel) -> @location(0) vec4f {
    let distance = length(pixel.at);
    let line = saturate((distance - (1 - LINE)) * pixel.radius + 0.5);
    let alpha = mix(pixel.inside, LINE_ALPHA, line);
    var color = disc(vec4f(0), distance, 1, alpha, pixel.radius);
    if pixel.knob.z > 0 {
        color = disc(color, length(pixel.at - pixel.knob.xy), pixel.knob.z, LINE_ALPHA, pixel.radius);
    }
    return color;
}
