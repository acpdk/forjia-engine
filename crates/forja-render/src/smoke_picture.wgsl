// What `smoke_light.wgsl` writes.
@group(1) @binding(2) var lights: texture_3d<f32>;
// Lumps that repeat to every side.
@group(1) @binding(3) var noise: texture_3d<f32>;
@group(1) @binding(4) var repeating: sampler;
// The depth of the solid things.
@group(1) @binding(5) var depths: texture_depth_2d;

struct Corner {
    @builtin(position) clip: vec4f,
}

// A box, as one strip of triangles.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let bit = 1u << index;
    let at = vec3f(f32((0x287au & bit) != 0), f32((0x02afu & bit) != 0), f32((0x31e3u & bit) != 0));
    return Corner(view.view_projection * vec4f(smoke.corner.xyz + at * smoke.size.xyz, 1));
}

// Metres after which the noise repeats: that of the large lumps, and that of the small ones.
const LARGE = 5.3;
const SMALL = 1.3;
// How much of the edge the noise eats.
const EATEN = 1.1;
// Light that reaches the deepest places between the lumps.
const BETWEEN = 0.62;
// Metres that the lumps climb in a second.
const CLIMB = 0.12;
// Metres between two places that a ray looks at, at least, and how many there are at most.
const NEAREST_LOOKS = 0.1;
const MOST_LOOKS = 72.0;
// With less than this left to see, what is behind does not matter.
const HIDDEN = 0.01;

// How much of it the holes leave, for those whose bit is in `near`.
fn outside_holes(place: vec3f, near: vec2u) -> f32 {
    var left = 1.0;
    var bits = near;
    while any(bits != vec2u(0)) {
        var index = 0u;
        if bits.x != 0 { index = firstTrailingBit(bits.x); bits.x &= bits.x - 1; }
        else { index = 32 + firstTrailingBit(bits.y); bits.y &= bits.y - 1; }
        let hole = smoke.holes[index];
        let way = hole.to.xyz - hole.from_.xyz;
        let along = saturate(dot(place - hole.from_.xyz, way) / max(dot(way, way), 0.000001));
        let away = distance(place, hole.from_.xyz + way * along);
        left = min(left, smoothstep(hole.from_.w * CLEAR, hole.from_.w, away));
    }
    return left;
}

// The holes that a ray comes near, one for each bit.
fn holes_near(start: vec3f, toward: vec3f) -> vec2u {
    var near = vec2u(0);
    for (var index = 0u; index < u32(smoke.size.w); index++) {
        let hole = smoke.holes[index];
        let way = hole.to.xyz - hole.from_.xyz;
        let from_ = hole.from_.xyz - start;
        // Without what goes along the ray, it is the distance from a point to a line.
        let flat_from = from_ - toward * dot(from_, toward);
        let flat_way = way - toward * dot(way, toward);
        let along = saturate(-dot(flat_from, flat_way) / max(dot(flat_way, flat_way), 0.000001));
        if length(flat_from + flat_way * along) < hole.from_.w {
            if index < 32 { near.x |= 1u << index; } else { near.y |= 1u << (index - 32); }
        }
    }
    return near;
}

fn lumps_at(place: vec3f) -> f32 {
    let moved = place - vec3f(0.4, 1, 0.2) * CLIMB * smoke.time.x;
    let large = textureSampleLevel(noise, repeating, moved / LARGE, 0).r;
    let small = textureSampleLevel(noise, repeating, moved.zxy / SMALL + 0.37, 0).r;
    return large * 0.65 + small * 0.35;
}

// How thick the smoke is at a place, from 0 to 1, and how much light reaches it between the lumps.
fn thick_at(place: vec3f, near: vec2u) -> vec2f {
    let amount = amount_at(place) * outside_holes(place, near);
    if amount <= 0.02 { return vec2f(0); }
    let lumps = lumps_at(place);
    let lumpy = amount + (lumps - 0.5) * EATEN;
    // The noise never puts smoke where the rules have none.
    let thick = smoothstep(EDGE.x, EDGE.y, lumpy) * smoothstep(0.02, 0.25, amount);
    return vec2f(thick, mix(BETWEEN, 1.0, smoothstep(0.25, 0.75, lumps)));
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let size = view.air.zw;
    let at = in.clip.xy / size;
    let column = column_at(vec2f(at.x * 2 - 1, 1 - at.y * 2));
    let toward = column.toward;
    // The part of the ray inside the box.
    let slow = select(toward, vec3f(0.000001), abs(toward) < vec3f(0.000001));
    let one = (smoke.corner.xyz - column.start) / slow;
    let other = (smoke.corner.xyz + smoke.size.xyz - column.start) / slow;
    let first = min(one, other);
    let last = max(one, other);
    let start = max(max(first.x, first.y), max(first.z, 0.0));
    var end = min(last.x, min(last.y, last.z));
    // The depth is measured straight ahead.
    let front = select(-view.eye.xyz, normalize(transpose(view.view_projection)[3].xyz), view.eye.w > 0);
    let solid = metres_away(textureLoad(depths, vec2i(in.clip.xy), 0));
    end = min(end, solid / max(dot(toward, front), 0.0001));
    if end <= start { return vec4f(0); }

    let near = holes_near(column.start, toward);
    let length = end - start;
    let looks = clamp(ceil(length / NEAREST_LOOKS), 1.0, MOST_LOOKS);
    let step = length / looks;
    // When several pictures are joined, each one looks at other places.
    let shift = fract((view.style.z * size.x + view.style.w * size.y) * 0.618 + 0.5);
    var sum = vec3f(0);
    var seen = 1.0;
    var middle = 0.0;
    for (var index = 0.0; index < looks; index += 1) {
        let away = start + (index + shift) * step;
        let place = column.start + toward * away;
        let thick = thick_at(place, near);
        if thick.x <= 0 { continue; }
        let left = exp(-thick.x * step * smoke.color.w);
        let light = textureSampleLevel(lights, reflection_sampler, in_box(place), 0);
        let part = seen * (1 - left);
        sum += light.rgb / max(light.a, 0.0001) * thick.y * part;
        middle += away * part;
        seen *= left;
        if seen < HIDDEN { seen = 0.0; break; }
    }
    let hides = 1 - seen;
    if hides <= 0 { return vec4f(0); }
    // The fog before it.
    let fog = fog_before(column.start + toward * middle / hides);
    return vec4f(sum * smoke.color.rgb * fog.a + fog.rgb * hides, hides);
}
