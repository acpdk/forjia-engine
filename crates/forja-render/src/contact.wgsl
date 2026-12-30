// Contact shade: how much of the light from all sides reaches each place, looking only at the depth
// of the picture. It is GTAO, of "Practical Realtime Strategies for Accurate Indirect Occlusion".

@group(1) @binding(0) var depths: texture_depth_2d;
@group(1) @binding(0) var rough: texture_2d<f32>;

const PI = 3.14159265;
// Metres around a place that may shade it, and the largest part of the height of the picture.
const REACH = 0.7;
const MOST_HEIGHT = 0.15;
const SLICES = 2;
const STEPS = 5;
// How dark corners get: 1 is what the numbers say.
const STRENGTH = 1.3;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// Place seen by a pixel: right, up and towards the camera.
fn place_at(pixel: vec2i) -> vec3f {
    let size = vec2i(textureDimensions(depths));
    let inside = clamp(pixel, vec2i(0), size - 1);
    let away = metres_away(textureLoad(depths, inside, 0));
    let rows = transpose(view.view_projection);
    let zoom = vec2f(length(rows[0].xyz), length(rows[1].xyz));
    let part = (vec2f(inside) + 0.5) / vec2f(size) * 2 - 1;
    return vec3f(vec2f(part.x, -part.y) / zoom * select(1.0, away, view.eye.w > 0), -away);
}

// The shorter of two steps does not cross the edge of a thing. At the edge of the picture there is
// only one, and the other is 0.
fn shorter(a: vec3f, b: vec3f) -> vec3f {
    let is_first = dot(b, b) == 0 || (dot(a, a) > 0 && dot(a, a) < dot(b, b));
    return select(b, a, is_first);
}

// EXPERIMENT. Whether something that the picture shows is between a place and the sun, a short way.
const SUN_REACH = 0.35;
const SUN_HEIGHT = 0.12;
const SUN_STEPS = 20;
const THICK = 0.12;
fn sun_clear(pixel: vec2i, place: vec3f, normal: vec3f) -> f32 {
    let rows = transpose(view.view_projection);
    let zoom = vec2f(length(rows[0].xyz), length(rows[1].xyz));
    let sun = vec3f(dot(view.sun.xyz, rows[0].xyz) / zoom.x, dot(view.sun.xyz, rows[1].xyz) / zoom.y,
        -dot(view.sun.xyz, normalize(rows[3].xyz)));
    if dot(normal, sun) <= 0 { return 1.0; }
    let size = vec2f(textureDimensions(depths));
    let away = -place.z;
    let reach = min(SUN_REACH, SUN_HEIGHT * 2 * away / zoom.y);
    let pixel_size = 2 * away / (zoom.y * size.y);
    let start = place + normal * pixel_size * 0.75;
    let grain = f32((pixel.x * 5 + pixel.y * 3) & 7) / 8;
    var clear = 1.0;
    for (var step = 0; step < SUN_STEPS; step++) {
        let part = (f32(step) + 0.3 + grain) / f32(SUN_STEPS);
        let at = start + sun * reach * part * part + sun * pixel_size * f32(step + 1) * 0.7;
        let seen = at.xy * zoom / -at.z;
        if any(abs(seen) >= vec2f(1)) { break; }
        let other = vec2i(vec2f(seen.x, -seen.y) * 0.5 * size + size * 0.5);
        if all(other == pixel) { continue; }
        let hidden = -at.z - metres_away(textureLoad(depths, other, 0));
        if hidden > pixel_size * 0.5 && hidden < THICK { clear = min(clear, smoothstep(0.6, 1.0, part)); }
    }
    return clear;
}

// EXPERIMENT. Which directions are hidden, one bit each, and not only the highest angle: light passes
// behind a thin thing. "Screen Space Indirect Lighting with Visibility Bitmask", with one change: each
// bit is worth the same part of the light, so that 32 of them are as exact as the formula of GTAO.
const BITS = false;
const DEEP = 0.25;
const SAMPLES = 1.0;

// Light that arrives in a slice between the eye and an angle.
fn light_before(angle: f32, lean: f32, cosine: f32) -> f32 {
    return sign(angle) * (cosine + 2 * angle * sin(lean) - cos(2 * angle - lean)) / 4;
}

fn hidden_bits(from_part: f32, to_part: f32) -> u32 {
    let first = u32(round(saturate(from_part) * 32));
    let last = u32(round(saturate(to_part) * 32));
    if last <= first { return 0; }
    let count = last - first;
    return select(((1u << (count & 31)) - 1) << (first & 31), 0xffffffffu, count >= 32);
}

@fragment
fn measure(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(at.xy);
    let place = place_at(pixel);
    if -place.z > FAR * 0.99 { return vec4f(1, -place.z, select(1.0, 0.0, POLISH), 0); }
    let across = shorter(place_at(pixel + vec2i(1, 0)) - place, place - place_at(pixel - vec2i(1, 0)));
    let up = shorter(place_at(pixel - vec2i(0, 1)) - place, place - place_at(pixel + vec2i(0, 1)));
    let normal = normalize(cross(across, up));
    let has_depth = view.eye.w > 0;
    let eye = select(vec3f(0, 0, 1), normalize(-place), has_depth);

    let height = f32(textureDimensions(depths).y);
    let zoom = length(transpose(view.view_projection)[1].xyz) / select(1.0, -place.z, has_depth);
    let reach = min(REACH * zoom / 2, MOST_HEIGHT) * height;
    var clear = select(1.0, 0.0, POLISH);
    if TRACES { clear = sun_clear(pixel, place, normal); }
    if reach < 1 { return vec4f(1, -place.z, clear, 0); }
    // Neighbours look in different directions; the smoothing of 4 x 4 pixels joins them.
    let turn = f32((pixel.x & 3) * 4 + ((pixel.x + pixel.y) & 3)) / 16;
    let start = f32((pixel.x + pixel.y * 3) & 3) / 4;

    var seen = 0.0;
    for (var slice = 0; slice < SLICES; slice++) {
        let angle = (f32(slice) + turn) * PI / f32(SLICES);
        let way = vec2f(cos(angle), sin(angle));
        let flat = vec3f(way, 0);
        let side = flat - eye * dot(flat, eye);
        let axis = normalize(cross(side, eye));
        let leaning = normal - axis * dot(normal, axis);
        let size = max(length(leaning), 0.0001);
        let cosine = saturate(dot(leaning, eye) / size);
        let lean = sign(dot(side, leaning)) * acos(cosine);
        // The highest thing to each side, as the cosine of its angle to the eye.
        let lowest = vec2f(cos(lean + PI / 2), cos(lean - PI / 2));
        var highest = lowest;
        var hidden = 0u;
        let least = light_before(lean - PI / 2, lean, cosine);
        let whole = light_before(lean + PI / 2, lean, cosine) - least;
        for (var step = 0; step < STEPS; step++) {
            // More steps near the place.
            let part = (f32(step) + start + 0.1) / f32(STEPS);
            let offset = vec2f(way.x, -way.y) * max(part * part * reach, 1 + f32(step));
            for (var end = 0; end < 2; end++) {
                let other = place_at(vec2i(at.xy + select(-offset, offset, end == 0))) - place;
                let distance = length(other);
                // What is on the same flat surface shades nothing; whole pixels are a bit off it.
                let raised = smoothstep(0.02, 0.12, dot(other, normal) / max(distance, 0.0001));
                let near = saturate(2 - 2 * distance / REACH) * raised;
                if BITS {
                    let behind = other - eye * DEEP;
                    let which = select(-1.0, 1.0, end == 0);
                    let front = which * acos(clamp(dot(other, eye) / max(distance, 0.0001), -1, 1));
                    let back = which * acos(clamp(dot(behind, eye) / max(length(behind), 0.0001), -1, 1));
                    let ends = clamp(vec2f(front, back), vec2f(lean - PI / 2), vec2f(lean + PI / 2));
                    let a = (light_before(ends.x, lean, cosine) - least) / whole;
                    let b = (light_before(ends.y, lean, cosine) - least) / whole;
                    let nearest = mix(b, a, near);
                    hidden |= hidden_bits(min(nearest, b), max(nearest, b));
                    continue;
                }
                let cosine = dot(other, eye) / max(distance, 0.0001);
                let found = max(highest, mix(lowest, vec2f(cosine), near));
                highest = select(highest, found, vec2<bool>(end == 0, end == 1));
            }
        }
        if BITS {
            seen += size * whole * f32(32 - countOneBits(hidden)) / 32;
            continue;
        }
        let limits = vec2f(acos(clamp(highest.x, -1, 1)), -acos(clamp(highest.y, -1, 1)));
        let open = (cosine + 2 * limits * sin(lean) - cos(2 * limits - lean)) / 4;
        seen += size * (open.x + open.y);
    }
    return vec4f(pow(saturate(seen / f32(SLICES)), STRENGTH), -place.z, clear, 0);
}

// Joins 4 x 4 pixels at the same distance.
@fragment
fn smooth_out(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(rough));
    let middle = textureLoad(rough, vec2i(at.xy), 0).rg;
    var suns = vec2f(0);
    var sum = vec2f(0);
    for (var index = 0; index < 16; index++) {
        let pixel = clamp(vec2i(at.xy) + vec2i(index % 4 - 2, index / 4 - 2), vec2i(0), size - 1);
        let other = textureLoad(rough, pixel, 0);
        let weight = max(1 - abs(other.g - middle.g) / (middle.g * 0.05), 0.001);
        sum += vec2f(other.r, 1) * weight;
        let off = vec2f(f32(index % 4) - 2, f32(index / 4) - 2);
        suns += vec2f(other.b, 1) * weight * exp(-0.7 * dot(off, off));
    }
    return vec4f(sum.r / sum.g, middle.g, suns.x / suns.y, 0);
}

// EXPERIMENT. The light of one direction of the sky, whose shadow map takes the place of that of the sun.
@fragment
fn from_sky(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(at.xy);
    let place = place_at(pixel);
    if -place.z > FAR * 0.99 { return vec4f(0); }
    let across = shorter(place_at(pixel + vec2i(1, 0)) - place, place - place_at(pixel - vec2i(1, 0)));
    let up = shorter(place_at(pixel - vec2i(0, 1)) - place, place - place_at(pixel + vec2i(0, 1)));
    let normal = normalize(cross(across, up));
    let rows = transpose(view.view_projection);
    let right = normalize(rows[0].xyz);
    let above = normalize(rows[1].xyz);
    let front = normalize(rows[3].xyz);
    let turned = right * normal.x + above * normal.y - front * normal.z;
    let world = view.eye.xyz + right * place.x + above * place.y - front * place.z;
    let facing = dot(turned, view.sun.xyz);
    if facing <= 0 { return vec4f(0); }
    // Directions are spread evenly over the half of a ball that is sky.
    return vec4f(0, 0, 2 * facing * sun_at(world, turned, 0) / SAMPLES, 0);
}
