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
const STRENGTH = 1.7;
// How much counts what one step finds and the step before does not. A thin twig is found by one step, in
// some pictures and not in others: if it counted whole, the ground beside it would flicker.
const TRUST = 0.3;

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

// How many pixels of the map of the sun this shadow covers: what is nearer than that to what it
// shades falls between them.
const SUN_PIXELS = 5.0;
const SUN_STEPS = 8;
// The largest part of the height of the picture that it crosses.
const SUN_HEIGHT = 0.12;

// The fine shadow of the sun: 0 where the picture has something close between a place and the sun,
// and 1 where it does not. It walks over the depth towards the sun, so that it is as fine as the
// picture and costs the same with any number of triangles. `place` and `normal` are as in
// `place_at`, and `grain` moves its steps, from 0 to 1.
fn near_sun(place: vec3f, normal: vec3f, zoom: vec2f, grain: f32) -> f32 {
    let has_depth = view.eye.w > 0;
    let count = u32(view.sun_color.w);
    if count == 0 { return 1.0; }
    let turned = view.view_projection * vec4f(view.sun.xyz, 0);
    let side = turned.xy / zoom;
    let sun = vec3f(side, -sign(turned.z) * sqrt(max(1 - dot(side, side), 0)));
    // What looks away from the sun has no light of it to lose.
    if dot(normal, sun) < -0.2 { return 1.0; }
    // About a pixel of the map that is used at this distance.
    let coarse = select(0.0, -place.z / 400, has_depth);
    let reach = SUN_PIXELS * clamp(coarse, view.shadow_pixels[0], view.shadow_pixels[count - 1]);
    let end = place + sun * reach;
    if -end.z <= NEAR { return 1.0; }
    // In the picture a straight line stays straight, and so does one over its distance.
    let size = vec2f(textureDimensions(depths));
    let half_size = size / 2 * vec2f(1, -1);
    let first = vec3f(place.xy, 1) / select(1.0, -place.z, has_depth);
    let last = vec3f(end.xy, 1) / select(1.0, -end.z, has_depth);
    let whole = (last.xy - first.xy) * zoom * half_size;
    let long = length(whole);
    // Far away it would fall inside its own pixel.
    if long < 1 { return 1.0; }
    let share = min(1, SUN_HEIGHT * size.y / long);
    let from_ = first.xy * zoom * half_size + size / 2;
    // The metres that a pixel covers, which is what the depth may be wrong by.
    let pixel = 2 / (first.z * zoom.y * size.y);
    for (var step = 0; step < SUN_STEPS; step++) {
        let along = (f32(step) + grain) / f32(SUN_STEPS);
        let part = along * along * share;
        if part * long < 1 { continue; }
        let there = from_ + whole * part;
        if any(there < vec2f(0)) || any(there >= size) { break; }
        let away = select(-mix(place.z, end.z, part), 1 / mix(first.z, last.z, part), has_depth);
        let behind = away - metres_away(textureLoad(depths, vec2i(there), 0));
        // How deep things are is not known, so what is far in front hides nothing.
        if behind > pixel * 1.5 && behind < pixel * 4 + reach * 0.35 { return 0.0; }
    }
    return 1.0;
}

@fragment
fn measure(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(at.xy);
    let place = place_at(pixel);
    if -place.z > FAR * 0.99 { return vec4f(1, -place.z, 0, 0); }
    let across = shorter(place_at(pixel + vec2i(1, 0)) - place, place - place_at(pixel - vec2i(1, 0)));
    let up = shorter(place_at(pixel - vec2i(0, 1)) - place, place - place_at(pixel + vec2i(0, 1)));
    let normal = normalize(cross(across, up));
    let has_depth = view.eye.w > 0;
    let eye = select(vec3f(0, 0, 1), normalize(-place), has_depth);

    let height = f32(textureDimensions(depths).y);
    let rows = transpose(view.view_projection);
    let zooms = vec2f(length(rows[0].xyz), length(rows[1].xyz));
    let zoom = zooms.y / select(1.0, -place.z, has_depth);
    let reach = min(REACH * zoom / 2, MOST_HEIGHT) * height;
    // The four of each 2 x 2 pixels begin at different places, and `smooth_out` joins them.
    let begin = f32((pixel.x & 1) * 2 + ((pixel.x + pixel.y) & 1)) / 4 + 0.125;
    let sun = near_sun(place, normal, zooms, begin);
    let away = select(place.z, -place.z, sun > 0);
    if reach < 1 { return vec4f(1, away, 0, 0); }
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
        var before = lowest;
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
                let cosine = dot(other, eye) / max(distance, 0.0001);
                let found = mix(lowest, vec2f(cosine), near);
                let both = max(highest, mix(min(found, before), found, TRUST));
                let is_end = vec2<bool>(end == 0, end == 1);
                highest = select(highest, both, is_end);
                before = select(before, found, is_end);
            }
        }
        let limits = vec2f(acos(clamp(highest.x, -1, 1)), -acos(clamp(highest.y, -1, 1)));
        let open = (cosine + 2 * limits * sin(lean) - cos(2 * limits - lean)) / 4;
        seen += size * (open.x + open.y);
    }
    return vec4f(pow(saturate(seen / f32(SLICES)), STRENGTH), away, 0, 0);
}

// Joins 4 x 4 pixels at the same distance. The third number is the share of the sun that something
// close hides, of 3 x 3: with these weights each of the four beginnings of `near_sun` counts the same.
@fragment
fn smooth_out(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return joined(at, 0);
}

fn joined(at: vec4f, rain: f32) -> vec4f {
    let size = vec2i(textureDimensions(rough));
    let middle = textureLoad(rough, vec2i(at.xy), 0).rg;
    let away = abs(middle.g);
    var sum = vec2f(0);
    var hidden = vec2f(0);
    for (var index = 0; index < 16; index++) {
        let beside = vec2i(index % 4 - 2, index / 4 - 2);
        let pixel = clamp(vec2i(at.xy) + beside, vec2i(0), size - 1);
        let other = textureLoad(rough, pixel, 0).rg;
        let weight = max(1 - abs(abs(other.g) - away) / (away * 0.05), 0.001);
        sum += vec2f(other.r, 1) * weight;
        let tent = max(vec2f(2) - abs(vec2f(beside)), vec2f(0));
        hidden += vec2f(f32(other.g < 0), 1) * weight * tent.x * tent.y;
    }
    return vec4f(sum.r / sum.g, away, hidden.r / hidden.g, rain);
}

// What the rain sees from above, and the way from the scene to it.
@group(1) @binding(1) var from_above: texture_depth_2d;
@group(1) @binding(2) var<uniform> to_above: mat4x4f;

// Metres of something over a place that do not shelter it, such as the slope of the ground around it.
const LEAST_ROOF = 0.2;
// Pixels of the map to each side that are joined, because rain never falls straight. So a wall gets half of
// what falls beside it, and what is under a roof is wet near its edge.
const SLANT = 3.0;

// How much of the rain falls on a place, from 0 to 1.
fn rain_on(place: vec3f) -> f32 {
    let seen = (to_above * vec4f(place, 1)).xyz;
    let edge = max(abs(seen.x), abs(seen.y));
    if edge >= 1 { return 1.0; }
    let side = vec2f(textureDimensions(from_above));
    let spot = (vec2f(seen.x, -seen.y) * 0.5 + 0.5) * side;
    let depth = seen.z - LEAST_ROOF * length(transpose(to_above)[2].xyz);
    var open = 0.0;
    var all = 0.0;
    let first = floor(spot - SLANT + 0.5);
    for (var index = 0; index < 36; index++) {
        let pixel = first + vec2f(f32(index % 6), f32(index / 6));
        let tent = max(SLANT - abs(pixel + 0.5 - spot), vec2f(0));
        let share = tent.x * tent.y;
        let highest = textureLoad(from_above, vec2i(clamp(pixel, vec2f(0), side - 1)), 0);
        open += share * f32(highest >= depth);
        all += share;
    }
    // It does not end at once.
    return mix(open / all, 1.0, smoothstep(0.85, 1.0, edge));
}

// Places around that say whether the water of one goes there or comes from there, and metres to the farthest.
const AROUND = 24;
const WIDE = 1.6;
// Metres higher or lower that count as a wall or a hole, whose water does not reach the place.
const TOO_HIGH = 0.4;
// Metres higher that already send all their water. Less than the first ones may be a mistake of the depth.
const HIGHER = vec2f(0.015, 0.09);

// How low a place is among those around it, from 0 on a top to 1 in a hole. It is a half where all is even, and
// on a slope, which sends as much water as it gets.
fn how_low(place: vec3f) -> f32 {
    let seen = (to_above * vec4f(place, 1)).xyz;
    let edge = max(abs(seen.x), abs(seen.y));
    if edge >= 1 { return 0.5; }
    let side = vec2f(textureDimensions(from_above));
    let spot = (vec2f(seen.x, -seen.y) * 0.5 + 0.5) * side;
    let across = transpose(to_above);
    let metre = length(across[0].xyz) * 0.5 * side.x;
    let deep = length(across[2].xyz);
    var sum = 0.0;
    var all = 0.0;
    for (var index = 0; index < AROUND; index++) {
        // Each one has its opposite, so that a slope adds nothing.
        let part = sqrt((f32(index / 2) + 0.5) / f32(AROUND / 2));
        let angle = f32(index / 2) * 2.3999632 + f32(index & 1) * PI;
        let beside = spot + vec2f(cos(angle), sin(angle)) * part * WIDE * metre;
        let pixel = vec2i(clamp(beside, vec2f(0), side - 1));
        let rise = (seen.z - textureLoad(from_above, pixel, 0)) / deep;
        let share = 1 - part * 0.7;
        all += share;
        if abs(rise) > TOO_HIGH { continue; }
        sum += sign(rise) * smoothstep(HIGHER.x, HIGHER.y, abs(rise)) * share;
    }
    return 0.5 + 0.5 * sum / all * (1 - smoothstep(0.85, 1.0, edge));
}

// The same as `smooth_out`. The last number is how much of the rain falls there, and where all of it falls it
// goes on from 1 to 2 with how low the place is.
@fragment
fn smooth_in_rain(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(rough));
    let away = abs(textureLoad(rough, vec2i(at.xy), 0).g);
    let corner = at.xy / size * 2 - 1;
    let column = column_at(vec2f(corner.x, -corner.y));
    let front = select(-view.eye.xyz, normalize(transpose(view.view_projection)[3].xyz), view.eye.w > 0);
    let place = column.start + column.toward * (away / dot(column.toward, front));
    let rain = rain_on(place);
    if rain == 0 { return joined(at, 0); }
    return joined(at, rain * (1 + how_low(place)));
}

// Joins four places of `smooth_out`, two pixels away, so that the shade is the mean of 8 x 8 pixels.
@fragment
fn smooth_more(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(rough));
    let middle = textureLoad(rough, vec2i(at.xy), 0);
    var sum = vec2f(0);
    for (var index = 0; index < 4; index++) {
        let beside = vec2i(index % 2, index / 2) * 4 - 2;
        let other = textureLoad(rough, clamp(vec2i(at.xy) + beside, vec2i(0), size - 1), 0).rg;
        let weight = max(1 - abs(other.g - middle.g) / (middle.g * 0.05), 0.001);
        sum += vec2f(other.r, 1) * weight;
    }
    return vec4f(sum.r / sum.g, middle.gba);
}
