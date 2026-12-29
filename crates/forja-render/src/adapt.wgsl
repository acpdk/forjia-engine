// How bright a picture is, and the exposure that follows it as an eye does.

struct Follow {
    least: f32,
    most: f32,
    // Seconds in which nine tenths of the way are done when it gets brighter and when it gets
    // darker. 0 is at once, as in the first picture.
    brighten: f32,
    darken: f32,
    // Seconds since the last picture.
    seconds: f32,
}
// The light of the scene, or the cells with its brightness.
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;
@group(0) @binding(2) var last: texture_2d<f32>;
@group(0) @binding(3) var<uniform> follow: Follow;

// Cells of a side of the picture; `adapt.rs` has the same number.
const CELLS: u32 = 32;
// Places of a side of a cell where the light is read.
const PLACES: u32 = 4;
// The darkest and the brightest light that is told apart, as powers of 2.
const DARKEST = -10.0;
const BRIGHTEST = 14.0;
const STEPS: u32 = 64;
// The light of a middle grey.
const GREY = 0.18;
// The darkest and the brightest cells do not count, so that neither a lamp nor a dark corner decides.
const LEFT_OUT = 0.1;
// The share of the way to a middle grey, as powers of 2: a bright place still looks brighter than a
// dark one, as an eye sees them.
const HOW_FAR = 0.6;

// One triangle that covers the whole target.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return vec4f(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1);
}

// The brightness of a cell, as a power of 2. A mean of powers is what an eye sees: one very bright
// pixel counts little.
@fragment
fn measure(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    var sum = 0.0;
    for (var index = 0u; index < PLACES * PLACES; index++) {
        let place = (vec2f(f32(index % PLACES), f32(index / PLACES)) + 0.5) / f32(PLACES);
        let at = (floor(clip.xy) + place) / f32(CELLS);
        let light = textureSampleLevel(source, smoothly, at, 0).rgb;
        let bright = dot(light, vec3f(0.2126, 0.7152, 0.0722));
        sum += log2(clamp(bright, exp2(DARKEST), exp2(BRIGHTEST)));
    }
    return vec4f(sum / f32(PLACES * PLACES), 0, 0, 1);
}

// The mean of the cells without the darkest and the brightest.
fn middle_brightness() -> f32 {
    // How many cells have each brightness. One between two steps is shared, so that nothing jumps.
    var counts: array<f32, STEPS>;
    for (var index = 0u; index < CELLS * CELLS; index++) {
        let cell = textureLoad(source, vec2u(index % CELLS, index / CELLS), 0).r;
        let place = clamp((cell - DARKEST) / (BRIGHTEST - DARKEST), 0, 1) * f32(STEPS - 1);
        let step = min(u32(place), STEPS - 2);
        let share = place - f32(step);
        counts[step] += 1 - share;
        counts[step + 1] += share;
    }
    let all = f32(CELLS * CELLS);
    let counted = all * (1 - 2 * LEFT_OUT);
    var to_skip = all * LEFT_OUT;
    var to_count = counted;
    var sum = 0.0;
    for (var step = 0u; step < STEPS; step++) {
        let used = clamp(counts[step] - to_skip, 0, to_count);
        to_skip = max(to_skip - counts[step], 0);
        to_count -= used;
        sum += used * f32(step);
    }
    return DARKEST + sum / counted / f32(STEPS - 1) * (BRIGHTEST - DARKEST);
}

// The exposure of this picture, which goes on as powers of 2.
@fragment
fn adapt() -> @location(0) vec4f {
    let asked = HOW_FAR * (log2(GREY) - middle_brightness());
    let wanted = clamp(asked, log2(follow.least), log2(follow.most));
    let before = log2(textureLoad(last, vec2u(0), 0).r);
    let whole = select(follow.darken, follow.brighten, wanted > before);
    if whole <= 0 { return vec4f(exp2(wanted), 0, 0, 1); }
    // Two steps go as far as one twice as long, so it does not matter how many pictures there are in
    // a second.
    let share = 1 - pow(0.1, follow.seconds / whole);
    return vec4f(exp2(mix(before, wanted, share)), 0, 0, 1);
}
