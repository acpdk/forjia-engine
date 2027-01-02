// The light that arrives from all sides around the camera, as `world_gather.wgsl` writes it. Put
// after `light.wgsl` in every shader.

// Boxes around the camera, each one twice as large as the one before, as in `world.rs`.
const LEVELS = 5;
// Cells and probes along the sides of each one.
const WORLD_CELLS = vec3i(64, 32, 64);
const PROBES = vec3i(16, 8, 16);
const CELLS_PER_PROBE = 4.0;
// Pixels of a side of what a probe knows, which is folded in a square as an octahedron.
const PROBE_SIDE = 8;
// Further than so many times the distance between two probes, a probe does not say how far things are.
const PROBE_SIGHT = 2.0;
// Pixels of all the squares, as `world.rs` makes the texture.
const PROBES_SIZE = vec2f(vec2i(PROBES.x * PROBES.z, PROBES.y * LEVELS * 2) * PROBE_SIDE);
// How far a probe may move to each side to be out of things, as a part of the same distance.
const PROBE_STEP = 0.35;
// A probe tells in one number, with so many bits for each, its place among the 27 of `free_place`, and how wide and
// how high the box around it is that has nothing inside. The box goes in steps of this part of the same distance.
// Numbers of 16 bits keep no more than these 11.
const PLACE_BITS = 5u;
const ROOM_BITS = 3u;
const ROOM_STEP = 0.25;

// A probe that could count for less than this part of those before it is left out. What it takes to stay is
// subtracted from the others too, so that none comes or goes at once.
const LITTLE = 0.02;
// The same for the light that is reflected: on what reflects much, and on what reflects so little that nobody
// sees the difference. Both are less than the eighth that one of the probes always has.
const LITTLE_MIRRORED = 0.02;
const LITTLE_IF_DULL = 0.12;

// Whether the light is computed at all. Without it, the pipelines of `Stage` leave this code out, so
// that no game waits for what it does not ask for. `HAS_BOXES` does it for all those of a game.
override KNOWS_AROUND: bool = true;

// The lowest corner of each box and the side of its cells, which is 0 when there are none.
// Those of `prepared.wgsl` come after them.
@group(0) @binding(12) var<uniform> levels: array<vec4f, LEVELS + PREPARED_LEVELS>;
// Two squares for each probe: the light on a surface that looks at each side, with where the probe moved and
// its empty box in the last number, or -1 when it has no place out of things; and how far things are, with
// its square.
// Or the cubes of `prepared.wgsl`.
@group(0) @binding(13) var probes: texture_2d<f32>;

// Whether this picture has it.
fn has_around() -> bool {
    return has_prepared() || (HAS_BOXES && KNOWS_AROUND && levels[0].w > 0);
}

// The place of a probe that has one, and how wide and how high its empty box is, in steps.
fn told_by(number: f32) -> vec3i {
    let bits = u32(number + 0.5);
    let wide = extractBits(bits, PLACE_BITS, ROOM_BITS);
    return vec3i(vec3u(extractBits(bits, 0u, PLACE_BITS), wide, bits >> (PLACE_BITS + ROOM_BITS)));
}

// The corner of a square of a probe, in pixels.
fn probe_square(probe: vec3i, level: i32, kind: i32) -> vec2i {
    let row = probe.y + PROBES.y * (level * 2 + kind);
    return vec2i(probe.x + PROBES.x * probe.z, row) * PROBE_SIDE;
}

// One pixel of them, which looks at the side that `folded` says.
fn read_probe(probe: vec3i, level: i32, kind: i32, folded: vec2f) -> vec4f {
    return textureSampleLevel(
        probes, reflection_sampler, (vec2f(probe_square(probe, level, kind)) + folded) / PROBES_SIZE, 0);
}

// Where a square looks at a side, in pixels from its corner.
fn fold_probe(toward: vec3f) -> vec2f {
    return fold(toward, f32(PROBE_SIDE)) * f32(PROBE_SIDE);
}

// The way back to what looks at a surface, and 1, when it is not the camera.
var<private> looked_from: vec4f = vec4f(0);

// Without a picture there is no camera.
fn toward_camera(place: vec3f) -> vec3f {
    if looked_from.w > 0 { return looked_from.xyz; }
    if view.air.z == 0 { return vec3f(0); }
    let ray = view.place.xyz - place;
    return select(view.eye.xyz, ray / max(length(ray), 0.0001), view.eye.w > 0);
}

// The light on a surface, and the light that arrives at the same place from another side. The last number
// of each is how much of it is known.
struct Arriving {
    normal: vec4f,
    other: vec4f,
}

// The light on a surface in one box, from the eight probes around it, and how much of it they know. What
// arrives from the `other` side comes from those of them that count for more than `least` of all, and from none
// with 1.
fn arriving_in(level: i32, place: vec3f, normal: vec3f, other: vec3f, least: f32) -> Arriving {
    let gap = levels[level].w * CELLS_PER_PROBE;
    // Away from the surface and towards the camera, which nothing hides from it, so that what is near a
    // corner is lit from its own side of a thin wall.
    let raised = place + (normal * 0.2 + toward_camera(place) * 0.45) * gap;
    let at = (place - levels[level].xyz) / gap - 0.5;
    let last = vec3f(PROBES - 1);
    let edges = min(at, last - at);
    var share = saturate(min(edges.x, min(edges.y, edges.z)));
    // The box goes with the camera by whole probes, and where it ends would jump with it. So its light ends a
    // little before, at places that go with the camera itself.
    if view.air.z != 0 && view.eye.w > 0 {
        let within = last / 2 - 0.5 - abs(place - view.place.xyz) / gap;
        share = min(share, saturate(min(within.x, min(within.y, within.z))));
    }
    if share <= 0 { return Arriving(vec4f(0), vec4f(0)); }
    let first = floor(at);
    let part = at - first;
    let folded = fold_probe(normal);
    // The nearest first, so that more of the others count little.
    let nearest = vec3i(part + 0.5);
    var sum = vec4f(0);
    // How much each probe counts.
    var low = vec4f(0);
    var high = vec4f(0);
    for (var index = 0; index < 8; index++) {
        let corner = nearest ^ vec3i(index & 1, (index >> 1) & 1, index >> 2);
        let sides = mix(1 - part, part, vec3f(corner));
        let near = sides.x * sides.y * sides.z + 0.0001;
        let little = sum.a * LITTLE;
        if near * 1.01 <= little { continue; }
        let probe = vec3i(first) + corner;
        let light = read_probe(probe, level, 0, folded);
        // In a solid thing it knows nothing.
        if light.a < 0 { continue; }
        let told = told_by(light.a);
        let steps = told.x;
        let moved = vec3f(vec3i(steps % 3, steps / 3 % 3, steps / 9) - 1) * PROBE_STEP;
        let ray = levels[level].xyz + (vec3f(probe) + 0.5 + moved) * gap - raised;
        let away = max(length(ray), 0.0001);
        let toward = ray / away;
        // Those behind the surface count little.
        let facing = dot(toward, normal) * 0.5 + 0.5;
        var weight = (facing * facing + 0.01) * near - little;
        if weight <= 0 { continue; }
        // Nothing is between inside of its empty box, and most surfaces are there.
        let room = vec2f(told.yz) * ROOM_STEP * gap;
        if max(abs(ray.x), abs(ray.z)) <= room.x && abs(ray.y) <= room.y {
            sum += vec4f(light.rgb, 1) * weight;
            low += weight * vec4f(vec4i(index) == vec4i(0, 1, 2, 3));
            high += weight * vec4f(vec4i(index) == vec4i(4, 5, 6, 7));
            continue;
        }
        // The chance that nothing is between, as Chebyshev says.
        let far = read_probe(probe, level, 1, fold_probe(-toward)).rg * vec2f(gap, gap * gap);
        // Around a corner things are nearer than the corner itself, and a probe mixes both.
        if away * 0.97 > far.r {
            let spread = max(far.g - far.r * far.r, gap * gap * 0.0005);
            let beyond = away * 0.97 - far.r;
            // A small chance is none, so that light does not come through a corner.
            let chance = saturate((spread / (spread + beyond * beyond) - 0.25) / 0.75);
            weight *= max(chance * chance * chance, 0.0001);
        }
        sum += vec4f(light.rgb, 1) * weight;
        low += weight * vec4f(vec4i(index) == vec4i(0, 1, 2, 3));
        high += weight * vec4f(vec4i(index) == vec4i(4, 5, 6, 7));
    }
    if sum.a <= 0 { return Arriving(vec4f(0), vec4f(0)); }
    let found = vec4f(sum.rgb / sum.a, 1) * share;
    if least >= 1 { return Arriving(found, vec4f(0)); }
    let other_folded = fold_probe(other);
    var other_sum = vec4f(0);
    for (var index = 0; index < 8; index++) {
        let of_all = select(high, low, index < 4);
        let weight = of_all[index & 3] - sum.a * least;
        if weight <= 0 { continue; }
        let corner = nearest ^ vec3i(index & 1, (index >> 1) & 1, index >> 2);
        let probe = vec3i(first) + corner;
        other_sum += vec4f(read_probe(probe, level, 0, other_folded).rgb, 1) * weight;
    }
    return Arriving(found, vec4f(other_sum.rgb / other_sum.a, 1) * share);
}

// The light from all sides on a surface at `place` that looks at `normal`, and how much of it is
// known, from the finest box that has it.
fn arriving(place: vec3f, normal: vec3f) -> vec4f {
    if has_prepared() { return prepared_on(prepared_at(place, normal), normal); }
    return arriving_from(0, place, normal);
}

// The same with only the boxes from `first`.
fn arriving_from(first: i32, place: vec3f, normal: vec3f) -> vec4f {
    var sum = vec4f(0);
    if !has_around() { return sum; }
    for (var level = first; level < LEVELS && sum.a < 0.999; level++) {
        sum += arriving_in(level, place, normal, normal, 1).normal * (1 - sum.a);
    }
    return sum;
}

// The light on a surface and the one that arrives from another side, of which it reflects the share `shine`.
fn arriving_twice(place: vec3f, normal: vec3f, other: vec3f, shine: vec3f) -> Arriving {
    var sum = Arriving(vec4f(0), vec4f(0));
    if !has_around() { return sum; }
    if has_prepared() {
        let light = prepared_at(place, normal);
        return Arriving(prepared_on(light, normal), prepared_on(light, other));
    }
    let most = max(shine.r, max(shine.g, shine.b));
    let least = mix(LITTLE_IF_DULL, LITTLE_MIRRORED, saturate(most * 4));
    for (var level = 0; level < LEVELS && sum.normal.a < 0.999; level++) {
        let more = arriving_in(level, place, normal, other, least);
        let left = 1 - sum.normal.a;
        sum.normal += more.normal * left;
        sum.other += more.other * left;
    }
    return sum;
}

// What a surface reflects of the sky where no room says it: all of it in the open, and less where
// things leave less light from there. A rough one reflects the light of the things too.
fn mirrored_sky(place: vec3f, toward: vec3f, roughness: f32) -> vec3f {
    return mirrored_with(arriving(place, toward), toward, roughness);
}

// The same when what arrives from there is known.
fn mirrored_with(around: vec4f, toward: vec3f, roughness: f32) -> vec3f {
    let has_sky = view.ambient.w > 0;
    let sky = select(view.ambient.rgb, sky_from(toward, roughness), has_sky);
    if !has_around() { return sky; }
    let open = select(view.ambient.rgb, sky_from(toward, 1), has_sky);
    let bright = vec3f(0.2126, 0.7152, 0.0722);
    let seen = min(dot(around.rgb, bright) / max(dot(open, bright), 0.0001), 1);
    return mix(sky, mix(sky * seen, around.rgb, roughness), around.a);
}

// How much more a surface takes from the side that it looks at.
const FLAT_FACING = 1.3;

// The same in a flat level, as `flat_bounces.wgsl` writes it in `probes`: a quarter of the texture for what
// arrives from each quarter of a turn. `levels` has the corner of the map at the top left, the metres between
// two probes and -1, or -2 before the first bounce, and then how many probes there are.
fn flat_around(place: vec3f, normal: vec3f) -> vec3f {
    if levels[0].w < -1.5 { return vec3f(0); }
    let count = levels[1].xy;
    let away = (place.xy - levels[0].xy) * vec2f(1, -1) / levels[0].z;
    let at = clamp(away + 0.25, vec2f(0.5), count - 0.5);
    var sum = vec3f(0);
    var whole = 0.0;
    for (var side = 0; side < 4; side++) {
        let corner = vec2f(f32(side & 1), f32(side >> 1));
        let light = textureSampleLevel(probes, reflection_sampler, (at + corner * count) / (count * 2), 0).rgb;
        // The middle of each quarter of a turn, counter-clockwise from the right.
        let toward = vec2f(select(1.0, -1.0, side == 1 || side == 2), select(1.0, -1.0, side >= 2)) * 0.7071;
        let weight = max(1 + FLAT_FACING * dot(toward, normal.xy), 0);
        sum += light * weight;
        whole += weight;
    }
    return sum / whole;
}
