// A picture from four samples of each pixel, with nothing of the pictures before. Each pixel takes
// those near its middle too, so that a thin line keeps its light wherever it falls between pixels.

@group(0) @binding(0) var samples: texture_multisampled_2d<f32>;
@group(0) @binding(1) var depths: texture_depth_multisampled_2d;
// The picture with what was drawn over the mean of the samples, and what of that mean is seen.
@group(0) @binding(2) var whole: texture_2d<f32>;
// How far things are before and after that.
@group(0) @binding(3) var before: texture_depth_2d;
@group(0) @binding(4) var after: texture_depth_2d;

// Where the samples of a pixel are on every graphics card.
const SPOTS = array(vec2f(0.375, 0.125), vec2f(0.875, 0.375), vec2f(0.125, 0.625), vec2f(0.625, 0.875));
// How fast a sample counts less with its distance to the middle, in pixels of the final picture.
const NARROW = 4.0;
// The same for what is drawn over and has no samples of its own, such as water.
const WIDE = 0.6;
// A sample that counts less than this is not read.
const LEAST = 0.05;

struct Pixel {
    @builtin(position) clip: vec4f,
    // From 0 to 1 across the picture.
    @location(0) at: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Pixel {
    let at = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return Pixel(vec4f(at * vec2f(2, -2) + vec2f(-1, 1), 0, 1), at);
}

// Below 1 whatever its light, so that one very bright sample does not make a hard edge.
fn tame(light: vec3f) -> vec3f {
    let some = clamp(light, vec3f(0), vec3f(60000));
    return some / (1 + max(some.r, max(some.g, some.b)));
}

fn untame(light: vec3f) -> vec3f {
    return light / max(1 - max(light.r, max(light.g, light.b)), 0.00001);
}

fn inside(pixel: vec2i) -> vec2i {
    return clamp(pixel, vec2i(0), vec2i(textureDimensions(samples)) - 1);
}

fn share_at(away: vec2f, narrow: f32) -> f32 {
    return exp(-narrow * dot(away, away));
}

// Gives each sample the light of its pixel in `whole`.
@fragment
fn begin(in: Pixel) -> @location(0) vec4f {
    return textureLoad(whole, vec2i(in.clip.xy), 0);
}

// The mean of the samples of each pixel.
@fragment
fn average(in: Pixel) -> @location(0) vec4f {
    var sum = vec3f(0);
    for (var index = 0; index < 4; index++) {
        sum += tame(textureLoad(samples, vec2i(in.clip.xy), index).rgb);
    }
    return vec4f(untame(sum / 4), 1);
}

// How far a pixel is for what is drawn over it: as its second nearest sample, so that something thin
// hides what is behind when it covers half of the pixel.
@fragment
fn depth(in: Pixel) -> @builtin(frag_depth) f32 {
    var nearest = 1.0;
    var second = 1.0;
    for (var index = 0; index < 4; index++) {
        let found = textureLoad(depths, vec2i(in.clip.xy), index);
        second = min(second, max(nearest, found));
        nearest = min(nearest, found);
    }
    return second;
}

// How far the middle of each pixel is in a picture with half the width and height. Four pixels meet there, and
// this is one of the four samples beside it, always the same so that what is flat stays flat.
@fragment
fn half_depth(in: Pixel) -> @builtin(frag_depth) f32 {
    let last = vec2i(textureDimensions(depths)) - 1;
    return textureLoad(depths, min(vec2i(in.clip.xy) * 2 + 1, last), 0);
}

// The final picture when nothing is drawn over the samples and it has as many pixels as they. Only eight
// count more than `LEAST`: the four of the pixel, and one of each pixel beside it.
@fragment
fn as_large(in: Pixel) -> @location(0) vec4f {
    let pixel = vec2i(in.clip.xy);
    var own = vec3f(0);
    for (var index = 0; index < 4; index++) { own += tame(textureLoad(samples, pixel, index).rgb); }
    let beside = tame(textureLoad(samples, inside(pixel + vec2i(0, 1)), 0).rgb)
        + tame(textureLoad(samples, inside(pixel - vec2i(1, 0)), 1).rgb)
        + tame(textureLoad(samples, inside(pixel + vec2i(1, 0)), 2).rgb)
        + tame(textureLoad(samples, inside(pixel - vec2i(0, 1)), 3).rgb);
    // All are 0.125 and 0.375 of a pixel away from the middle, or 0.125 and 0.625.
    let near = share_at(vec2f(0.125, 0.375), NARROW);
    let far = share_at(vec2f(0.125, 0.625), NARROW);
    return vec4f(untame((own * near + beside * far) / (4 * (near + far))), 1);
}

// The same when it has more.
@fragment
fn enlarged(in: Pixel) -> @location(0) vec4f {
    let place = in.at * vec2f(textureDimensions(samples));
    let larger = 1 / vec2f(dpdx(place.x), dpdy(place.y));
    let pixel = vec2i(place);
    var sum = vec4f(0);
    for (var index = 0; index < 9; index++) {
        let there = pixel + vec2i(index % 3, index / 3) - 1;
        let start = (vec2f(there) - place) * larger;
        if !may_count(start, larger) { continue; }
        for (var spot = 0; spot < 4; spot++) {
            let share = share_at(start + SPOTS[spot] * larger, NARROW);
            if share < LEAST { continue; }
            sum += vec4f(tame(textureLoad(samples, inside(there), spot).rgb), 1) * share;
        }
    }
    return vec4f(untame(sum.rgb / sum.a), 1);
}

// Whether a sample of the pixel that begins in `start` and has a side of `larger` may count.
fn may_count(start: vec2f, larger: vec2f) -> bool {
    let nearest = max(max(start, -(start + larger)), vec2f(0));
    return share_at(nearest, NARROW) >= LEAST;
}

// The same with what was drawn over the mean of the samples: each one gets what changed in its pixel.
@fragment
fn with_more(in: Pixel) -> @location(0) vec4f {
    let place = in.at * vec2f(textureDimensions(samples));
    let larger = 1 / vec2f(dpdx(place.x), dpdy(place.y));
    let pixel = vec2i(place);
    var sum = vec4f(0);
    for (var index = 0; index < 9; index++) {
        let side = vec2i(index % 3, index / 3) - 1;
        // The corners count nothing when the picture is not enlarged.
        if side.x * side.y != 0 && all(larger < vec2f(1.001)) { continue; }
        let there = inside(pixel + side);
        let start = (vec2f(pixel + side) - place) * larger;
        // Something that hides was drawn, such as water.
        let near = textureLoad(after, there, 0);
        let is_hidden = near < textureLoad(before, there, 0);
        if !is_hidden && !may_count(start, larger) { continue; }
        let end = textureLoad(whole, there, 0);
        var lights: array<vec3f, 4>;
        var mean = vec3f(0);
        for (var spot = 0; spot < 4; spot++) {
            lights[spot] = textureLoad(samples, there, spot).rgb;
            mean += tame(lights[spot]) / 4;
        }
        // What lets less through, such as fire, hides too how the samples differ.
        let added = end.rgb - untame(mean) * end.a;
        for (var spot = 0; spot < 4; spot++) {
            let away = start + SPOTS[spot] * larger;
            var share = share_at(away, NARROW);
            var light = lights[spot] * end.a + added;
            if is_hidden {
                light = end.rgb;
                if textureLoad(depths, there, spot) >= near { share = max(share, share_at(away, WIDE)); }
                else { light = mix(end.rgb, lights[spot], end.a); }
            }
            if share < LEAST { continue; }
            sum += vec4f(tame(light), 1) * share;
        }
    }
    return vec4f(untame(sum.rgb / sum.a), 1);
}
