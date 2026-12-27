struct Place {
    // Where the picture starts in the window; below 0 when it does not fit.
    start: vec2i,
    // Pixels of the window for each side of a pixel of the picture.
    scale: i32,
}
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> place: Place;

// One triangle that covers the whole window.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    return vec4f(corner * 4 - 1, 0, 1);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let inside = vec2i(position.xy) - place.start;
    let pixel = inside / place.scale;
    if any(inside < vec2i(0)) || any(pixel >= vec2i(textureDimensions(picture))) {
        return vec4f(0, 0, 0, 1);
    }
    return textureLoad(picture, pixel, 0);
}
