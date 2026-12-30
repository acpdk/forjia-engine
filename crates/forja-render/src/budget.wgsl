// EXPERIMENT. Light of the last picture that this one can use again, so that only the rest is drawn.
@group(0) @binding(0) var depths: texture_depth_2d;
@group(0) @binding(1) var history: texture_2d<f32>;
@group(0) @binding(2) var changed: texture_2d<f32>;
@group(0) @binding(3) var<uniform> numbers: Numbers;
@group(0) @binding(4) var light: texture_2d<f32>;
@group(0) @binding(5) var half_depths: texture_depth_2d;
@group(0) @binding(6) var shares: texture_2d<f32>;
@group(0) @binding(7) var picked: texture_2d<f32>;

struct Numbers {
    to_last: mat4x4f,
    // Pictures drawn, how many of them until each place is drawn again, whether there is a last one,
    // and the change of light that draws a block again.
    count: f32, period: f32, has_last: f32, limit: f32,
}

const NEAR = 0.1;
const FAR = 1000.0;
const LEAST = 0.02;
const MOST = 12.0;
const BLOCK = 8;

fn metres(depth: f32) -> f32 { return NEAR * FAR / (FAR - depth * (FAR - NEAR)); }

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// Pixels of the surfaces to a side of each one of the light: 1 or 2.
fn scale(size: vec2i, small: vec2i) -> i32 { return select(1, 2, size.x > small.x + 1); }

struct Picked {
    // Light of the last picture and its distance now, 0 when there is none.
    @location(0) light: vec4f,
    // 0 hides what is drawn there: its light is used again.
    @builtin(frag_depth) depth: f32,
}

@fragment
fn pick(@builtin(position) clip: vec4f) -> Picked {
    let pixel = vec2i(clip.xy);
    let small = vec2i(textureDimensions(history));
    let size = vec2i(textureDimensions(depths));
    let place = min(pixel * scale(size, small), size - 1);
    let depth = textureLoad(depths, place, 0);
    if numbers.has_last == 0 || depth == 1 { return Picked(vec4f(0), 1); }
    let own = metres(depth);
    // How much the distance changes from a pixel to the next on the same surface.
    let l = abs(metres(textureLoad(depths, max(place - vec2i(1, 0), vec2i(0)), 0)) - own);
    let r = abs(metres(textureLoad(depths, min(place + vec2i(1, 0), size - 1), 0)) - own);
    let u = abs(metres(textureLoad(depths, max(place - vec2i(0, 1), vec2i(0)), 0)) - own);
    let d = abs(metres(textureLoad(depths, min(place + vec2i(0, 1), size - 1), 0)) - own);
    let slope = min(l, r) + min(u, d);
    let part = clip.xy / vec2f(small) * 2 - 1;
    let last = numbers.to_last * vec4f(part.x, -part.y, depth, 1);
    let there = last.xyz / last.w;
    let at = (vec2f(there.x, -there.y) * 0.5 + 0.5) * vec2f(small);
    if any(at < vec2f(0)) || any(at >= vec2f(small)) || there.z <= 0 { return Picked(vec4f(0), 1); }
    let away = metres(there.z);
    let start = vec2i(floor(at - 0.5 + 0.001));
    let inside = saturate(at - 0.5 - vec2f(start));
    var sum = vec4f(0);
    for (var index = 0; index < 4; index++) {
        let step = vec2i(index & 1, index >> 1);
        let found = textureLoad(history, clamp(start + step, vec2i(0), small - 1), 0);
        let near = mix(1 - inside, inside, vec2f(step));
        let is_same = abs(found.a - away) < away * 0.004 + min(slope, away * 0.05) * 1.5;
        sum += vec4f(found.rgb, 1) * near.x * near.y * select(0.0, 1.0, is_same);
    }
    if sum.a < 0.4 { return Picked(vec4f(0), 1); }
    let old = vec4f(sum.rgb / sum.a, own);
    // Whole groups of 2 x 2, which is what a graphics card draws at once.
    let group = pixel / 2;
    let turn = (group.x + (group.y & 3) * 2 + (group.y >> 2) * 3) + ((group.x >> 1) & 1) * 4;
    let is_turn = turn % i32(numbers.period) == i32(numbers.count) % i32(numbers.period);
    let blocks = vec2i(textureDimensions(changed));
    var change = 0.0;
    let middle = vec2i(at) / BLOCK;
    for (var index = 0; index < 9; index++) {
        let other = clamp(middle + vec2i(index % 3 - 1, index / 3 - 1), vec2i(0), blocks - 1);
        change = max(change, textureLoad(changed, other, 0).r * select(0.7, 1.0, index == 4));
    }
    return Picked(old, select(0.0, 1.0, is_turn || change > numbers.limit));
}

fn share_at(pixel: vec2i) -> vec3f {
    let share = textureLoad(shares, pixel, 0);
    return select(vec3f(1), max(share.rgb, vec3f(LEAST)), share.a > 0);
}

// A highlight as small as a pixel lasts one picture, so it must not be kept, nor what is not a number.
fn kept(light: vec3f) -> vec3f {
    let most = max(light.r, max(light.g, light.b));
    if !(most >= 0 && most < 60000) { return vec3f(0); }
    return light * min(1.0, MOST / max(most, 0.001));
}

// The light without the colour of the surface, and how far it is: of this picture or of the last.
@fragment
fn merge(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(clip.xy);
    let last = vec2i(textureDimensions(depths)) - 1;
    let depth = textureLoad(half_depths, pixel, 0);
    if depth == 0 { return textureLoad(picked, pixel, 0); }
    let own = metres(depth);
    if scale(last + 1, vec2i(textureDimensions(light))) == 1 {
        return vec4f(kept(textureLoad(light, pixel, 0).rgb / share_at(pixel)), own);
    }
    var sum = vec4f(0);
    for (var index = 0; index < 4; index++) {
        let place = min(pixel * 2 + vec2i(index & 1, index >> 1), last);
        let away = metres(textureLoad(depths, place, 0));
        sum += vec4f(share_at(place), 1) * (0.0001 + exp(-abs(away - own) / (own * 0.01)));
    }
    return vec4f(kept(textureLoad(light, pixel, 0).rgb * sum.a / sum.rgb), own);
}

// How much the light of a block changed, where both are known. `light` is what `merge` wrote.
@fragment
fn compare(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let start = vec2i(clip.xy) * BLOCK;
    let last = vec2i(textureDimensions(light)) - 1;
    var old = 0.0;
    var new_light = 0.0;
    var count = 0.0;
    for (var index = 0; index < BLOCK * BLOCK; index++) {
        let pixel = min(start + vec2i(index % BLOCK, index / BLOCK), last);
        if textureLoad(half_depths, pixel, 0) == 0 { continue; }
        let before = textureLoad(picked, pixel, 0);
        if before.a == 0 { continue; }
        old += dot(before.rgb, vec3f(0.3, 0.6, 0.1));
        new_light += dot(textureLoad(light, pixel, 0).rgb, vec3f(0.3, 0.6, 0.1));
        count += 1;
    }
    return vec4f(abs(new_light - old) / (max(new_light, old) + 0.02 * count + 0.0001), 0, 0, 1);
}

// Shows what was drawn again.
@fragment
fn show(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    return vec4f(vec3f(select(0.0, 1.0, textureLoad(half_depths, vec2i(clip.xy), 0) != 0)), 1);
}

@group(0) @binding(0) var source: texture_2d<f32>;
@fragment
fn raw(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    return textureLoad(source, min(vec2i(clip.xy) / 2, vec2i(textureDimensions(source)) - 1), 0);
}
