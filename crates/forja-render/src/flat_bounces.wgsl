// The light that bounces across x and y in a flat level: radiance cascades over a small map of what stops
// the light. Each cascade has a quarter of the probes of the one before, four times its directions, and
// looks from where that one ends to four times as far.

struct Numbers {
    // Cells of the map.
    size: vec2f,
    // Which cascade it is, and which is the last one.
    cascade: i32,
    last: i32,
    // Cells between two probes of the first cascade, cells of the map that one of `outer` measures, the copy
    // of the map whose cells are as large as those of `backs`, and how many times the nearest light counts
    // inside of things.
    spacing: vec4f,
    top: vec4f,
    horizon: vec4f,
    // The last number is 1 when there is a sky, and else all of them are the light from all sides.
    ground: vec4f,
}
@group(0) @binding(0) var<uniform> numbers: Numbers;
// The light that each cell sends, and whether it stops the light. Its copies have the most of four.
@group(0) @binding(1) var map: texture_2d<f32>;
@group(0) @binding(2) var next: texture_2d<f32>;
@group(0) @binding(3) var smoothly: sampler;
// The same as `map` with much larger cells, of four times its sides around it.
@group(0) @binding(4) var outer: texture_2d<f32>;
// The light of the lamps on what is behind and does not stop them.
@group(0) @binding(5) var backs: texture_2d<f32>;

// How far the first cascade looks, for each cell between its probes.
const FIRST_LENGTH = 1.5;
// Of the light of what is behind, the share that the rest receives, and the cells in which most of it is lost.
const BACK_SHARE = 1.2;
const BACK_REACH = 41.0;
const TURN = 6.2831853;
// Light that is left in each copy, four times as large, that the inside of things has to look in.
const DEEPER = 0.74;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return vec4f(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1);
}

// The mean light of four cells, and whether any stops it, so that what is empty is crossed in one step.
@fragment
fn halve(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let first = vec2i(pixel.xy) * 2;
    let a = textureLoad(map, first, 0);
    let b = textureLoad(map, first + vec2i(1, 0), 0);
    let c = textureLoad(map, first + vec2i(0, 1), 0);
    let d = textureLoad(map, first + vec2i(1, 1), 0);
    return vec4f((a.rgb + b.rgb + c.rgb + d.rgb) / 4, max(max(a.a, b.a), max(c.a, d.a)));
}

// As `sky_from` in `light.wgsl`, for something that is half as wide as the sky.
fn sky(toward: vec2f) -> vec3f {
    if numbers.ground.w == 0 { return numbers.top.rgb; }
    let above = mix(numbers.horizon.rgb, numbers.top.rgb, saturate(-toward.y) * 0.8);
    return mix(above, numbers.ground.rgb, saturate(0.5 + toward.y * 2));
}

// What is seen beyond the map.
fn trace_outer(start: vec2f, toward: vec2f) -> vec3f {
    var at = (start + numbers.size * 1.5) / numbers.spacing.y;
    let size = vec2f(textureDimensions(outer));
    for (var index = 0; index < 64; index++) {
        if any(at < vec2f(0)) || any(at >= size) { return sky(toward); }
        var cell = vec2i(at);
        let found = textureLoad(outer, cell, 0);
        if found.a >= 0.5 { return found.rgb; }
        // Four by four when they are empty.
        let level = select(0, 2, textureLoad(outer, cell >> vec2u(2), 2).a < 0.5);
        cell = cell >> vec2u(u32(level));
        let edge = (vec2f(cell) + select(vec2f(0), vec2f(1), toward > vec2f(0))) * f32(1 << u32(level));
        let away = (edge - at) / toward;
        at += toward * (max(min(away.x, away.y), 0) + 0.002);
    }
    return vec3f(0);
}

// The light that is seen between two distances, and 1 when nothing is seen beyond.
fn trace(start: vec2f, toward: vec2f, from_: f32, to: f32) -> vec4f {
    var t = from_;
    var level = 2;
    var sum = vec3f(0);
    let shift = i32(numbers.spacing.z);
    let deepest = i32(textureNumLevels(map)) - 1;
    for (var index = 0; index < 96; index++) {
        if t >= to { return vec4f(sum, 0); }
        let at = start + toward * t;
        if any(at < vec2f(0)) || any(at >= numbers.size) { return vec4f(sum + trace_outer(at, toward), 1); }
        let cell = vec2i(at) >> vec2u(u32(level));
        let found = textureLoad(map, cell, level);
        if found.a >= 0.5 {
            if level == 0 { return vec4f(sum + found.rgb, 1); }
            level--;
            continue;
        }
        let side = f32(1 << u32(level));
        let edge = (vec2f(cell) + select(vec2f(0), vec2f(1), toward > vec2f(0))) * side;
        let away = (edge - at) / toward;
        let gone = min(max(min(away.x, away.y), 0) + 0.002, to - t + 0.001);
        // What is behind lights the air before it, and less the farther it is.
        let coarser = max(level, shift);
        let near = exp(-t / BACK_REACH) - exp(-(t + gone) / BACK_REACH);
        sum += textureLoad(backs, vec2i(at) >> vec2u(u32(coarser)), coarser - shift).rgb * near * BACK_SHARE;
        t += gone;
        level = min(level + 1, deepest);
    }
    return vec4f(sum, 0);
}

// The light of a ray of this cascade, one of so many around, and what the next one knows beyond it.
fn light_of(probe: vec2f, index: i32) -> vec3f {
    let count = 4 << u32(2 * numbers.cascade);
    let angle = (f32(index) + 0.5) / f32(count) * TURN;
    let toward = vec2f(cos(angle), -sin(angle));
    let grown = f32(1 << u32(2 * numbers.cascade));
    let length = FIRST_LENGTH * numbers.spacing.x;
    let start = length * (grown - 1) / 3;
    let spacing = numbers.spacing.x * f32(1 << u32(numbers.cascade));
    let seen = trace(probe * spacing - 0.5 + 0.01, toward, start, select(start + length * grown, 100000.0, numbers.cascade == numbers.last));
    if seen.a > 0 { return seen.rgb; }
    if numbers.cascade == numbers.last { return seen.rgb + sky(toward); }
    // The group of directions of the next cascade that this ray splits in.
    let across = 2 << u32(numbers.cascade);
    let size = vec2f(textureDimensions(next));
    let probes = size / f32(across);
    let at = clamp(probe / 2, vec2f(0.5), probes - 0.5);
    let corner = vec2f(vec2i(index % across, index / across)) * probes;
    return seen.rgb + textureSampleLevel(next, smoothly, (corner + at) / size, 0).rgb;
}

// The light that arrives from each group of four directions.
@fragment
fn cascade(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let across = 1 << u32(numbers.cascade);
    let probes = vec2i(numbers.size / numbers.spacing.x) / across;
    let group = vec2i(pixel.xy) / probes;
    let probe = vec2f(vec2i(pixel.xy) % probes) + 0.5;
    let first = (group.y * across + group.x) * 4;
    var sum = vec3f(0);
    for (var index = 0; index < 4; index++) { sum += light_of(probe, first + index); }
    return vec4f(sum / 4, 1);
}

// The first one keeps its four directions apart, each in a quarter. Inside of things there is nothing yet.
@fragment
fn first(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let probes = vec2i(numbers.size / numbers.spacing.x);
    let group = vec2i(pixel.xy) / probes;
    let probe = vec2f(vec2i(pixel.xy) % probes) + 0.5;
    if textureLoad(map, vec2i(probe * numbers.spacing.x - 0.5), 0).a >= 0.5 { return vec4f(0); }
    return vec4f(light_of(probe, group.y * 2 + group.x), 1);
}

@fragment
fn shrink(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    return textureSampleLevel(map, smoothly, pixel.xy * 2 / vec2f(textureDimensions(map)), 0);
}

// Takes the light into things from around them, less the deeper it goes.
@fragment
fn fill(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    var sum = textureLoad(map, vec2i(pixel.xy), 0);
    let whole = vec2f(textureDimensions(map)) / 2;
    let quarter = floor(pixel.xy / whole);
    let within = pixel.xy - quarter * whole;
    var left = 1.0;
    for (var level = 1; level < i32(textureNumLevels(map)) && sum.a < 0.99; level++) {
        left *= DEEPER;
        let side = f32(1 << u32(level));
        let size = whole / side;
        let at = clamp(within / side, vec2f(0.5), size - 0.5) + quarter * size;
        let more = textureSampleLevel(map, smoothly, at / (size * 2), f32(level));
        let known = saturate(more.a * numbers.spacing.w);
        sum += vec4f(more.rgb / max(more.a, 0.001) * left, 1) * known * (1 - sum.a);
    }
    return vec4f(sum.rgb, 1);
}

// Some of the way from the light of `next` to that of `map`. The numbers are the probes of a quarter, how
// many of them the second one is moved to the right and down, and how much of the way is gone.
@fragment
fn blend(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let last = textureLoad(map, vec2i(pixel.xy), 0);
    let probes = vec2i(numbers.size);
    let quarter = vec2i(pixel.xy) / probes;
    let before = vec2i(textureDimensions(next)) / 2;
    let at = vec2i(pixel.xy) - quarter * probes + vec2i(numbers.spacing.xy);
    if any(at < vec2i(0)) || any(at >= before) { return last; }
    return mix(textureLoad(next, at + quarter * before, 0), last, numbers.spacing.z);
}
