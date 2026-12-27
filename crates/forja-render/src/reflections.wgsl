// Folds what a room sees to all sides in a square, and makes the copies for rough surfaces.
@group(0) @binding(0) var sides: texture_cube<f32>;
@group(0) @binding(1) var finer: texture_2d<f32>;
@group(0) @binding(2) var smoothing: sampler;

const SAMPLES = 48;
// The side of the finest square is 2 to this.
const FINEST = 8;
// Copies after the finest, as in `reflections.rs`.
const COPIES = 5.0;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// The direction of a pixel: the way back of `fold`.
fn unfold(pixel: vec4f, side: f32) -> vec3f {
    let at = (pixel.xy - 0.5) / (side - 1) * 2 - 1;
    let height = 1 - abs(at.x) - abs(at.y);
    let turned = (1 - abs(at.yx)) * select(vec2f(-1), vec2f(1), at >= vec2f(0));
    let flat = select(turned, at, height >= 0);
    return normalize(vec3f(flat.x, height, flat.y));
}

@fragment
fn finest(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    // The scene is seen through a mirror in a cube, so its first axis goes the other way.
    let toward = unfold(pixel, exp2(f32(FINEST))) * vec3f(-1, 1, 1);
    return textureSampleLevel(sides, smoothing, toward, 0);
}

// How far from the mirror a surface of a roughness spreads what it reflects, in radians.
fn spread(level: f32) -> f32 {
    let roughness = level / COPIES;
    return roughness * roughness;
}

@fragment
fn rougher(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let side = f32(textureDimensions(finer).x);
    let level = f32(FINEST + 1) - log2(side);
    // The finer copy is already spread, so this adds only the rest.
    let wide = spread(level);
    let narrow = spread(level - 1);
    let missing = sqrt(wide * wide - narrow * narrow);
    let toward = unfold(pixel, side / 2);
    let across = normalize(cross(toward, select(vec3f(1, 0, 0), vec3f(0, 1, 0), abs(toward.y) < 0.9)));
    let up = cross(toward, across);
    var sum = vec3f(0);
    for (var index = 0; index < SAMPLES; index++) {
        // Turns by the golden angle, further each time, as thick as a bell.
        let part = (f32(index) + 0.5) / f32(SAMPLES);
        let away = min(missing * sqrt(-2 * log(1 - part)), 1.5);
        let turn = f32(index) * 2.3999632;
        let aside = (across * cos(turn) + up * sin(turn)) * sin(away);
        let seen = toward * cos(away) + aside;
        sum += textureSampleLevel(finer, smoothing, fold(seen, side), 0).rgb;
    }
    return vec4f(sum / f32(SAMPLES), 1);
}
