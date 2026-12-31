// Light goes into some things, turns inside and comes out beside: skin, wax, marble, milk, leaves. Those
// are drawn with that light apart, as if they were white. Here it is spread in a picture of half the size, along
// one side and then the other, and joined with what did not leave its pixel and with their colour. Distances are
// those of the scene and not of the picture.

// The light that went in, and how many millimetres it may go in its farthest colour, or 0.
@group(1) @binding(0) var light: texture_2d<f32>;
// The same with half as many pixels along each side, as the step before left it.
@group(1) @binding(1) var small: texture_2d<f32>;
// The colour, and the share of those millimetres that green and blue go.
@group(1) @binding(2) var colors: texture_2d<f32>;
@group(1) @binding(3) var depths: texture_depth_2d;
// The first, the third and the fourth for each sample, when each pixel has several.
@group(1) @binding(4) var samples: texture_multisampled_2d<f32>;
@group(1) @binding(5) var sample_colors: texture_multisampled_2d<f32>;
@group(1) @binding(6) var sample_depths: texture_depth_multisampled_2d;

// Most places looked at to each side of a pixel, fewer where the light only reaches some pixels, how many pixels
// there are for each, and how many times the distance of `softness` the last is.
const LOOKS = 7.0;
const PIXELS_FOR_LOOK = 1.5;
const FARTHEST = 3.0;
// Light goes in three bells, those that a thick, matt and turbid thing leaves, fitted to the red of real skin
// (d'Eon and Luebke, 2007): the share of each, and its variance with the distance of `softness` as the unit.
const SHARES = vec3f(0.30, 0.30, 0.40);
const VARIANCES = vec3f(0.004, 0.12, 1.0);

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

fn reach_at(pixel: vec2i, most: f32) -> vec3f {
    let packed = u32(textureLoad(colors, pixel, 0).a * 255 + 0.5);
    return most * vec3f(1, f32(packed >> 4) / 15, f32(packed & 15) / 15) + 0.01;
}

// Pixels of the whole picture that a millimetre takes so far away.
fn pixels_at(away: f32) -> f32 {
    let row = vec3f(view.view_projection[0].x, view.view_projection[1].x, view.view_projection[2].x);
    return length(row) * f32(textureDimensions(light).x) / 2 / select(1.0, away, view.eye.w > 0) / 1000;
}

// The share of each bell that is wide enough to spread between pixels. The rest stays in its own.
fn wide_bells(reach: f32, pixels: f32) -> vec3f {
    return SHARES * smoothstep(vec3f(0.5), vec3f(1.5), sqrt(VARIANCES) * reach * pixels);
}

// How much of the light arrives so far, squared, for one colour. `more` is for the width that a look stands for.
fn share_beside(square: f32, unit: f32, bells: vec3f, more: f32) -> f32 {
    let wide = VARIANCES * unit + more;
    return dot(bells, exp(-0.5 * square / wide) * inverseSqrt(wide));
}

fn look_away(index: f32, looks: f32, farthest: f32) -> f32 {
    let part = index / looks;
    return farthest * part * abs(part);
}

struct Gathered {
    @location(0) light: vec4f,
    @location(1) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

// The mean of the samples of each pixel that light goes into.
@fragment
fn gather(@builtin(position) at: vec4f) -> Gathered {
    let pixel = vec2i(at.xy);
    var light = vec4f(0);
    var color = vec4f(0);
    var count = 0.0;
    var depth = 1.0;
    for (var index = 0; index < 4; index++) {
        let found = textureLoad(samples, pixel, index);
        if found.a <= 0 { continue; }
        let own = textureLoad(sample_colors, pixel, index);
        light = vec4f(light.rgb + found.rgb, found.a);
        color = vec4f(color.rgb + own.rgb, own.a);
        depth = min(depth, textureLoad(sample_depths, pixel, index));
        count += 1;
    }
    if count == 0 { discard; }
    return Gathered(vec4f(light.rgb / count, light.a), vec4f(color.rgb / count, color.a), depth);
}

// Joins pixels in fours. Each small one stands where its first is.
@fragment
fn shrink(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let first = vec2i(at.xy) * 2;
    let own = textureLoad(light, first, 0);
    if own.a <= 0 { discard; }
    var sum = vec4f(own.rgb, 1);
    for (var index = 1; index < 4; index++) {
        let beside = textureLoad(light, first + vec2i(index & 1, index >> 1), 0);
        if beside.a > 0 { sum += vec4f(beside.rgb, 1); }
    }
    return vec4f(sum.rgb / sum.w, own.a);
}

fn spread_along(at: vec2f, side: vec2i) -> vec4f {
    let pixel = vec2i(at);
    let own = textureLoad(small, pixel, 0);
    if own.a <= 0 { discard; }
    let away = metres_away(textureLoad(depths, pixel * 2, 0));
    let whole_pixels = pixels_at(away);
    let pixels = whole_pixels / 2;
    let farthest = own.a * FARTHEST;
    if pixels * farthest < 0.5 { return own; }
    let reach = reach_at(pixel * 2, own.a);
    let red = wide_bells(reach.r, whole_pixels);
    let green = wide_bells(reach.g, whole_pixels);
    let blue = wide_bells(reach.b, whole_pixels);
    let size = vec2i(textureDimensions(small));
    let looks = clamp(ceil(pixels * farthest / PIXELS_FOR_LOOK), 1.0, LOOKS);
    let last = i32(looks);
    var whole = vec3f(0.00001);
    var sum = own.rgb * whole;
    for (var index = -last; index <= last; index++) {
        let look = f32(index);
        let step = i32(round(look_away(look, looks, farthest) * pixels));
        let to = pixel + side * step;
        if any(to < vec2i(0)) || any(to >= size) { continue; }
        let found = textureLoad(small, to, 0);
        if found.a <= 0 { continue; }
        // What is before or behind is farther, as the other side of a nose.
        let deep = (metres_away(textureLoad(depths, to * 2, 0)) - away) * 1000;
        let width = max(look_away(look + 0.5, looks, farthest) - look_away(look - 0.5, looks, farthest), 1 / pixels);
        let real = f32(step) / pixels;
        let square = real * real + deep * deep;
        let more = width * width / 12;
        let share = width * vec3f(
            share_beside(square, reach.r * reach.r, red, more),
            share_beside(square, reach.g * reach.g, green, more),
            share_beside(square, reach.b * reach.b, blue, more));
        sum += found.rgb * share;
        whole += share;
    }
    return vec4f(sum / whole, own.a);
}

@fragment
fn across(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return spread_along(at.xy, vec2i(1, 0));
}

@fragment
fn down(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return spread_along(at.xy, vec2i(0, 1));
}

struct CameOut {
    @location(0) light: vec4f,
    @builtin(sample_mask) samples: u32,
}

// Adds to the picture the light that comes out.
@fragment
fn come_out(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return light_out(vec2i(at.xy));
}

// The same, only for the samples of the pixel that it comes out of.
@fragment
fn come_out_of_samples(@builtin(position) at: vec4f) -> CameOut {
    let pixel = vec2i(at.xy);
    var out = CameOut(light_out(pixel), 0);
    for (var index = 0; index < 4; index++) {
        if textureLoad(samples, pixel, index).a > 0 { out.samples |= 1u << u32(index); }
    }
    return out;
}

fn light_out(pixel: vec2i) -> vec4f {
    let own = textureLoad(light, pixel, 0);
    if own.a <= 0 { discard; }
    let color = textureLoad(colors, pixel, 0).rgb;
    let away = metres_away(textureLoad(depths, pixel, 0));
    let pixels = pixels_at(away);
    let reach = reach_at(pixel, own.a);
    let share = vec3f(
        dot(wide_bells(reach.r, pixels), vec3f(1)),
        dot(wide_bells(reach.g, pixels), vec3f(1)),
        dot(wide_bells(reach.b, pixels), vec3f(1)));
    if share.r <= 0 { return vec4f(own.rgb * color * color, 0); }
    // The four small pixels around, less those that are before or behind. A small one is in the middle of its four.
    let place = (vec2f(pixel) - 0.5) / 2;
    let first = vec2i(floor(place));
    let part = place - floor(place);
    let size = vec2i(textureDimensions(small));
    var sum = vec4f(own.rgb, 1) * 0.0001;
    for (var index = 0; index < 4; index++) {
        let corner = vec2i(index & 1, index >> 1);
        let to = first + corner;
        if any(to < vec2i(0)) || any(to >= size) { continue; }
        let found = textureLoad(small, to, 0);
        if found.a <= 0 { continue; }
        let deep = (metres_away(textureLoad(depths, to * 2, 0)) - away) * 1000 / own.a;
        let near = mix(1 - part, part, vec2f(corner));
        sum += vec4f(found.rgb, 1) * near.x * near.y / (1 + deep * deep);
    }
    return vec4f(mix(own.rgb, sum.rgb / sum.w, share) * color * color, 0);
}
