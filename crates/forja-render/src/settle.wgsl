// Joins what shiny surfaces reflect in one picture after another. What a surface reflects does not move with
// it: it moves like a thing as far behind the surface as the reflected one is before it. `steady.wgsl` follows
// the surface, so what comes here with noise would stay with noise while the camera moves.

struct Settling {
    // From this picture to the scene, from the scene to the last picture, and back.
    to_scene: mat4x4f,
    to_last: mat4x4f,
    last_to_scene: mat4x4f,
    // Where the camera is, and 1 with perspective; without it, the way in which it looks.
    eye: vec4f,
    // 1 when there is a last picture.
    has_last: vec4f,
}
@group(0) @binding(0) var<uniform> steps: Settling;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var shares: texture_2d<f32>;
// What each pixel reflects, and how far it is, or -1.
@group(0) @binding(3) var reflected: texture_2d<f32>;
@group(0) @binding(4) var depths: texture_depth_2d;
// Where each surface looks, and its roughness.
@group(0) @binding(5) var surfaces: texture_2d<f32>;
// What this left in the last picture, with how many pictures it joins.
@group(0) @binding(6) var last: texture_2d<f32>;
@group(0) @binding(7) var last_depths: texture_depth_2d;
@group(0) @binding(8) var last_surfaces: texture_2d<f32>;

// Pictures that count: with more, what changes takes longer to be seen.
const MOST = 16.0;
// The same for a mirror, which comes without noise: each step to another place blurs it a little.
const MOST_SHARP = 4.0;
// From this roughness on there is noise.
const ROUGH = 0.12;
// How far from the mean of its neighbours a colour of before may be, in standard deviations.
const SPREAD = 1.5;
// How far from the surface its last place may be, as a part of the distance to the camera.
const APART = 0.01;
// How far to another side a mirror may look and still reflect almost the same.
const ALIKE = 0.01;
// What looks to another side counts at least this much, when nothing else was there.
const LEAST = 0.02;
// The part of the pictures joined there that it keeps. Fine relief is another in each picture, so without it
// what has relief would always begin again, and with all of them the relief would be lost.
const KEPT = 0.75;

struct Settled {
    @location(0) light: vec4f,
    @location(1) kept: vec4f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// Between 0 and 1, so that one very bright pixel does not hide all the others, and back.
fn tame(light: vec3f) -> vec3f {
    let color = clamp(light, vec3f(0), vec3f(60000));
    return color / (1 + max(color.r, max(color.g, color.b)));
}

fn untame(color: vec3f) -> vec3f {
    return color / max(1 - max(color.r, max(color.g, color.b)), 0.00001);
}

fn scene_from(matrix: mat4x4f, at: vec2f, depth: f32) -> vec3f {
    let found = matrix * vec4f(at.x * 2 - 1, 1 - at.y * 2, depth, 1);
    return found.xyz / found.w;
}

// What was reflected there in the last picture, and how many pictures it joins; 0 when it was not seen.
fn known_at(at: vec2f, place: vec3f, away: f32, surface: vec4f) -> vec4f {
    let size = vec2i(textureDimensions(last));
    let pixel = at * vec2f(size) - 0.5;
    let start = vec2i(floor(pixel));
    let part = fract(pixel);
    var sum = vec4f(0);
    var count = 0.0;
    var shares = 0.0;
    for (var index = 0; index < 4; index++) {
        let side = vec2i(index & 1, index >> 1);
        let beside = start + side;
        if any(beside < vec2i(0)) || any(beside >= size) { continue; }
        let before = textureLoad(last_surfaces, beside, 0);
        if before.w == 0 { continue; }
        // What looks to another side reflects another place.
        let turned = distance(before.xyz, surface.xyz) / (ALIKE + surface.w * surface.w);
        let depth = textureLoad(last_depths, beside, 0);
        let seen = scene_from(steps.last_to_scene, (vec2f(beside) + 0.5) / vec2f(size), depth);
        // Another surface, or the same one in another place.
        if abs(dot(seen - place, surface.xyz)) > away * APART + 0.02 { continue; }
        let share = mix(1 - part.x, part.x, f32(side.x)) * mix(1 - part.y, part.y, f32(side.y));
        let found = textureLoad(last, beside, 0);
        if found.a == 0 { continue; }
        let alike = exp(-turned * turned);
        sum += vec4f(tame(found.rgb), 1) * share * max(alike, LEAST);
        count += found.a * share * max(alike, KEPT);
        shares += share;
    }
    if shares < 0.01 { return vec4f(0); }
    return vec4f(sum.rgb / sum.a, count);
}

@fragment
fn fragment(@builtin(position) pixel: vec4f) -> Settled {
    let at = vec2i(pixel.xy);
    let own = textureLoad(picture, at, 0);
    let now = textureLoad(reflected, at, 0);
    if now.a < 0 { return Settled(own, vec4f(0)); }
    let share = textureLoad(shares, at, 0).rgb;
    var light = now.rgb;
    var count = 1.0;
    if steps.has_last.x > 0 {
        let size = vec2i(textureDimensions(depths));
        let surface = textureLoad(surfaces, at, 0);
        let place = scene_from(steps.to_scene, pixel.xy / vec2f(size), textureLoad(depths, at, 0));
        let ahead = mix(steps.eye.xyz, place - steps.eye.xyz, steps.eye.w);
        let away = length(ahead);
        // A rough surface reflects less from the place where a mirror would.
        let smooth_part = 1 - surface.w;
        let behind = now.a * smooth_part * (sqrt(smooth_part) + surface.w);
        let clip = steps.to_last * vec4f(place + ahead / max(away, 0.0001) * behind, 1);
        if clip.w > 0 {
            let before = vec2f(clip.x / clip.w + 1, 1 - clip.y / clip.w) / 2;
            let known = known_at(before, place, away, surface);
            if known.a > 0 {
                var mean = vec3f(0);
                var square = vec3f(0);
                var many = 0.0;
                for (var index = 0; index < 9; index++) {
                    let beside = clamp(at + vec2i(index % 3 - 1, index / 3 - 1), vec2i(0), size - 1);
                    let found = textureLoad(reflected, beside, 0);
                    if found.a < 0 { continue; }
                    let color = tame(found.rgb);
                    mean += color;
                    square += color * color;
                    many += 1;
                }
                mean /= many;
                let spread = sqrt(max(square / many - mean * mean, vec3f(0))) * SPREAD;
                let likely = clamp(known.rgb, mean - spread, mean + spread);
                count = min(known.a + 1, mix(MOST_SHARP, MOST, saturate(surface.w / ROUGH)));
                light = untame(mix(likely, tame(now.rgb), 1 / count));
            }
        }
    }
    return Settled(vec4f(own.rgb + light * share, own.a), vec4f(light, count));
}
