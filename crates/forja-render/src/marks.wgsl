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
    // Width of the line, in radii.
    @location(4) @interpolate(flat) line: f32,
}

// In shares of the shorter side of the window, and at least in pixels: every line is as wide as the
// others, whatever the size of its mark.
const LINE = 0.004;
const THINNEST = 2.0;
// The dark line around the light one, in widths of it, so that one of them shows on any picture.
const EDGE = 0.6;
const LINE_ALPHA = 0.6;
// How many times as visible as the inside of its stick that of a knob is.
const KNOB = 2.0;

@vertex
fn vertex(@builtin(vertex_index) index: u32, mark: Mark) -> Pixel {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2 - 1;
    let line = max(LINE * min(mark.window.x, mark.window.y), THINNEST) / mark.radius;
    // A knob at the end of its way sticks out. One more pixel is for the soft edge.
    let at = corner * (1 + EDGE * line + mark.knob_size + 1 / mark.radius);
    let place = (mark.centre + at * mark.radius) / mark.window;
    let position = vec4f(place.x * 2 - 1, 1 - place.y * 2, 0, 1);
    return Pixel(position, at, vec3f(mark.knob, mark.knob_size), mark.inside, mark.radius, line);
}

// A light disc with a lighter line at its end and a dark one around it, over what is `under`; colours are
// premultiplied.
fn disc(under: vec4f, distance: f32, size: f32, inside: f32, pixel: Pixel) -> vec4f {
    let is_line = saturate((distance - (size - pixel.line)) * pixel.radius + 0.5);
    let alpha = mix(inside, LINE_ALPHA, is_line);
    let covers = saturate((size - distance) * pixel.radius + 0.5);
    let edge_covers = saturate((size + EDGE * pixel.line - distance) * pixel.radius + 0.5) - covers;
    let over = vec4f(vec3f(alpha * covers), alpha * covers + LINE_ALPHA * edge_covers);
    return over + under * (1 - over.a);
}

@fragment
fn fragment(pixel: Pixel) -> @location(0) vec4f {
    let color = disc(vec4f(0), length(pixel.at), 1, pixel.inside, pixel);
    if pixel.knob.z > 0 {
        return disc(color, length(pixel.at - pixel.knob.xy), pixel.knob.z, pixel.inside * KNOB, pixel);
    }
    return color;
}
