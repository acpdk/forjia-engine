@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// Leaves the nearest depth in what is skipped, so nothing is drawn there.
@fragment
fn mask(@builtin(position) at: vec4f) {
    if !is_skipped(vec2i(at.xy)) { discard; }
}

@group(0) @binding(0) var light: texture_2d<f32>;
@group(0) @binding(1) var depths: texture_depth_2d;

struct Filled {
    @location(0) light: vec4f,
    @builtin(frag_depth) depth: f32,
}

// Mixes the computed pixels around each skipped one.
@fragment
fn fill(@builtin(position) at: vec4f) -> Filled {
    let pixel = vec2i(at.xy);
    if !is_skipped(pixel) {
        return Filled(textureLoad(light, pixel, 0), textureLoad(depths, pixel, 0));
    }
    let last = vec2i(textureDimensions(light)) - 1;
    var sum = vec4f(0);
    var total = 0.0;
    var best = 0.0;
    var depth = 1.0;
    // The nearest pixels of the 4 blocks beside this one, or else of the 4 at its corners: with a half
    // the first are always computed, and with a quarter the first or the others.
    let start = (pixel / 2) * 2;
    for (var index = 0; index < 8; index++) {
        if index == 4 && total > 0 { break; }
        let after = vec2i(index & 1, (index >> 1) & 1);
        var place = select(start - 1, start + 2, after == vec2i(1));
        if index < 2 { place.y = pixel.y; } else if index < 4 {
            place = vec2i(pixel.x, select(start.y - 1, start.y + 2, index == 3));
        }
        if any(place < vec2i(0)) || any(place > last) || is_skipped(place) { continue; }
        let away = vec2f(place - pixel);
        let share = 1 / dot(away, away);
        let found = textureLoad(light, place, 0);
        // Tamed, so that a very bright pixel does not spread.
        let weight = share / (1 + max(found.r, max(found.g, found.b)));
        sum += found * weight;
        total += weight;
        if share > best {
            best = share;
            depth = textureLoad(depths, place, 0);
        }
    }
    return Filled(sum / max(total, 0.00001), depth);
}
