// Joins one picture after another, each moved by less than a pixel, so that edges are smooth and do
// not shake when the camera moves. The result may be larger than the pictures. It is the way of
// FSR 2 of AMD and Arm ASR, in its simplest form.

struct Steps {
    // From a pixel of this picture and its depth to where it was in the last one.
    to_last: mat4x4f,
    // How many pixels the picture is moved.
    shift: vec2f,
    // 1 when there is a last picture.
    has_last: f32,
    // 1 with perspective.
    is_deep: f32,
    // Metres from the camera to the nearest and the farthest depth.
    near: f32,
    far: f32,
    // 1 when everything is where it was in the last picture, and as lit.
    is_same: f32,
    // Counts the pictures, for what is decided by chance.
    picture: f32,
}
@group(0) @binding(0) var light: texture_2d<f32>;
@group(0) @binding(1) var depths: texture_depth_2d;
@group(0) @binding(2) var last: texture_2d<f32>;
@group(0) @binding(3) var last_depths: texture_depth_2d;
@group(0) @binding(4) var smoothly: sampler;
@group(0) @binding(5) var<uniform> steps: Steps;
// As `moved.wgsl` writes it, or one empty pixel.
@group(0) @binding(6) var moves: texture_2d<f32>;
@group(0) @binding(7) var last_moves: texture_2d<f32>;
// How many pictures count in the last result, as a part of `MOST`.
@group(0) @binding(8) var last_counts: texture_2d<f32>;

// Pictures that count in the result: with more, what changes takes longer to be seen.
const MOST = 16.0;
const MOST_MOVED = 6.0;
// The same just after something that moved leaves the place free.
const MOST_FREE = 1.0;
// What the first picture counts at least, so that the next ones are not lost in it.
const LEAST = 0.1;
// How far from the mean of its neighbours a colour of before may be, in standard deviations.
const SPREAD = 1.25;
// The part of what looks gone that stays for one more picture where nothing moves.
const KEPT = 0.75;
// A place that is this much farther than what was seen there was hidden.
const HIDDEN = 0.03;
// Two pixels are of things apart when one is at less than this part of the distance of the other.
const EDGE = 0.9;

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

// Between 0 and 1, so that one very bright pixel does not hide all the others, and back.
fn tame(light: vec3f) -> vec3f {
    let color = clamp(light, vec3f(0), vec3f(60000));
    return color / (1 + max(color.r, max(color.g, color.b)));
}

fn untame(color: vec3f) -> vec3f {
    return color / max(1 - max(color.r, max(color.g, color.b)), 0.00001);
}

fn metres(depth: f32) -> f32 {
    let room = steps.far - steps.near;
    if steps.is_deep == 0 { return steps.near + depth * room; }
    return steps.near * steps.far / (steps.far - depth * room);
}

// The last result at a place between its pixels, without blurring it: a Catmull-Rom curve, with the
// 5 places that count most.
fn last_at(at: vec2f) -> vec4f {
    let size = vec2f(textureDimensions(last));
    let pixel = at * size;
    let start = floor(pixel - 0.5) + 0.5;
    let part = pixel - start;
    let before = part * (-0.5 + part * (1 - 0.5 * part));
    let first = 1 + part * part * (-2.5 + 1.5 * part);
    let second = part * (0.5 + part * (2 - 1.5 * part));
    let after = part * part * (-0.5 + 0.5 * part);
    let last_pixel = vec2i(size) - 1;
    var sum = vec4f(0);
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let across = vec4f(before.x, first.x, second.x, after.x);
            let down = vec4f(before.y, first.y, second.y, after.y);
            let place = clamp(vec2i(start) + vec2i(x, y) - 1, vec2i(0), last_pixel);
            sum += vec4f(tame(from_few_bits(textureLoad(last, place, 0).rgb)), 1) * (across[x] * down[y]);
        }
    }
    let count = textureSampleLevel(last_counts, smoothly, at, 0).r * MOST;
    return vec4f(max(sum.rgb / sum.a, vec3f(0)), count);
}

// Whether what is at `at` in the last picture, `away` metres from its camera, was in sight.
fn was_seen(at: vec2f, away: f32) -> bool {
    if any(at < vec2f(0)) || any(at > vec2f(1)) { return false; }
    let size = vec2i(textureDimensions(last_depths));
    let start = vec2i(floor(at * vec2f(size) - 0.5));
    var farthest = 0.0;
    for (var index = 0; index < 4; index++) {
        let place = clamp(start + vec2i(index & 1, index >> 1), vec2i(0), size - 1);
        farthest = max(farthest, metres(textureLoad(last_depths, place, 0)));
    }
    return away <= farthest * (1 + HIDDEN);
}

// Whether something that moved was there in the last picture, or beside it. Its colour may have been
// left around.
fn was_crossed(at: vec2f) -> bool {
    let size = vec2i(textureDimensions(last_moves));
    let middle = vec2i(floor(at * vec2f(size)));
    var found = 0.0;
    for (var index = 0; index < 9; index++) {
        let place = clamp(middle + vec2i(index % 3 - 1, index / 3 - 1), vec2i(0), size - 1);
        found = max(found, textureLoad(last_moves, place, 0).a);
    }
    return found > 0;
}

struct Joined {
    @location(0) light: vec4f,
    @location(1) count: vec4f,
}

// What is kept, in few bits. Each colour of each pixel has its own chance in each picture.
fn joined(light: vec3f, count: f32, pixel: vec2f) -> Joined {
    let ways = vec2f(0.06711056, 0.00583715);
    let at = floor(pixel);
    var chance: vec4f;
    for (var index = 0; index < 4; index++) {
        let place = at + vec2f(47, 17) * f32(index);
        chance[index] = fract(52.9829189 * fract(dot(place, ways)) + steps.picture * 0.6180340 + f32(index) * 0.7548777);
    }
    let counts = floor(count / MOST * 255 + chance.w) / 255;
    return Joined(vec4f(to_few_bits(light, chance.xyz), 1), vec4f(counts, 0, 0, 0));
}

@fragment
fn fragment(in: Corner) -> Joined {
    let size = vec2i(textureDimensions(light));
    let larger = vec2f(textureDimensions(last)) / vec2f(size);
    let place = in.at * vec2f(size) + steps.shift;
    let pixel = vec2i(floor(place));

    var near = vec4f(0);
    var wide = vec4f(0);
    var nearest = 0.0;
    var mean = vec3f(0);
    var square = vec3f(0);
    var low = vec3f(1);
    var high = vec3f(0);
    var depth = 1.0;
    var seen = vec2i(0);
    for (var index = 0; index < 9; index++) {
        let beside = pixel + vec2i(index % 3 - 1, index / 3 - 1);
        let inside = clamp(beside, vec2i(0), size - 1);
        let color = tame(textureLoad(light, inside, 0).rgb);
        let away = vec2f(beside) + 0.5 - place;
        // More the nearer it is, in pixels of the result. When there is nothing of before, in pixels
        // of the picture.
        let share = exp(-4.0 * dot(away * larger, away * larger));
        near += vec4f(color, 1) * share;
        wide += vec4f(color, 1) * exp(-2.3 * dot(away, away));
        nearest = max(nearest, share);
        mean += color / 9;
        square += color * color / 9;
        low = min(low, color);
        high = max(high, color);
        let deep = textureLoad(depths, inside, 0);
        if deep < depth {
            depth = deep;
            seen = inside;
        }
    }

    // At an edge the nearest thing around, so that its smooth edge goes with it. In the middle of a
    // surface the place itself: another one, as wrong in each picture, would make it slide.
    let middle = clamp(pixel, vec2i(0), size - 1);
    let own = textureLoad(depths, middle, 0);
    if metres(depth) > metres(own) * EDGE {
        depth = own;
        seen = middle;
    }
    let clip = vec4f(in.at.x * 2 - 1, 1 - in.at.y * 2, depth, 1);
    let before = steps.to_last * clip;
    let where_last = before.xyz / before.w;
    var at = vec2f(where_last.x + 1, 1 - where_last.y) / 2;
    var away = metres(where_last.z);
    let step = textureLoad(moves, min(seen, vec2i(textureDimensions(moves)) - 1), 0);
    if step.a > 0 {
        at = in.at + step.xy;
        away = step.z;
    }
    if steps.has_last == 0 || before.w <= 0 || !was_seen(at, away) {
        return joined(untame(wide.rgb / wide.a), max(nearest, LEAST), in.clip.xy);
    }
    let is_free = step.a == 0 && was_crossed(at);
    var known = last_at(at);
    if is_free { known.a = min(known.a, MOST_FREE); }
    // What was there and does not look like anything around now has gone. It goes little by little
    // where nothing moves, because what is thinner than a pixel is not in every picture.
    let spread = sqrt(max(square - mean * mean, vec3f(0))) * SPREAD;
    let likely = clamp(known.rgb, max(low, mean - spread), min(high, mean + spread));
    let moved = length((at - in.at) * vec2f(textureDimensions(last)));
    let is_still = select(saturate(1 - moved * 4), 0.0, step.a > 0 || is_free);
    let color = mix(likely, known.rgb, max(is_still * KEPT, steps.is_same));
    // Each step from one picture to the next blurs a little what moves.
    let count = min(known.a + nearest, mix(MOST, MOST_MOVED, saturate(moved * 4)));
    let fresh = near.rgb / max(near.a, 0.0001);
    return joined(untame(mix(color, fresh, nearest / count)), count, in.clip.xy);
}
