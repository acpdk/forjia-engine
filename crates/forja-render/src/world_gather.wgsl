// What each probe sees: rays to all sides find how far things are and the light that they send, and
// both are kept for each side it may be asked about.
struct Lit {
    normal: u32,
    front: u32,
    back: u32,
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
// The part of the distance to things that the empty box of a probe takes, because between two sides that it
// knows they may be nearer.
const ROOM_LEFT = 0.95;
// How many sizes it may have to each side, from none.
const ROOMS = 8;
const LAST_STEP = ROOMS - 1;
// What each one found: its light and how far it went.
var<workgroup> found: array<vec4f, RAYS>;
// Where each one goes.
var<workgroup> rays: array<vec3f, RAYS>;
// Which of the 27 places near its own the probe took, or -1 when none is out of things.
var<workgroup> moved: i32;
// What the height of the empty box of the probe loses for each width, in steps.
var<workgroup> lost: array<atomic<i32>, ROOMS>;
// How wide and how high that box is, in steps.
var<workgroup> empty: vec2i;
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

fn light_from(hit: Hit, toward: vec3f) -> vec3f {
    if hit.cell < 0 {
        return select(view.ambient.rgb, sky_from(toward, 0.2), view.ambient.w > 0);
    }
    let surface = lit[hit.cell];
    let is_back = dot(unpack4x8snorm(surface.normal).xyz, toward) > 0;
    return unpack_light(select(surface.front, surface.back, is_back));
}

// Takes from the height of each box around the probe what does not fit, with things `away` in one direction.
// The boxes are as wide to each side.
fn fit_boxes(toward: vec3f, away: f32) {
    let side = abs(toward);
    // In steps.
    let free = away * ROOM_LEFT / ROOM_STEP;
    for (var wide = 1; wide <= LAST_STEP; wide++) {
        // What is beyond the side of the box does not matter.
        if free * max(side.x, side.z) >= f32(wide) { continue; }
        atomicMax(&lost[wide], LAST_STEP - min(i32(free * side.y), LAST_STEP));
    }
}

// The one with the most room.
fn empty_box() -> vec2i {
    var most = -1;
    var room = vec2i(0);
    for (var wide = 1; wide <= LAST_STEP; wide++) {
        let high = LAST_STEP - atomicLoad(&lost[wide]);
        if wide * wide * high > most {
            most = wide * wide * high;
            room = vec2i(wide, high);
        }
    }
    return room;
}

@compute @workgroup_size(8, 8)
fn gather(
    @builtin(workgroup_id) group: vec3u,
    @builtin(local_invocation_id) pixel: vec3u,
    @builtin(local_invocation_index) index: u32,
) {
    let level = i32(box.x);
    let probe = vec3i(group + vec3u(0, 0, box.y));
    let gap = levels[level].w * CELLS_PER_PROBE;
    let middle = levels[level].xyz + (vec3f(probe) + 0.5) * gap;
    if index == 0 {
        moved = free_place(middle, level);
        sent = select(FEW_RAYS, RAYS, lights_surface(middle, level));
    }
    let place = workgroupUniformLoad(&moved);
    let count = workgroupUniformLoad(&sent);
    let start = middle + step_to(max(place, 0)) * gap;
    if place >= 0 {
        for (var ray = i32(index); ray < count; ray += 64) {
            let toward = ray_of(ray, count);
            let hit = trace(start, toward, level, 10000);
            rays[ray] = toward;
            found[ray] = vec4f(light_from(hit, toward), min(surface_along(hit, start, toward) / gap + TOLERANCE, PROBE_SIGHT));
        }
    }
    workgroupBarrier();
    let toward = unfold(vec4f(vec2f(pixel.xy) + 0.5, 0, 0), f32(PROBE_SIDE));
    var light = vec4f(0);
    var far = vec3f(0);
    for (var ray = 0; ray < count; ray++) {
        let facing = max(dot(rays[ray], toward), 0);
        light += vec4f(found[ray].rgb, 1) * facing;
        let near = facing * facing * facing * facing;
        let nearer = near * near * near * near;
        far += vec3f(found[ray].a, found[ray].a * found[ray].a, 1) * nearer * nearer;
    }
    let corner = vec2i(pixel.xy);
    let away = far.x / max(far.z, 1e-20);
    // One that lights no surface is not asked.
    if count == RAYS { fit_boxes(toward, away); }
    workgroupBarrier();
    if index == 0 { empty = empty_box(); }
    let room = workgroupUniformLoad(&empty);
    let told = select(-1, place + ((room.x + (room.y << ROOM_BITS)) << PLACE_BITS), place >= 0);
    // The probe beside it may read a little of this one, so even without rays these are numbers.
    let known = vec4f(light.rgb / max(light.a, 0.0001), f32(told));
    textureStore(written, probe_square(probe, level, 0) + corner, known);
    textureStore(written, probe_square(probe, level, 1) + corner, vec4f(away, far.y / max(far.z, 1e-20), 0, 0));
}
