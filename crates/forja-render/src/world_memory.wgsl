// What the light remembers of its causes: which blocks of cells each probe and each group of cells
// read, and which cells the rays of each probe met. Put after `trace.wgsl`. As in `memory.rs`.
@group(1) @binding(6) var<storage, read_write> memory: array<atomic<u32>>;
// One bit for each block of 8 x 8 x 8 cells of the five boxes.
const MASK = 40;
const M_CHANGED = 0;
const M_STAMP = 120;
const M_BOXES = 121;
const M_CLOSE = 122;
const M_LAMPS = 123;
const M_LAMP = 128;
const M_STATS = 192;
// Whether each box must be done whole.
const M_WHOLE = 184;
// Whether the sun or the sky changed, which moves no ray.
const M_SKY = 189;
// What moved, as boxes, for the rays that begin in each of the five boxes.
const M_BOX = 256;
const MOST_BOXES = 128;
const M_GROUP = 3118336;
// The light of each probe after two bounces, the cells whose light changed with one, and which probes
// changed with two.
const M_AGAIN = 3118976;
const M_BIT_AGAIN = 3774336;
const M_PROBE_AGAIN = 3794816;
// One bit for each cell whose light changed: straight from the lamps, and with what bounced.
const M_BIT_ONCE = 5376;
const M_BIT = 25856;
const M_CELLS_PATH = 46336;
const M_PROBE_NEW = 455936;
const M_CELLS_NEW = 466176;
const M_PLACE = 476416;
const M_SEEN_NEW = 486656;
const M_RAYS = 496896;
const M_ONCE = 1807616;

var<workgroup> path: array<atomic<u32>, MASK>;
var<private> last_block: i32 = -1;

fn block_of(index: i32) -> i32 {
    let cell = vec3i(index % CELLS_OF_LEVEL) / vec3i(8, 512, 16384) & vec3i(7, 3, 7);
    return (index / CELLS_OF_LEVEL) * 256 + (cell.x | cell.y << 3 | cell.z << 5);
}

fn remember(index: i32) {
    let block = block_of(index);
    if block == last_block { return; }
    last_block = block;
    atomicOr(&path[block / 32], 1u << u32(block % 32));
}

fn recall(at: i32) -> u32 { return atomicLoad(&memory[at]); }

fn meets(mask: i32, changed: i32) -> bool {
    for (var word = 0; word < MASK; word++) {
        let now = recall(changed + word);
        if now != 0 && (now & recall(mask + word)) != 0 { return true; }
    }
    return false;
}

fn mark(mask: i32, index: i32) {
    atomicOr(&memory[mask + index / 32], 1u << u32(index % 32));
}

fn count(what: i32) { atomicAdd(&memory[M_STATS + what], 1u); }

fn place_in(probe: vec3i, level: i32) -> i32 {
    return probe.x + PROBES.x * (probe.y + PROBES.y * (probe.z + PROBES.z * level));
}

// Whether two packed lights are as good as the same.
fn is_close(now: u32, before: u32) -> bool {
    if now == before { return true; }
    let close = bitcast<f32>(recall(M_CLOSE));
    let old = unpack_light(before);
    let step = abs(unpack_light(now) - old);
    return max(step.r, max(step.g, step.b)) <= close * (max(old.r, max(old.g, old.b)) + 0.01);
}

fn is_marked(mask: i32, index: i32) -> bool {
    return (recall(mask + index / 32) >> u32(index % 32) & 1) != 0;
}

fn number(at: i32) -> f32 { return bitcast<f32>(recall(at)); }

// Whether a ray crosses one of the boxes in the memory.
fn enters(at: i32, start: vec3f, turned: vec3f, reach: f32) -> bool {
    let low = (vec3f(number(at), number(at + 1), number(at + 2)) - start) * turned;
    let high = (vec3f(number(at + 4), number(at + 5), number(at + 6)) - start) * turned;
    let into = min(low, high);
    let out = max(low, high);
    return max(max(into.x, into.y), max(into.z, 0)) <= min(min(out.x, out.y), min(out.z, reach));
}

// Whether something that moved is, or was, on the way of a ray from a place in a box. Each group has
// the box around 8 of them.
fn is_crossed(start: vec3f, toward: vec3f, reach: f32, level: i32) -> bool {
    let turned = 1 / select(toward, vec3f(1e-6), abs(toward) < vec3f(1e-6));
    let count = i32(recall(M_BOXES));
    for (var first = 0; first < count; first += 8) {
        if !enters(M_GROUP + level * MOST_BOXES + first, start, turned, reach) { continue; }
        for (var index = first; index < min(first + 8, count); index++) {
            if enters(M_BOX + (level * MOST_BOXES + index) * 8, start, turned, reach) { return true; }
        }
    }
    return false;
}
