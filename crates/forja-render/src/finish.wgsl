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

fn read(at: vec2f) -> vec3f {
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

@fragment
fn finish(in: Corner) -> @location(0) vec4f {
    let light = textureLoad(source, vec2u(in.clip.xy), 0).rgb;
    if look.is_asked == 0 { return vec4f(light, 1); }
    let spread = textureSampleLevel(glow, smoothly, in.at, 0).rgb;
    let color = tone(graded(mix(light, spread, look.glow)));
    if look.hides_bands == 0 { return vec4f(color, 1); }
    return vec4f(without_bands(color, in.clip.xy), 1);
}
