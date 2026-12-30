// EXPERIMENT. How much of each tile of 16 x 16 pixels to compute, from the last picture: "Visually
// Lossless Content and Motion Adaptive Shading in Games" of Yang and others, 2019, and where to look.
struct Numbers {
    to_last: mat4x4f,
    // Where the character is, from 0 to 1, its radius in heights, and 1 if there is one.
    character: vec4f,
    // Step, width / height, difference that is seen in the middle, and how much more at the corners.
    more: vec4f,
    // 1 to use the contrast, 1 to use the motion, a rate for everything (or below 0), height.
    uses: vec4f,
}
@group(0) @binding(0) var last: texture_2d<f32>;
@group(0) @binding(1) var last_depths: texture_depth_2d;
@group(0) @binding(2) var<uniform> numbers: Numbers;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// Close to what the eye sees of the light.
fn seen(pixel: vec2i) -> f32 {
    let size = vec2i(textureDimensions(last)) - 1;
    let color = textureLoad(last, clamp(pixel, vec2i(0), size), 0).rgb;
    let light = dot(max(color, vec3f(0)), vec3f(0.2126, 0.7152, 0.0722));
    return sqrt(light / (1 + light));
}

@fragment
fn choose(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let step = numbers.more.x;
    if numbers.uses.z >= 0 { return vec4f(numbers.uses.z, step, 0, 1); }
    let height = numbers.uses.w;
    let at = clip.xy * 16 / (vec2f(numbers.more.y, 1) * height);
    // How far the eye is supposed to be, in heights of the picture.
    let from_middle = length((at - 0.5) * vec2f(numbers.more.y, 1)) - 0.22;
    let from_character = length((at - numbers.character.xy) * vec2f(numbers.more.y, 1)) - numbers.character.z;
    let away = min(from_middle, select(10.0, from_character, numbers.character.w > 0));
    let focus = saturate(away / 0.6);
    let threshold = numbers.more.z * mix(1.0, numbers.more.w, focus);

    // Where the tile was in the last picture.
    let sides = vec2f(textureDimensions(last_depths));
    let depth = textureLoad(last_depths, clamp(vec2i(at * sides), vec2i(0), vec2i(sides) - 1), 0);
    let before = numbers.to_last * vec4f(at.x * 2 - 1, 1 - at.y * 2, depth, 1);
    let old = vec2f(before.x / before.w + 1, 1 - before.y / before.w) / 2;
    let speed = length((old - at) * vec2f(numbers.more.y, 1)) * height;
    // What was not in the picture is computed whole.
    if any(old < vec2f(0)) || any(old > vec2f(1)) { return vec4f(0, step, 0, 1); }

    var error = 1.0;
    if numbers.uses.x > 0 {
        // Difference between neighbours, as the root of its mean square, in the tile and a bit around.
        let start = vec2i(old * vec2f(textureDimensions(last))) - 12;
        var sum = 0.0;
        for (var index = 0; index < 64; index++) {
            let place = start + vec2i(index & 7, index >> 3) * 3;
            let own = seen(place);
            let step = vec2f(own - seen(place + vec2i(1, 0)), own - seen(place + vec2i(0, 1)));
            sum += dot(step, step) / 2;
        }
        error = sqrt(sum / 64) / 2;
    }
    var half_seen = 1.0;
    var quarter_seen = 2.13;
    if numbers.uses.y > 0 {
        half_seen = pow(1 / (1 + pow(1.05 * speed, 3.1)), 0.35);
        quarter_seen = 2.13 * pow(1 / (1 + pow(0.55 * speed, 2.41)), 0.49);
    }
    var rate = 0.0;
    if error * half_seen < threshold { rate = 1.0; }
    if error * quarter_seen < threshold { rate = 2.0; }
    return vec4f(rate, step, focus, 1);
}
