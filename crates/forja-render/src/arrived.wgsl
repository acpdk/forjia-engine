// What was not there when the light of `summed.wgsl` was computed, or is elsewhere now, takes away the light
// that it stops and sends its own, in the places near it. Put after `turn.wgsl`.

struct Now {
    // Where the sun is, and how many things arrived.
    sun: vec3f,
    count: u32,
    sun_color: vec3f,
    // How many places are computed.
    due: u32,
}

// `arrived.rs` writes it.
struct Arrived {
    // And how far its corners are from it.
    middle: vec4f,
    // Turns from the scene to its axes.
    turned: vec4f,
    // Half of its size, and 1 when it is round.
    half: vec4f,
    // What it sends back of the light.
    color: vec4f,
    // The place that is nearest to each of its sides, or `NOWHERE`.
    near: array<vec4u, 2>,
    // How much of the sun arrives at each of its sides.
    sunny: array<vec4f, 2>,
}

const RAYS = 64u;
// Things that a place counts with.
const MOST_NEAR = 8u;
const NOWHERE = 0xffffffffu;
// A ray so far under a surface is out of it.
const OUT = 0.98;
const FARTHEST_GROUND = 20.0;
// As a part of the half of the shortest side of a thing.
const AWAY = 0.5;
// Metres of a place that is on a surface, which may be just under it.
const TOUCHES = 0.001;

@group(0) @binding(0) var<uniform> now: Now;
// Where each place is, and how far under it the ground is.
@group(0) @binding(1) var<storage, read> spots: array<vec4f>;
// For each place, red, green and blue of all the light, and then of that of the sun alone.
@group(0) @binding(2) var<storage, read> sums: array<vec4f>;
@group(0) @binding(3) var<storage, read> arrived: array<Arrived>;
@group(0) @binding(4) var<storage, read> due: array<u32>;
// What they change in each place: red, green and blue.
@group(0) @binding(5) var<storage, read_write> changes: array<vec4f>;

// How far a ray goes until it enters a thing, and the axis and the way of the side that it meets. Less than 0
// when it does not, as from inside.
fn entry(thing: Arrived, start: vec3f, toward: vec3f) -> vec2f {
    let from_ = turn(thing.turned, start - thing.middle.xyz);
    var way = turn(thing.turned, toward);
    way = select(way, vec3f(0.000001), abs(way) < vec3f(0.000001));
    if thing.half.w > 0 {
        let at = from_ / thing.half.xyz;
        let goes = way / thing.half.xyz;
        let a = dot(goes, goes);
        let b = dot(at, goes);
        let inside = b * b - a * (dot(at, at) - 1);
        if inside <= 0 { return vec2f(-1); }
        let first = (-b - sqrt(inside)) / a;
        let side = (at + goes * first) / thing.half.xyz;
        let long = abs(side);
        let axis = select(select(2.0, 1.0, long.y >= long.z), 0.0, long.x >= max(long.y, long.z));
        let out = select(select(side.z, side.y, axis == 1), side.x, axis == 0);
        return vec2f(first + TOUCHES, axis * 2 + select(0.0, 1.0, out < 0));
    }
    let a = (-thing.half.xyz - from_) / way;
    let b = (thing.half.xyz - from_) / way;
    let near = min(a, b);
    let far = max(a, b);
    let first = max(near.x, max(near.y, near.z));
    if first >= min(far.x, min(far.y, far.z)) { return vec2f(-1); }
    let axis = select(select(2.0, 1.0, near.y == first), 0.0, near.x == first);
    let goes = select(select(way.z, way.y, axis == 1), way.x, axis == 0);
    return vec2f(first + TOUCHES, axis * 2 + select(0.0, 1.0, goes > 0));
}

// Where a place looks from: a little away from the thing when it is on it, inside or near. What is seen from a
// surface changes at once at its edges, and cells of different sides would show it in different places.
fn away_from(thing: Arrived, place: vec3f) -> vec3f {
    let half = thing.half.xyz;
    let least = AWAY * min(half.x, min(half.y, half.z));
    let own = turn(thing.turned, place - thing.middle.xyz);
    let part = length(own / half);
    // On its surface, or the nearest place of it.
    var on = own / max(part, 0.001);
    if thing.half.w == 0 {
        let deep = half - abs(own);
        let shallow = min(deep.x, min(deep.y, deep.z));
        let side = select(-half, half, own >= vec3f(0));
        on = clamp(own, -half, half);
        if shallow >= 0 {
            on = select(own, side, vec3<bool>(deep.x == shallow, deep.y == shallow && deep.x > shallow,
                deep.z == shallow && deep.x > shallow && deep.y > shallow));
        }
    }
    let is_inside = all(abs(own) <= half) && (thing.half.w == 0 || part <= 1);
    let off = own - on;
    let far = length(off);
    if !is_inside && far >= least { return place; }
    // Out of a side it goes as the side looks.
    let looks = select(vec3f(0), sign(on), abs(on) >= half * 0.999);
    var out = select(select(looks, on / (half * half), thing.half.w > 0), off, !is_inside && far > 0.001);
    if all(out == vec3f(0)) { out = vec3f(0, 1, 0); }
    let moved = on + normalize(out) * least;
    return thing.middle.xyz + turn(vec4f(-thing.turned.xyz, thing.turned.w), moved);
}

// The light that arrives from a direction, or on what looks at it with `sharp` 1. A surface receives the `w`
// of the light and its `xyz` along where it looks, which from one direction is half as much again.
fn light_from(at: u32, toward: vec3f, sharp: f32) -> vec3f {
    let looks = vec4f(toward * sharp, 1);
    let light = vec3f(dot(sums[at], looks), dot(sums[at + 1], looks), dot(sums[at + 2], looks));
    return max(light, vec3f(0));
}

// What a side of a thing sends back.
fn sent(thing: Arrived, side: u32) -> vec3f {
    let axis = side / 2;
    let way = select(1.0, -1.0, side % 2 == 1);
    let own = vec3f(select(0.0, way, axis == 0), select(0.0, way, axis == 1), select(0.0, way, axis == 2));
    let normal = turn(vec4f(-thing.turned.xyz, thing.turned.w), own);
    let place = thing.near[side / 4][side % 4];
    var light = now.sun_color * max(dot(normal, now.sun), 0) * thing.sunny[side / 4][side % 4];
    if place != NOWHERE { light += light_from(place * 6, normal, 1); }
    return thing.color.rgb * light;
}

@compute @workgroup_size(64)
fn change(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= now.due { return; }
    let place = due[id.x];
    let at = place * 6;
    let spot = spots[place];
    var near = array<u32, MOST_NEAR>();
    var count = 0u;
    var start = spot.xyz;
    for (var index = 0u; index < now.count; index++) {
        // The same as `Arrived::reaches`.
        let thing = arrived[index];
        let away = spot.xyz - thing.middle.xyz;
        let along = clamp(-dot(away, now.sun), 0, thing.middle.w * 6);
        let reaches = length(away) < thing.middle.w * 2.5
            || length(away + now.sun * along) < thing.middle.w * 1.5;
        if reaches && count < MOST_NEAR {
            near[count] = index;
            count++;
            start = away_from(thing, start);
        }
    }
    // For each colour, as the sums are: the light that comes, and the one that does not come any more.
    var come = mat3x4f();
    var lost = mat3x4f();
    let rays = select(RAYS, 0u, count == 0);
    for (var ray = 0u; ray < rays; ray++) {
        let y = 1 - (2 * f32(ray) + 1) / f32(RAYS);
        let angle = f32(ray) * 2.3999632;
        let wide = sqrt(1 - y * y);
        let toward = vec3f(wide * cos(angle), y, wide * sin(angle));
        var nearest = vec2f(FAR, 0);
        var which = 0u;
        for (var index = 0u; index < count; index++) {
            let met = entry(arrived[near[index]], start, toward);
            if met.x > 0 && met.x < nearest.x {
                nearest = met;
                which = near[index];
            }
        }
        var more = vec3f(0);
        var less = vec3f(0);
        if nearest.x < FAR {
            more = sent(arrived[which], u32(nearest.y));
            less = light_from(at, toward, 1.5);
        } else if toward.y < 0 {
            // The ground that it sees may have lost the sun.
            let ground = start + toward * min(spot.w / max(-toward.y, 0.2), FARTHEST_GROUND) * OUT;
            var is_shaded = false;
            for (var index = 0u; index < count; index++) {
                is_shaded = is_shaded || entry(arrived[near[index]], ground, now.sun).x > 0;
            }
            if is_shaded { less = light_from(at + 3, toward, 1.5); }
        }
        let looks = vec4f(toward * 2, 1) / f32(RAYS);
        come += mat3x4f(looks * more.r, looks * more.g, looks * more.b);
        lost += mat3x4f(looks * less.r, looks * less.g, looks * less.b);
    }
    // No ray knows the walls. A thing in the sun and a dark place so near have one between them, because what
    // is beside something bright has as much light as it sends back.
    let here = max(sums[at].w + sums[at + 1].w + sums[at + 2].w, 0);
    let part = min(1, here / max(come[0].w + come[1].w + come[2].w, 0.000001));
    changes[place * 3] = one_way(come[0]) * part - one_way(lost[0]);
    changes[place * 3 + 1] = one_way(come[1]) * part - one_way(lost[1]);
    changes[place * 3 + 2] = one_way(come[2]) * part - one_way(lost[2]);
}

// Light that comes from a narrow way would be less than none on what looks elsewhere.
fn one_way(light: vec4f) -> vec4f {
    return vec4f(light.xyz * min(1, light.w / max(length(light.xyz), 0.000001)), light.w);
}

const FAR = 1e9;
