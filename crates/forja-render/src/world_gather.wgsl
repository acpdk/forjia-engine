// What each probe sees: rays to all sides find how far things are and the light that they send, and
// both are kept for each side it may be asked about.
struct Lit {
    normal: u32,
    front: u32,
    back: u32,
    front_once: u32,
    back_once: u32,
    front_again: u32,
    back_again: u32,
}
@group(1) @binding(3) var<storage, read> lit: array<Lit>;
@group(1) @binding(4) var written: texture_storage_2d<rgba16float, write>;
// The box of the probes, and the first ones along Z.
@group(1) @binding(5) var<uniform> box: vec4u;

// Rays of each probe, two for each pixel of its square, and those of one that lights no surface.
const RAYS = 128;
const FEW_RAYS = 32;
// Cells from a probe to the farthest ones that it lights, with room for where it moves.
const LIGHTS = 4.5;
// How much farther than what it found a probe sees, as a part of the distance between two probes, so
// that rounding does not hide the surface itself.
const TOLERANCE = 0.02;
// What each one found: its light and how far it went.
var<workgroup> found: array<vec4f, RAYS>;
// Where each one goes.
var<workgroup> rays: array<vec3f, RAYS>;
// The plane of what each one met, from the probe, in distances between two probes.
var<workgroup> planes: array<vec4f, RAYS>;
// Which of the 27 places near its own the probe took, or -1 when none is out of things.
var<workgroup> moved: i32;
// How many rays it sends.
var<workgroup> sent: i32;

// One of `count` directions spread evenly, each turned by the golden angle from the one before.
fn ray_of(index: i32, count: i32) -> vec3f {
    let height = 1 - (2 * f32(index) + 1) / f32(count);
    let turn = f32(index) * 2.3999632;
    return vec3f(vec2f(cos(turn), sin(turn)) * sqrt(1 - height * height), height).xzy;
}

// How far one of the places near that of a probe is from it, as parts of the distance between two.
fn step_to(index: i32) -> vec3f {
    return vec3f(vec3i(index % 3, index / 3 % 3, index / 9) - 1) * PROBE_STEP;
}

// Whether a surface is among the cells that the probe lights. Each of the 64 places that it looks at
// knows of those around it.
fn lights_surface(middle: vec3f, level: i32) -> bool {
    for (var index = 0; index < 64; index++) {
        let at = vec3f(vec3i(index % 4, index / 4 % 4, index / 16)) / 3 * 2 - 1;
        let cell = vec3i((middle - levels[level].xyz) / levels[level].w + at * LIGHTS);
        let inside = clamp(cell, vec3i(0), WORLD_CELLS - 1);
        if cells_to_surface(cells[cell_index(inside, level)]) < BAND - 0.5 { return true; }
    }
    return false;
}

// The place near that of the probe which is farthest from things.
fn free_place(middle: vec3f, level: i32) -> i32 {
    let side = levels[level].w;
    var best = TOUCHES + 0.3;
    var place = -1;
    for (var index = 0; index < 27; index++) {
        // Its own place first.
        let turned = (index + 13) % 27;
        let aside = step_to(turned) * CELLS_PER_PROBE;
        let cell = vec3i((middle + aside * side - levels[level].xyz) / side);
        // Farther than this it does not matter.
        let free = min(cells_to_surface(cells[cell_index(cell, level)]), 2.0) - length(aside) * 0.1;
        if free > best {
            best = free;
            place = turned;
        }
    }
    return place;
}

// How far the surface is that a ray met. The ray ends where it enters the cell that has it, so this
// goes on to the plane of the surface.
fn surface_along(hit: Hit, start: vec3f, toward: vec3f) -> f32 {
    if hit.cell < 0 { return hit.away; }
    let level = hit.cell / CELLS_OF_LEVEL;
    let index = hit.cell % CELLS_OF_LEVEL;
    let cell = vec3i(index, index / WORLD_CELLS.x, index / (WORLD_CELLS.x * WORLD_CELLS.y)) % WORLD_CELLS;
    let side = levels[level].w;
    let normal = unpack4x8snorm(lit[hit.cell].normal).xyz;
    let place = cell_middle(cell, level) - normal * cells_to_surface(cells[hit.cell]) * side;
    let falls = dot(toward, normal);
    if abs(falls) < 0.05 { return hit.away; }
    return clamp(dot(place - start, normal) / falls, hit.away - side, hit.away + side * 1.5);
}

// The plane of the surface in a cell, with the side of the probe as the positive one. What is far
// hides nothing that the probe lights.
fn plane_of(cell: i32, start: vec3f, toward: vec3f, gap: f32) -> vec4f {
    if cell < 0 { return vec4f(0, 0, 0, 1); }
    let normal = unpack4x8snorm(lit[cell].normal).xyz;
    let place = middle_of(cell) - normal * cells_to_surface(cells[cell]) * levels[cell / CELLS_OF_LEVEL].w;
    let facing = select(normal, -normal, dot(normal, toward) > 0);
    return vec4f(facing, clamp(dot(facing, start - place) / gap, -1, PROBE_SIGHT));
}

// The light of a cell, or of the sky. Only that of the own box may still be without what bounced.
fn light_from(cell: i32, toward: vec3f) -> vec3f {
    if cell < 0 {
        return select(view.ambient.rgb, sky_from(toward, 0.2), view.ambient.w > 0);
    }
    let surface = lit[cell];
    let is_back = dot(unpack4x8snorm(surface.normal).xyz, toward) > 0;
    if box.z != 1 && cell / CELLS_OF_LEVEL == i32(box.x) {
        if box.z == 0 { return unpack_light(select(surface.front_once, surface.back_once, is_back)); }
        return unpack_light(select(surface.front_again, surface.back_again, is_back));
    }
    return unpack_light(select(surface.front, surface.back, is_back));
}

const NOTHING = 1048575u;
// Whether it must send all its rays again, and whether something that it sees changed.
var<workgroup> is_whole: u32;
var<workgroup> is_new: atomic<u32>;
var<workgroup> is_moved: atomic<u32>;
var<workgroup> any_moved: u32;
// The mean light on each side is a matrix of 64 pixels by 128 rays. It is nearly the product of two
// thin ones, of 16 numbers for each pixel and for each ray. What is far has few rays for each pixel.
// For 128 rays and then for 32: the first, the second, and 16 rays with their weights.
@group(1) @binding(7) var<storage, read> mixing: array<u32>;
const THIN = 16;
// Most of the light that a bounce may give back of the one before.
const MOST_BACK = 0.7;
var<workgroup> first_light: array<vec3f, 64>;
var<workgroup> back: vec3f;
var<workgroup> parts: array<vec3f, 64>;
var<workgroup> mixed: array<vec3f, THIN>;
var<workgroup> differs: atomic<u32>;
var<workgroup> traced: atomic<u32>;

@compute @workgroup_size(8, 8)
fn gather(
    @builtin(workgroup_id) group: vec3u,
    @builtin(local_invocation_id) pixel: vec3u,
    @builtin(local_invocation_index) index: u32,
) {
    let level = i32(box.x);
    let probe = vec3i(group + vec3u(0, 0, box.y));
    let own = place_in(probe, level);
    let gap = levels[level].w * CELLS_PER_PROBE;
    let middle = levels[level].xyz + (vec3f(probe) + 0.5) * gap;
    let is_first = box.z == 0;
    if index == 0 {
        // Something moved among the cells that say where it is and how many rays it sends.
        let wide = vec3f(LIGHTS + BAND + 1) * levels[level].w;
        let is_near = touches(middle, wide, level);
        let whole = is_first && (recall(M_WHOLE + level) != 0 || is_near);
        let known = recall(M_PLACE + own);
        moved = i32(known & 255) - 1;
        sent = i32(known >> 8);
        is_whole = 0;
        if whole {
            let place = free_place(middle, level);
            let rays = select(FEW_RAYS, RAYS, lights_surface(middle, level));
            is_whole = u32(recall(M_WHOLE + level) != 0 || place != moved || rays != sent);
            moved = place;
            sent = rays;
            atomicStore(&memory[M_PLACE + own], u32(place + 1) | u32(rays) << 8);
        }
        if recall(M_SKY) != 0 { atomicStore(&is_new, 1u); }
        let stamp = recall(M_STAMP);
        if box.z == 1 && (recall(M_PROBE_NEW + own) == stamp || recall(M_PROBE_AGAIN + own) == stamp) {
            atomicStore(&is_new, 1u);
        }
        if is_whole != 0 { atomicStore(&is_new, 1u); atomicStore(&is_moved, 1u); atomicStore(&differs, 1u); }
        let seen_new = recall(M_SEEN_NEW + own);
        if !is_first && seen_new / 2 == recall(M_STAMP) {
            atomicStore(&is_new, 1u);
            atomicStore(&is_moved, seen_new & 1);
        }
    }
    let whole = workgroupUniformLoad(&is_whole) != 0;
    let place = workgroupUniformLoad(&moved);
    let amount = workgroupUniformLoad(&sent);
    let start = middle + step_to(max(place, 0)) * gap;
    if place >= 0 {
        for (var ray = i32(index); ray < amount; ray += 64) {
            let toward = ray_of(ray, amount);
            let at = M_RAYS + own * RAYS + ray;
            var word = recall(at);
            var far = f32(word & 4095) / 4095 * PROBE_SIGHT * gap;
            // What is kept of the distance ends soon, so the cell says it.
            if (word & 4095) == 4095 {
                if (word >> 12) == NOTHING { far = 1e9; } else { far = distance(start, middle_of(i32(word >> 12))) ; }
            }
            if is_first && (whole || is_crossed(start, toward, far, level)) {
                let hit = trace(start, toward, level, 10000);
                let away = min(surface_along(hit, start, toward) / gap + TOLERANCE, PROBE_SIGHT);
                let now = select(u32(hit.cell), NOTHING, hit.cell < 0) << 12 | u32(clamp(away / PROBE_SIGHT, 0, 1) * 4095 + 0.5);
                if now != word { atomicStore(&memory[at], now); atomicStore(&is_new, 1u); atomicStore(&is_moved, 1u); }
                // Another surface may be in the same cell.
                if hit.cell >= 0 && is_marked(M_CHANGED, block_of(hit.cell)) {
                    atomicStore(&is_new, 1u);
                    atomicStore(&is_moved, 1u);
                }
                word = now;
                atomicStore(&traced, 1u);
            }
            let cell = select(i32(word >> 12), -1, (word >> 12) == NOTHING);
            if cell >= 0 {
                let is_own = cell / CELLS_OF_LEVEL == level;
                let mask = select(select(M_BIT, M_BIT_AGAIN, is_own && box.z == 2), M_BIT_ONCE, is_own && is_first);
                if is_marked(mask, cell) { atomicStore(&is_new, 1u); }
            }
            rays[ray] = toward;
            planes[ray] = plane_of(select(cell, -1, (word & 4095) == 4095), start, toward, gap);
            found[ray] = vec4f(light_from(cell, toward), f32(word & 4095) / 4095 * PROBE_SIGHT);
        }
    }
    workgroupBarrier();
    if index == 0 {
        if atomicLoad(&traced) != 0 { count(1); }
        any_new = atomicLoad(&is_new);
        any_moved = atomicLoad(&is_moved);
        if any_new != 0 {
            count(select(5, 2, is_first));
            if is_first { atomicStore(&memory[M_SEEN_NEW + own], recall(M_STAMP) * 2 + any_moved); }
        }
    }
    if workgroupUniformLoad(&any_new) == 0 { return; }
    let has_moved = workgroupUniformLoad(&any_moved) != 0;
    let table = select(4096, 0, amount == RAYS);
    let lane = i32(index);
    var part = vec3f(0);
    if place >= 0 {
        for (var ray = lane / THIN; ray < amount; ray += 4) {
            part += found[ray].rgb * bitcast<f32>(mixing[table + 1024 + lane % THIN * RAYS + ray]);
        }
    }
    parts[index] = part;
    workgroupBarrier();
    if lane < THIN { mixed[lane] = parts[lane] + parts[lane + 16] + parts[lane + 32] + parts[lane + 48]; }
    workgroupBarrier();
    var light = vec3f(0);
    for (var number = 0; number < THIN; number++) {
        light += mixed[number] * bitcast<f32>(mixing[table + lane * THIN + number]);
    }
    if box.z == 1 {
        // After some bounces each one gives back the same part of the one before, so the last two say what
        // all those that follow add.
        let one = unpack_light(recall(M_ONCE + own * 128 + lane));
        let two = unpack_light(recall(M_AGAIN + own * 64 + lane));
        parts[index] = light - two;
        first_light[index] = two - one;
        workgroupBarrier();
        if lane == 0 {
            var before = vec3f(0);
            var last = vec3f(0);
            for (var pixel = 0; pixel < 64; pixel++) {
                before += first_light[pixel];
                last += parts[pixel];
            }
            back = clamp(last / max(before, vec3f(1e-6)), vec3f(0), vec3f(MOST_BACK));
        }
        light = two + (light - two) / (1 - workgroupUniformLoad(&back));
    }
    var seen = vec2f(0);
    var plane = vec4f(0);
    if has_moved && place >= 0 {
        for (var number = 0; number < 16; number++) {
            let word = mixing[table + 3072 + lane * 16 + number];
            let away = found[word & 255].a;
            let share = f32(word >> 8) / 16777215;
            seen += vec2f(away, away * away) * share;
            plane += planes[word & 255] * share;
        }
    }
    let corner = vec2i(pixel.xy);
    // How near the plane is along this side. As 1 divided by it, what is between two pixels is right.
    let side = unfold(vec4f(vec2f(pixel.xy) + 0.5, 0, 0), f32(PROBE_SIDE));
    let wall = -dot(plane.xyz, side) / max(plane.w, 0.02);
    // The probe beside it may read a little of this one, so even without rays these are numbers.
    let known = vec4f(max(light, vec3f(0)), f32(place));
    if box.z == 0 {
        // Goes on to other things only if it changed.
        let at = M_ONCE + own * 128 + i32(index);
        let packed = pack_light(known.rgb);
        if !is_close(packed, recall(at)) || has_moved { atomicStore(&differs, 1u); }
        workgroupBarrier();
        if atomicLoad(&differs) == 0 { return; }
        atomicStore(&memory[at], packed);
        if index == 0 {
            atomicStore(&memory[M_PROBE_NEW + own], recall(M_STAMP));
            count_new();
        }
    }
    if box.z == 2 {
        let at = M_AGAIN + own * 64 + i32(index);
        let packed = pack_light(known.rgb);
        // The one before says whether it sees things from another place.
        if !is_close(packed, recall(at)) || recall(M_PROBE_NEW + own) == recall(M_STAMP) { atomicStore(&differs, 1u); }
        workgroupBarrier();
        if atomicLoad(&differs) == 0 { return; }
        atomicStore(&memory[at], packed);
        if index == 0 { atomicStore(&memory[M_PROBE_AGAIN + own], recall(M_STAMP)); }
    }
    textureStore(written, probe_square(probe, level, 0) + corner, known);
    // How far things are does not change with the light.
    if has_moved { textureStore(written, probe_square(probe, level, 1) + corner, vec4f(seen, wall, 0)); }
}

fn count_new() { atomicAdd(&memory[M_STATS + 3], 1u); }

var<workgroup> any_new: u32;

fn middle_of(index: i32) -> vec3f {
    let inside = index % CELLS_OF_LEVEL;
    let cell = vec3i(inside, inside / WORLD_CELLS.x, inside / (WORLD_CELLS.x * WORLD_CELLS.y)) % WORLD_CELLS;
    return cell_middle(cell, index / CELLS_OF_LEVEL);
}

// Whether something that moved is less than `wide` from a place.
fn touches(middle: vec3f, wide: vec3f, level: i32) -> bool {
    for (var index = 0; index < i32(recall(M_BOXES)); index++) {
        let at = M_BOX + (level * MOST_BOXES + index) * 8;
        let low = vec3f(number(at), number(at + 1), number(at + 2));
        let high = vec3f(number(at + 4), number(at + 5), number(at + 6));
        if all(low < middle + wide) && all(high > middle - wide) { return true; }
    }
    return false;
}
