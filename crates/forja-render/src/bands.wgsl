// Put before the shaders that write the last colours of a picture.

// Between a byte and the next there is no colour, so a smooth change shows bands. Each pixel rounds
// up or down in its own place, always the same, and together they show the colour between both.
// The places are the "interleaved gradient noise" of the same presentation. A colour that a byte
// shows exactly does not change.
fn without_bands(light: vec3f, pixel: vec2f) -> vec3f {
    let color = clamp(light, vec3f(0), vec3f(1));
    let bytes = select(1.055 * pow(color, vec3f(1 / 2.4)) - 0.055, color * 12.92, color < vec3f(0.0031308));
    let place = fract(52.9829189 * fract(dot(floor(pixel), vec2f(0.06711056, 0.00583715))));
    // Rounded here: Direct3D and Metal are off by up to a tenth of a byte, and black would not be black.
    let moved = saturate(round(bytes * 255 + (place - 0.5) * 0.98) / 255);
    return select(pow((moved + 0.055) / 1.055, vec3f(2.4)), moved / 12.92, moved < vec3f(0.04045));
}

