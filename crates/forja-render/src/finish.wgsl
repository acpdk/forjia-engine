// Turns the light of the scene into a picture.

struct Look {
    exposure: f32,
    glow: f32,
    // 1 when the scene asks for a look, 0 to show the light as it is.
    is_asked: f32,
    // 1 when smooth changes of colour must not show bands.
    hides_bands: f32,
    tint: vec3f,
    contrast: f32,
    saturation: f32,
}
// Whether this is the first step, which reads the light of the scene.
override IS_FIRST: bool = false;
// Whether that light is as `few_bits.wgsl` keeps it.
override IS_KEPT: bool = false;
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;
@group(0) @binding(2) var glow: texture_2d<f32>;
@group(0) @binding(3) var<uniform> look: Look;

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
}

// One triangle that covers the whole target.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return Corner(vec4f(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1), corner);
}

// The same as the sampler, which cannot mix what is kept in few bits.
fn read_kept(at: vec2f) -> vec3f {
    let size = vec2i(textureDimensions(source));
    let place = at * vec2f(size) - 0.5;
    let start = floor(place);
    let part = place - start;
    var sum = vec3f(0);
    for (var index = 0; index < 4; index++) {
        let corner = vec2i(index & 1, index >> 1);
        let sides = mix(1 - part, part, vec2f(corner));
        // Most places are the middle of a pixel or the corner of four.
        let share = sides.x * sides.y;
        let pixel = clamp(vec2i(start) + corner, vec2i(0), size - 1);
        sum += from_few_bits(textureLoad(source, pixel, 0).rgb) * share;
    }
    return sum;
}

fn read(at: vec2f) -> vec3f {
    if IS_KEPT { return min(read_kept(at), vec3f(60000)); }
    return min(textureSampleLevel(source, smoothly, at, 0).rgb, vec3f(60000));
}

// Four places and how much they count. In the first step a very bright pixel counts less, so that
// one alone does not flicker as a large stain.
fn group_of(a: vec3f, b: vec3f, c: vec3f, d: vec3f, share: f32) -> vec4f {
    let mean = (a + b + c + d) / 4;
    let bright = select(0.0, max(mean.r, max(mean.g, mean.b)), IS_FIRST);
    return vec4f(mean, 1) * (share / (1 + bright));
}

// Half the size, with the 13 places of "Next Generation Post Processing in Call of Duty: Advanced
// Warfare", so that nothing flickers.
@fragment
fn shrink(in: Corner) -> @location(0) vec4f {
    let step = 1 / vec2f(textureDimensions(source));
    var far: array<vec3f, 9>;
    for (var index = 0; index < 9; index++) {
        far[index] = read(in.at + vec2f(f32(index % 3 - 1), f32(index / 3 - 1)) * 2 * step);
    }
    let a = read(in.at + vec2f(-1, -1) * step);
    let b = read(in.at + vec2f(1, -1) * step);
    let c = read(in.at + vec2f(-1, 1) * step);
    let d = read(in.at + vec2f(1, 1) * step);
    let sum = group_of(a, b, c, d, 0.5)
        + group_of(far[0], far[1], far[3], far[4], 0.125)
        + group_of(far[1], far[2], far[4], far[5], 0.125)
        + group_of(far[3], far[4], far[6], far[7], 0.125)
        + group_of(far[4], far[5], far[7], far[8], 0.125);
    return vec4f(sum.rgb / sum.a, 1);
}

// Twice the size, smoothed with the neighbours.
@fragment
fn grow(in: Corner) -> @location(0) vec4f {
    let step = 1 / vec2f(textureDimensions(source));
    var sum = vec3f(0);
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            let share = f32((2 - abs(x)) * (2 - abs(y))) / 16;
            sum += read(in.at + vec2f(f32(x), f32(y)) * step) * share;
        }
    }
    return vec4f(sum, 1);
}

// The Khronos PBR Neutral tone curve: it takes away the 4 % that every surface reflects, leaves
// colours as they are until near white, and brings there little by little what is brighter.
fn tone(light: vec3f) -> vec3f {
    let start = 0.8 - 0.04;
    let low = min(light.r, min(light.g, light.b));
    let base = light - select(0.04, low - 6.25 * low * low, low < 0.08);
    let peak = max(base.r, max(base.g, base.b));
    if peak < start { return base; }
    let room = 1 - start;
    let new_peak = 1 - room * room / (peak + room - start);
    let white = 1 - 1 / (0.15 * (peak - new_peak) + 1);
    return mix(base * new_peak / peak, vec3f(new_peak), white);
}

// The light with the colour that the scene asks for. It is changed before the tone curve, so that
// nothing is cut.
fn graded(light: vec3f) -> vec3f {
    var color = light * look.exposure * look.tint;
    if look.contrast != 1 {
        // 0.18 is the light of a middle grey.
        color = 0.18 * pow(max(color, vec3f(0)) / 0.18, vec3f(look.contrast));
    }
    let grey = vec3f(dot(color, vec3f(0.2126, 0.7152, 0.0722)));
    return max(mix(grey, color, look.saturation), vec3f(0));
}

@fragment
fn finish(in: Corner) -> @location(0) vec4f {
    let kept = textureLoad(source, vec2u(in.clip.xy), 0).rgb;
    let light = select(kept, from_few_bits(kept), IS_KEPT);
    if look.is_asked == 0 { return vec4f(light, 1); }
    let spread = textureSampleLevel(glow, smoothly, in.at, 0).rgb;
    let color = tone(graded(mix(light, spread, look.glow)));
    if look.hides_bands == 0 { return vec4f(color, 1); }
    return vec4f(without_bands(color, in.clip.xy), 1);
}
