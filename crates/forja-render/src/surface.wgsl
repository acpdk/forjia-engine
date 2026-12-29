// EXPERIMENT: surfaces with memory. Small pieces of surface, in a hash table of the scene, keep what
// each of 64 fixed rays met. The light is read again from the cells of `world.wgsl`, so a change of light
// needs no ray, and what is no longer there is forgotten whole: nothing is averaged over time.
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

const PIECES = 65536u;
const RAYS = 64;
const TRIES = 8u;
const MOST_MOVED = 32;
struct Piece {
    place: vec3f,
    normal: u32,
    light: u32,
    // How many times it was computed.
    age: u32,
    side: f32,
    // Which of the four patterns of rays it has.
    pattern: u32,
    // Where the pixel that made it was, for when `place` is in a thing beside it.
    seed: vec3f,
    // How far things are, as the mean of their inverses.
    near: f32,
    // How its light changes when the surface turns, as a share of it, and its light joined with
    // that of its neighbours.
    turned: u32,
    shown: u32,
    // The last change of the scene that it knows, and how many times it was computed since then.
    knows: u32,
    since: u32,
    // The cell that each ray met, and how far it was.
    rays: array<u32, RAYS>,
}
@group(1) @binding(4) var<storage, read_write> pieces: array<Piece>;
// For each piece its key, the last picture that saw it, and whether something moved near it.
struct Table {
    // Work groups for the indirect call, how many are due first, how many later, and how many are seen.
    groups: vec3u,
    urgent: atomic<u32>,
    later: atomic<u32>,
    seen: atomic<u32>,
    // Counts to print: rays traced, pieces made, pieces done, and pieces with no place.
    traced: atomic<u32>,
    made: atomic<u32>,
    done: atomic<u32>,
    lost: atomic<u32>,
    before: u32,
    space: u32,
    joined: vec3u,
    more_space: u32,
    keys: array<atomic<u32>, PIECES>,
    saw: array<atomic<u32>, PIECES>,
    stale: array<u32, PIECES>,
    first: array<u32, PIECES>,
    second: array<u32, PIECES>,
    all: array<u32, PIECES>,
}
@group(1) @binding(5) var<storage, read_write> table: Table;
struct Ask {
    picture: u32,
    // Most pieces to compute in this picture.
    most: u32,
    // How many boxes of `moved`.
    boxes: u32,
    // One bit for each box of cells whose light cannot be read now.
    unready: u32,
    // Pixels of the picture that a piece has at least, and 1 when every pixel asks.
    pixels: f32,
    whole: u32,
    // Rays traced again each time, of 64.
    again: u32,
    // Whether the bounces that the cells do not have are added.
    endless: u32,
    // Goes up while anything that gives or stops light changes.
    change: u32,
    // How many boxes of `moving`.
    movers: u32,
    space: vec2u,
    moved: array<vec4f, 64>,
    // Things that moved a moment ago. The memory is of places, so they have none and get the light of
    // the probes.
    moving: array<vec4f, 256>,
}
@group(1) @binding(6) var<uniform> ask: Ask;
@group(1) @binding(7) var depths: texture_depth_2d;
@group(1) @binding(8) var written: texture_storage_2d<rgba16float, write>;

struct Spot {
    place: vec3f,
    normal: vec3f,
    away: f32,
}

fn seen_at(pixel: vec2i) -> vec4f {
    let size = vec2i(textureDimensions(depths));
    let inside = clamp(pixel, vec2i(0), size - 1);
    let away = metres_away(textureLoad(depths, inside, 0));
    let part = (vec2f(inside) + 0.5) / vec2f(size) * 2 - 1;
    let column = column_at(vec2f(part.x, -part.y));
    let front = -normalize(view_front());
    let far = select(away, away / max(dot(column.toward, -front), 0.001), view.eye.w > 0);
    return vec4f(column.start + column.toward * far, away);
}

fn view_front() -> vec3f {
    if view.eye.w > 0 { return transpose(view.view_projection)[3].xyz; }
    return -view.eye.xyz;
}

fn raw(pixel: vec2i) -> f32 {
    return textureLoad(depths, clamp(pixel, vec2i(0), vec2i(textureDimensions(depths)) - 1), 0);
}

// The step from a pixel to the next one on the same surface: the side whose two pixels are in line
// with this one, because the depth of a flat surface changes evenly along the picture.
fn step_along(pixel: vec2i, way: vec2i, middle: vec3f) -> vec3f {
    let size = vec2i(textureDimensions(depths));
    let depth = raw(pixel);
    var before = abs(2 * raw(pixel - way) - raw(pixel - 2 * way) - depth);
    var after = abs(2 * raw(pixel + way) - raw(pixel + 2 * way) - depth);
    if any(pixel - 2 * way < vec2i(0)) { before = 10.0; }
    if any(pixel + 2 * way >= size) { after = 10.0; }
    if before < after { return middle - seen_at(pixel - way).xyz; }
    return seen_at(pixel + way).xyz - middle;
}

// The exact normal of the shape that is at a place. The depth of the picture gives a wrong one where two
// surfaces meet, and one for each triangle of a ball. Models keep the one of the depth.
fn normal_of(place: vec3f, seen: vec3f, near: f32) -> vec3f {
    let level = level_with(place, 0);
    if level < 0 { return seen; }
    let first = vec3i(floor((place - levels[level].xyz) / levels[level].w - 0.5));
    var best = -2.0;
    var normal = seen;
    var last = 65535u;
    for (var index = 0; index < 8; index++) {
        let cell = clamp(first + vec3i(index & 1, (index >> 1) & 1, index >> 2), vec3i(0), WORLD_CELLS - 1);
        let word = cells[cell_index(cell, level)];
        let thing = 65535 - (word & 65535);
        if word == 0 || thing == last { continue; }
        last = thing;
        if things[thing].half.w == 3 || all(things[thing].half == vec4f(0)) { continue; }
        let here = distance_to(thing, place);
        if abs(here) > near { continue; }
        let step = 0.002;
        let slope = vec3f(
            distance_to(thing, place + vec3f(step, 0, 0)) - distance_to(thing, place - vec3f(step, 0, 0)),
            distance_to(thing, place + vec3f(0, step, 0)) - distance_to(thing, place - vec3f(0, step, 0)),
            distance_to(thing, place + vec3f(0, 0, step)) - distance_to(thing, place - vec3f(0, 0, step)),
        );
        let steep = length(slope);
        if steep < 0.0001 { continue; }
        let agrees = dot(slope / steep, seen);
        // What looks away from the camera is not what is seen.
        if agrees > best && dot(slope, toward_camera(place)) > 0 { best = agrees; normal = slope / steep; }
    }
    return normal;
}

fn is_moving(place: vec3f) -> bool {
    var is_in = false;
    for (var index = 0u; index < ask.movers; index++) {
        is_in |= all(place > ask.moving[index * 2].xyz) && all(place < ask.moving[index * 2 + 1].xyz);
    }
    return is_in;
}

fn spot_at(pixel: vec2i) -> Spot {
    let middle = seen_at(pixel);
    let across = step_along(pixel, vec2i(1, 0), middle.xyz);
    let down = step_along(pixel, vec2i(0, 1), middle.xyz);
    let normal = normalize(cross(down, across));
    return Spot(middle.xyz, normal_of(middle.xyz, normal, middle.w * 0.002 + 0.01), middle.w);
}

// The side of the pieces for what is so far away, as a power of two.
fn side_for(away: f32) -> f32 {
    let height = f32(textureDimensions(depths).y) * 2;
    let zoom = length(transpose(view.view_projection)[1].xyz);
    let pixel = 2 * select(1.0, away, view.eye.w > 0) / (zoom * height);
    return exp2(ceil(log2(max(pixel * ask.pixels, 0.03))));
}

fn mixed(word: u32) -> u32 {
    var it = word * 747796405u + 2891336453u;
    it = ((it >> ((it >> 28) + 4)) ^ it) * 277803737u;
    return (it >> 22) ^ it;
}

struct Key {
    slot: u32,
    mark: u32,
}

// Which side a normal looks at, in steps of about 35 degrees.
fn key_of(cell: vec3i, side: f32, normal: vec3f) -> Key {
    let turned = vec3u(vec3i(round(normal * 1.5)) + 2);
    var word = mixed(bitcast<u32>(cell.x));
    word = mixed(word ^ bitcast<u32>(cell.y));
    word = mixed(word ^ bitcast<u32>(cell.z));
    word = mixed(word ^ (turned.x | turned.y << 3 | turned.z << 6 | u32(i32(log2(side)) + 16) << 9));
    return Key(word % PIECES, max(mixed(word ^ 0x5bd1e995u), 1u));
}

fn find(key: Key) -> i32 {
    for (var index = 0u; index < TRIES; index++) {
        let slot = (key.slot + index) % PIECES;
        if atomicLoad(&table.keys[slot]) == key.mark { return i32(slot); }
    }
    return -1;
}

@compute @workgroup_size(8, 8)
fn want(@builtin(global_invocation_id) id: vec3u) {
    var pixel = vec2i(id.xy);
    if ask.whole == 0 {
        let turn = ask.picture % 4;
        pixel = pixel * 2 + vec2i(i32(turn & 1), i32(turn >> 1));
    }
    if any(pixel >= vec2i(textureDimensions(depths))) { return; }
    let spot = spot_at(pixel);
    if spot.away > FAR * 0.9 || is_moving(spot.place) { return; }
    let side = side_for(spot.away);
    // Those that `show` joins, not only the one that has the place.
    let at = spot.place / side - 0.5;
    let first = vec3i(floor(at));
    for (var index = 0; index < 8; index++) {
        let cell = first + vec3i(index & 1, (index >> 1) & 1, index >> 2);
        let middle = (vec3f(cell) + 0.5) * side;
        let off = dot(spot.place - middle, spot.normal);
        // Only the cells that the surface crosses.
        if abs(off) > side * 0.5 * (abs(spot.normal.x) + abs(spot.normal.y) + abs(spot.normal.z)) { continue; }
        want_one(cell, middle + spot.normal * off, spot, side);
    }
}

fn want_one(cell: vec3i, place: vec3f, spot: Spot, side: f32) {
    let key = key_of(cell, side, spot.normal);
    // Its own place, or the first empty one, or that of the piece seen longest ago.
    var known = -1;
    var empty = -1;
    var oldest = -1;
    var least = ask.picture - 8;
    for (var back = 1u; back <= TRIES; back++) {
        let slot = (key.slot + TRIES - back) % PIECES;
        let mark = atomicLoad(&table.keys[slot]);
        let saw = atomicLoad(&table.saw[slot]);
        if mark == key.mark { known = i32(slot); }
        if mark == 0 { empty = i32(slot); }
        if mark != 0 && saw < least { least = saw; oldest = i32(slot); }
    }
    if known >= 0 {
        atomicStore(&table.saw[known], ask.picture);
        return;
    }
    let best = select(oldest, empty, empty >= 0);
    if best < 0 { atomicAdd(&table.lost, 1u); return; }
    // Of those that want the same place now, one gets it, and the others ask again in the next picture.
    if atomicMax(&table.saw[best], ask.picture) >= ask.picture { return; }
    atomicStore(&table.keys[best], key.mark);
    pieces[best].place = place;
    pieces[best].normal = pack4x8snorm(vec4f(spot.normal, 0));
    pieces[best].age = 0;
    pieces[best].side = side;
    // Four patterns of rays, so that any four pieces beside each other have them all.
    let odd = vec3u(cell & vec3i(1));
    pieces[best].seed = spot.place;
    pieces[best].pattern = odd.x ^ (odd.y * 2) ^ (odd.z * 3);
    table.stale[best] = 1;
    atomicAdd(&table.made, 1u);
}

// Says which pieces are computed in this picture.
@compute @workgroup_size(64)
fn choose(@builtin(global_invocation_id) id: vec3u) {
    let slot = id.x;
    let mark = atomicLoad(&table.keys[slot]);
    let saw = atomicLoad(&table.saw[slot]);
    // What moved close by, or is large from here, comes first, also for those not seen now.
    let place = pieces[slot].place;
    let normal = unpack4x8snorm(pieces[slot].normal).xyz;
    var stale = table.stale[slot];
    if mark != 0 && stale == 0 {
        for (var index = 0u; index < ask.boxes; index++) {
            let low = ask.moved[index * 2].xyz;
            let high = ask.moved[index * 2 + 1].xyz;
            // Behind the surface it does not matter.
            let top = dot(select(low, high, normal > vec3f(0)) - place, normal);
            let away = distance(place, clamp(place, low, high));
            let size = distance(low, high) / 2;
            stale |= u32(top > 0 && size > away * 0.35);
        }
        if stale != 0 { table.stale[slot] = 1; }
    }
    if mark != 0 && saw + 4 >= ask.picture {
        let order = atomicAdd(&table.seen, 1u);
        table.all[order] = slot;
        // The others take turns.
        let turns = max((table.before + ask.most - 1) / max(ask.most, 1u), 1u);
        if stale != 0 {
            let at = atomicAdd(&table.urgent, 1u);
            table.first[at] = slot;
        } else if slot % turns == ask.picture % turns && (pieces[slot].knows != ask.change || pieces[slot].since < 64 / max(ask.again, 1u)) {
            let at = atomicAdd(&table.later, 1u);
            table.second[at] = slot;
        }
    }
}

@compute @workgroup_size(1)
fn count_up() {
    table.before = atomicLoad(&table.seen);
    table.groups = vec3u(min(atomicLoad(&table.urgent) + atomicLoad(&table.later), ask.most), 1, 1);
    table.joined = vec3u(select(0u, (table.before + 63) / 64, table.groups.x > 0), 1, 1);
}

// The things near a piece, whose exact shape the first part of its rays meets.
const MOST_NEAR = 8;
var<workgroup> near_things: array<u32, MOST_NEAR>;
var<workgroup> near_count: i32;
var<workgroup> own: u32;
var<workgroup> beginning: vec3f;
var<workgroup> lights: array<vec3f, RAYS>;
// What the last bounce that the cells know added, and the one before.
var<workgroup> last_part: array<vec3f, RAYS>;
var<workgroup> part_before: array<vec3f, RAYS>;

// As in `world_gather.wgsl`: each bounce gives back the same part of the one before, so the last two say
// what all those that follow add.
fn with_all_bounces(sum: vec3f, last: vec3f, before: vec3f) -> vec3f {
    let back = clamp(last / max(before, vec3f(1e-6)), vec3f(0), vec3f(0.7));
    return max(sum + select(vec3f(0), last * back / (1 - back), ask.endless != 0), vec3f(0));
}
var<workgroup> is_bad: atomic<u32>;
var<workgroup> own_level: i32;
// Said before the rays, so that all of them leave together.
var<workgroup> is_out: u32;

fn remember(index: i32) {}

fn is_ready(level: i32) -> bool { return level >= 0 && (ask.unready >> u32(level) & 1) == 0; }

// A cell with a number that stays the same when its box moves.
fn lasting(index: i32) -> u32 {
    let level = index / CELLS_OF_LEVEL;
    let inside = index % CELLS_OF_LEVEL;
    let cell = vec3i(inside, inside / WORLD_CELLS.x, inside / (WORLD_CELLS.x * WORLD_CELLS.y)) % WORLD_CELLS;
    let whole = (cell + vec3i(round(levels[level].xyz / levels[level].w))) & (WORLD_CELLS - 1);
    return u32(level * CELLS_OF_LEVEL + whole.x + WORLD_CELLS.x * (whole.y + WORLD_CELLS.y * whole.z));
}

fn cell_now(kept: u32) -> i32 {
    let level = i32(kept) / CELLS_OF_LEVEL;
    let inside = i32(kept) % CELLS_OF_LEVEL;
    let whole = vec3i(inside, inside / WORLD_CELLS.x, inside / (WORLD_CELLS.x * WORLD_CELLS.y)) % WORLD_CELLS;
    let cell = (whole - vec3i(round(levels[level].xyz / levels[level].w))) & (WORLD_CELLS - 1);
    return cell_index(cell, level);
}

fn middle_of(index: i32) -> vec3f {
    let inside = index % CELLS_OF_LEVEL;
    let cell = vec3i(inside, inside / WORLD_CELLS.x, inside / (WORLD_CELLS.x * WORLD_CELLS.y)) % WORLD_CELLS;
    return cell_middle(cell, index / CELLS_OF_LEVEL);
}

// Metres in 11 bits, finer when near. The one before them says which side of the cell is seen.
fn pack_far(far: f32) -> u32 { return u32(clamp(log2(max(far, 0.01)) + 7, 0, 18) / 18 * 2047 + 0.5); }
fn unpack_far(word: u32) -> f32 { return exp2(f32(word & 2047) / 2047 * 18 - 7); }

// Evenly by the cosine, so that all count the same.
fn ray_of(index: i32, pattern: u32, normal: vec3f) -> vec3f {
    let wide = (f32(index) + (f32(pattern) + 0.5) / 4) / f32(RAYS);
    let turn = f32(index) * 2.3999632 + f32(pattern) * 1.5707963;
    let flat = vec2f(cos(turn), sin(turn)) * sqrt(wide);
    let sign = select(-1.0, 1.0, normal.z >= 0);
    let a = -1 / (sign + normal.z);
    let b = normal.x * normal.y * a;
    let x = vec3f(1 + sign * normal.x * normal.x * a, sign * b, -sign * normal.x);
    let y = vec3f(b, sign + normal.y * normal.y * a, -normal.y);
    return normalize(x * flat.x + y * flat.y + normal * sqrt(1 - wide));
}

fn find_near(place: vec3f, level: i32) {
    var found: array<u32, MOST_NEAR>;
    var count = 0;
    let middle = vec3i((place - levels[level].xyz) / levels[level].w);
    for (var index = 0; index < 125; index++) {
        // Eight are enough in almost every place.
        let cell = clamp(middle + vec3i(index % 5, index / 5 % 5, index / 25) - 2, vec3i(0), WORLD_CELLS - 1);
        let word = cells[cell_index(cell, level)];
        let thing = 65535 - (word & 65535);
        var is_new = cells_to_surface(word) < 2 && count < MOST_NEAR;
        for (var other = 0; other < MOST_NEAR; other++) {
            if other < count && found[other] == thing { is_new = false; }
        }
        if is_new {
            found[count] = thing;
            count += 1;
        }
    }
    near_count = count;
    for (var index = 0; index < MOST_NEAR; index++) { near_things[index] = found[index]; }
}

struct Near {
    away: f32,
    thing: u32,
}
fn nearest(place: vec3f) -> Near {
    var best = Near(1e9, 0);
    for (var index = 0; index < near_count; index++) {
        // The place of a thing that is gone.
        if all(things[near_things[index]].half == vec4f(0)) { continue; }
        let away = distance_to(near_things[index], place);
        if away < best.away { best = Near(away, near_things[index]); }
    }
    return best;
}

// The cell with the light of a thing at a place.
fn cell_of(place: vec3f, thing: u32, normal: vec3f, level: i32) -> i32 {
    let at = (place - levels[level].xyz) / levels[level].w - 0.5;
    let first = vec3i(floor(at));
    var best = -1;
    var least = 1e9;
    for (var index = 0; index < 8; index++) {
        let cell = first + vec3i(index & 1, (index >> 1) & 1, index >> 2);
        if any(cell < vec3i(0)) || any(cell >= WORLD_CELLS) { continue; }
        let word = cells[cell_index(cell, level)];
        if cells_to_surface(word) >= TOUCHES { continue; }
        let off = vec3f(cell) - at;
        let away = dot(off, off) + select(8.0, 0.0, 65535 - (word & 65535) == thing)
            + select(4.0, 0.0, abs(dot(normal, unpack4x8snorm(lit[cell_index(cell, level)].normal).xyz)) > 0.7);
        if away < least { least = away; best = cell_index(cell, level); }
    }
    return best;
}

const NOTHING = 1048575u;
const BACK = 2048u;
const CELLS_OF_SKY = NOTHING << 12;

// How far the nearest thing is that is not the surface under a place.
fn free_beside(place: vec3f, normal: vec3f) -> f32 {
    var best = 1.0;
    for (var index = 0; index < near_count; index++) {
        let away = distance_to(near_things[index], place);
        // That of the own surface grows as much as the step away from it.
        let raised = distance_to(near_things[index], place + normal * 0.01);
        if raised - away < 0.0095 { best = min(best, away); }
    }
    return max(best - 0.02, 0);
}

// A place a little away from everything near, as in a corner, where it would touch the other side.
fn freed(place: vec3f) -> vec3f {
    var at = place;
    for (var step = 0; step < 3; step++) {
        let near = nearest(at);
        if near.away > 0.008 || near.away < -0.05 { return at; }
        let slope = vec3f(
            distance_to(near.thing, at + vec3f(0.002, 0, 0)) - distance_to(near.thing, at - vec3f(0.002, 0, 0)),
            distance_to(near.thing, at + vec3f(0, 0.002, 0)) - distance_to(near.thing, at - vec3f(0, 0.002, 0)),
            distance_to(near.thing, at + vec3f(0, 0, 0.002)) - distance_to(near.thing, at - vec3f(0, 0, 0.002)),
        );
        at += slope / max(length(slope), 0.00001) * (0.01 - near.away);
    }
    return at;
}

// What a ray that met a thing at a place keeps: the side of the cell that looks as the thing does there.
fn met(place: vec3f, away: f32, thing: u32, level: i32, from_normal: vec3f, height: f32) -> u32 {
    let here = distance_to(thing, place);
    let slope = vec3f(
        distance_to(thing, place + vec3f(0.01, 0, 0)) - here,
        distance_to(thing, place + vec3f(0, 0.01, 0)) - here,
        distance_to(thing, place + vec3f(0, 0, 0.01)) - here,
    );
    let looks = slope / max(length(slope), 0.00001);
    // The cells in a corner have light of both sides of it, so it is read a little out of there, if the
    // thing goes on.
    let side = levels[level].w;
    let out = place + from_normal * max(side * 1.2 - height, 0);
    var cell = -1;
    if abs(distance_to(thing, out)) < side * 0.1 { cell = cell_of(out, thing, looks, level); }
    if cell >= 0 && 65535 - (cells[cell] & 65535) != thing { cell = -1; }
    if cell < 0 { cell = cell_of(place, thing, looks, level); }
    // Too thin for its cells: the light of the larger ones.
    if cell < 0 { cell = cell_of(place, thing, looks, min(level + 1, LEVELS - 1)); }
    if cell < 0 { return CELLS_OF_SKY; }
    let is_back = dot(slope, unpack4x8snorm(lit[cell].normal).xyz) < 0;
    return lasting(cell) << 12 | select(0u, BACK, is_back) | pack_far(away);
}

fn meet(toward: vec3f, normal: vec3f, level: i32) -> u32 {
    let side = levels[level].w;
    let reach = side * 2;
    var away = 0.0;
    var last = Near(1e9, 0);
    for (var step = 0; step < 24 && away < reach; step++) {
        let near = nearest(beginning + toward * away);
        last = near;
        if near.away < 0.003 { break; }
        away += max(near.away, 0.004);
    }
    // What is so near after so many steps is met too.
    if last.away < 0.003 || (away < reach && last.away < 0.05) {
        let word = met(beginning + toward * away, away, last.thing, level, normal, dot(toward, normal) * away);
        if word != CELLS_OF_SKY { return word; }
    }
    // The cells are coarse, so the rest begins above those of the own surface.
    let height = dot(toward, normal) * away;
    var start = beginning + toward * away;
    var up = max(side * 1.6 - height, 0);
    // Not through what is over it.
    for (var step = 0; step < 4 && up > 0; step++) {
        let free = min(up, max(nearest(start).away - 0.02, 0));
        start += normal * free;
        up -= free;
    }
    let hit = trace(start, toward, level, 10000);
    if hit.cell < 0 { return CELLS_OF_SKY | 2047; }
    let is_back = dot(unpack4x8snorm(lit[hit.cell].normal).xyz, toward) > 0;
    return lasting(hit.cell) << 12 | select(0u, BACK, is_back) | pack_far(away + hit.away);
}

@compute @workgroup_size(64)
fn refresh(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) index: u32) {
    if index == 0 {
        let urgent = atomicLoad(&table.urgent);
        // When there are too many, all get their turn.
        let place = group.x + select(0u, ask.picture * 7919u % max(urgent, 1u), urgent > ask.most);
        own = select(table.second[max(group.x, urgent) - urgent], table.first[place % max(urgent, 1u)], group.x < urgent);
        let level = level_with(pieces[own].place, 0);
        own_level = level;
        is_out = 0;
        if !is_ready(level) { is_out = 1; }
        else {
            let normal = unpack4x8snorm(pieces[own].normal).xyz;
            find_near(pieces[own].place, level);
            // From what the pixel saw towards the middle of the piece, until something is in the way,
            // because the middle may be in the wall beside it, or behind it.
            var start = pieces[own].seed + normal * 0.01;
            let way = pieces[own].place + normal * 0.01 - start;
            let whole = length(way);
            var gone = 0.0;
            for (var step = 0; step < 16 && gone < whole; step++) {
                // Its own surface is always as near as this.
                let ahead = nearest(start + way / whole * min(gone + 0.02, whole)).away;
                if ahead < 0.009 { break; }
                gone = min(gone + max(ahead, 0.02), whole);
                if ahead < 0.011 { gone = min(gone + free_beside(start + way / whole * gone, normal), whole); }
            }
            if whole > 0.0001 { start += way / whole * gone; }
            // The mesh may be a little under its own field, but what is deeper is in a thing that
            // is no longer there, or not yet.
            let away = nearest(start).away;
            beginning = freed(start + normal * clamp(0.01 - away, 0, 0.05));
            if nearest(beginning).away < -0.01 { is_out = 1; }
        }
    }
    if workgroupUniformLoad(&is_out) != 0 { return; }
    let slot = workgroupUniformLoad(&own);
    let ray = i32(index);
    let normal = normalize(unpack4x8snorm(pieces[slot].normal).xyz);
    let toward = ray_of(ray, pieces[slot].pattern, normal);
    let turns = max(64 / max(ask.again, 1u), 1u);
    var word = pieces[slot].rays[ray];
    var must = table.stale[slot] != 0 || pieces[slot].age == 0 || (index + pieces[slot].age) % turns == 0;
    var cell = -1;
    if !must && (word >> 12) != NOTHING {
        cell = cell_now(word >> 12);
        // Another place may have taken its number when the box moved.
        let far = unpack_far(word);
        let side = levels[cell / CELLS_OF_LEVEL].w;
        must = distance(middle_of(cell), beginning + toward * far) > side * 4.5 + far * 0.01
            || cells_to_surface(cells[cell]) >= TOUCHES;
    }
    if must {
        word = meet(toward, normal, own_level);
        pieces[slot].rays[ray] = word;
        atomicAdd(&table.traced, 1u);
        cell = -1;
        if (word >> 12) != NOTHING { cell = cell_now(word >> 12); }
    }
    if cell < 0 {
        last_part[ray] = vec3f(0);
        part_before[ray] = vec3f(0);
        lights[ray] = select(view.ambient.rgb, sky_from(toward, 0.2), view.ambient.w > 0);
    } else {
        if !is_ready(cell / CELLS_OF_LEVEL) { atomicStore(&is_bad, 1u); }
        let surface = lit[cell];
        let is_back = (word & BACK) != 0;
        lights[ray] = unpack_light(select(surface.front, surface.back, is_back));
        let again = unpack_light(select(surface.front_again, surface.back_again, is_back));
        last_part[ray] = lights[ray] - again;
        part_before[ray] = again - unpack_light(select(surface.front_once, surface.back_once, is_back));
    }
    workgroupBarrier();
    if index == 0 && atomicLoad(&is_bad) == 0 {
        var sum = vec3f(0);
        var near = 0.0;
        var turned = vec3f(0);
        var more = vec3f(0);
        var share = vec3f(0);
        for (var other = 0; other < RAYS; other++) {
            sum += lights[other];
            more += last_part[other];
            share += part_before[other];
            let toward = ray_of(other, pieces[slot].pattern, normal);
            let up = dot(toward, normal);
            turned += dot(lights[other], vec3f(0.2126, 0.7152, 0.0722)) * (toward - normal * up) / max(up, 0.3);
            near += 1 / max(unpack_far(pieces[slot].rays[other]), 0.02);
        }
        pieces[slot].light = pack_light(with_all_bounces(sum, more, share) / f32(RAYS));
        pieces[slot].near = f32(RAYS) / near;
        let bright = max(dot(sum, vec3f(0.2126, 0.7152, 0.0722)), 0.000001);
        pieces[slot].turned = pack4x8snorm(vec4f(clamp(turned / bright / 2, vec3f(-1), vec3f(1)), 0));
        pieces[slot].age += 1;
        pieces[slot].since = select(1, pieces[slot].since + 1, pieces[slot].knows == ask.change);
        // All its rays are new.
        if table.stale[slot] != 0 { pieces[slot].since = 64; }
        pieces[slot].knows = ask.change;
        table.stale[slot] = 0;
        atomicAdd(&table.done, 1u);
    }
}

// Joins each piece with those around it on its plane. The farther things are, the more the light of
// two places beside each other is the same, as in the irradiance cache of Ward.
@compute @workgroup_size(64)
fn smooth_out(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= atomicLoad(&table.seen) { return; }
    let slot = table.all[id.x];
    let own = pieces[slot];
    let normal = normalize(unpack4x8snorm(own.normal).xyz);
    let size = abs(normal);
    var u = vec3f(1, 0, 0);
    var v = vec3f(0, 1, 0);
    if size.x >= size.y && size.x >= size.z { u = vec3f(0, 0, 1); }
    else if size.y >= size.z { v = vec3f(0, 0, 1); }
    // Along its plane.
    let axis = cross(u, v);
    u -= axis * dot(u, normal) / dot(axis, normal);
    v -= axis * dot(v, normal) / dot(axis, normal);
    var sum = vec4f(unpack_light(own.light), 1);
    for (var index = 0; index < 25; index++) {
        let x = f32(index % 5 - 2);
        let y = f32(index / 5 - 2);
        let place = own.place + (u * x + v * y) * own.side;
        let other = find(key_of(vec3i(floor(place / own.side)), own.side, normal));
        if other >= 0 && index != 12 {
            let away = distance(pieces[other].place, own.place);
            let near = min(pieces[other].near, own.near);
            let off = abs(dot(pieces[other].place - own.place, normal));
            let weight = saturate(1.2 - away / (near * 0.5)) * f32(pieces[other].age > 0) * saturate(1 - 2 * off / own.side);
            sum += vec4f(unpack_light(pieces[other].light), 1) * weight;
        }
    }
    pieces[slot].shown = pack_light(sum.rgb / sum.a);
}

fn write_normal(pixel: vec2i, normal: vec3f) {
    textureStore(written, pixel + vec2i(i32(textureDimensions(depths).x), 0), vec4f(normal, 0));
}

// The light at each pixel, from the pieces around it, and how far it is.
@compute @workgroup_size(8, 8)
fn show(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    if any(pixel >= vec2i(textureDimensions(depths))) { return; }
    let spot = spot_at(pixel);
    if spot.away > FAR * 0.9 { textureStore(written, pixel, vec4f(0, 0, 0, FAR)); return; }
    write_normal(pixel, spot.normal);
    let side = side_for(spot.away);
    let at = spot.place / side - 0.5;
    let first = floor(at);
    let part = at - first;
    var sum = vec4f(0);
    for (var index = 0; index < 8; index++) {
        let corner = vec3i(index & 1, (index >> 1) & 1, index >> 2);
        let sides = mix(1 - part, part, vec3f(corner));
        let weight = sides.x * sides.y * sides.z;
        if weight < 0.0005 { continue; }
        let slot = find(key_of(vec3i(first) + corner, side, spot.normal));
        if slot < 0 { continue; }
        if pieces[slot].age == 0 { continue; }
        // Not the other side of a thin step.
        let off = abs(dot(pieces[slot].place - spot.place, spot.normal)) / side;
        let lean = dot(unpack4x8snorm(pieces[slot].turned).xyz * 2, spot.normal - unpack4x8snorm(pieces[slot].normal).xyz);
        let light = unpack_light(pieces[slot].shown) * clamp(1 + lean, 0.3, 3.0);
        sum += vec4f(light, 1) * weight * max(1 - off * 1.5, 0.01);
    }
    var light = sum.rgb / max(sum.a, 0.0001);
    // What has no memory yet has the light of the probes.
    let known = saturate(sum.a * 20);
    // The others get it from the probes.
    textureStore(written, pixel, vec4f(light, select(-1000.0, spot.away, known >= 1 && !is_moving(spot.place))));
}

// To compare: every pixel sends 1024 rays through the same cells, with nothing kept.
@compute @workgroup_size(64)
fn exact(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) index: u32) {
    let pixel = vec2i(group.xy);
    let spot = spot_at(pixel);
    if spot.away > FAR * 0.9 { if index == 0 { textureStore(written, pixel, vec4f(0, 0, 0, FAR)); } return; }
    let level = level_with(spot.place, 0);
    if index == 0 {
        write_normal(pixel, spot.normal);
        if level >= 0 { find_near(spot.place, level); }
        let start = spot.place + spot.normal * 0.01;
        beginning = freed(start + spot.normal * clamp(0.01 - nearest(start).away, 0, 0.25));
    }
    workgroupBarrier();
    if level < 0 { if index == 0 { textureStore(written, pixel, vec4f(light_around(spot.place, spot.normal), spot.away)); } return; }
    var sum = vec3f(0);
    var more_sum = vec3f(0);
    var share = vec3f(0);
    for (var more = 0; more < 16; more++) {
        let wide = (f32(more * 64 + i32(index)) + 0.5) / 1024;
        let turn = f32(more * 64 + i32(index)) * 2.3999632;
        let flat = vec2f(cos(turn), sin(turn)) * sqrt(wide);
        let normal = spot.normal;
        let sign = select(-1.0, 1.0, normal.z >= 0);
        let a = -1 / (sign + normal.z);
        let b = normal.x * normal.y * a;
        let x = vec3f(1 + sign * normal.x * normal.x * a, sign * b, -sign * normal.x);
        let y = vec3f(b, sign + normal.y * normal.y * a, -normal.y);
        let toward = normalize(x * flat.x + y * flat.y + normal * sqrt(1 - wide));
        let word = meet(toward, normal, level);
        if (word >> 12) == NOTHING { sum += select(view.ambient.rgb, sky_from(toward, 0.2), view.ambient.w > 0); continue; }
        let cell = cell_now(word >> 12);
        let surface = lit[cell];
        let is_back = (word & BACK) != 0;
        let all_light = unpack_light(select(surface.front, surface.back, is_back));
        sum += all_light;
        let again = unpack_light(select(surface.front_again, surface.back_again, is_back));
        more_sum += all_light - again;
        share += again - unpack_light(select(surface.front_once, surface.back_once, is_back));
    }
    lights[index] = sum / 16;
    last_part[index] = more_sum / 16;
    part_before[index] = share / 16;
    workgroupBarrier();
    if index == 0 {
        var all = vec3f(0);
        var once_more = vec3f(0);
        var part = vec3f(0);
        for (var other = 0; other < RAYS; other++) { all += lights[other]; once_more += last_part[other]; part += part_before[other]; }
        textureStore(written, pixel, vec4f(with_all_bounces(all, once_more, part) / f32(RAYS), spot.away));
    }
}

// The light of the probes, at half the pixels, with nothing kept.
@compute @workgroup_size(8, 8)
fn halve(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    if any(pixel >= vec2i(textureDimensions(depths))) { return; }
    let spot = spot_at(pixel);
    if spot.away > FAR * 0.9 { textureStore(written, pixel, vec4f(0, 0, 0, FAR)); return; }
    write_normal(pixel, spot.normal);
    textureStore(written, pixel, vec4f(light_around(spot.place, spot.normal), spot.away));
}
