// Compresses a texture in blocks of 4 x 4 pixels of 16 bytes each, that every graphics card of a
// computer reads: BC7 for colours and materials, always in its mode 6, and BC5 for relief.

@group(0) @binding(0) var pixels: texture_2d<f32>;
// Four numbers for each block, in rows that take a multiple of `ROW` blocks.
@group(0) @binding(1) var<storage, read_write> blocks: array<u32>;

// As the graphics card wants to copy them: 256 bytes.
const ROW = 16u;
// How many times the two ends of the colours of a block are fitted again.
const FITS = 3;

var<private> block: array<vec4f, 16>;
var<private> written: array<u32, 4>;
var<private> written_bits: u32;

fn write(value: u32, bits: u32) {
    let at = written_bits / 32;
    let shift = written_bits % 32;
    written[at] |= value << shift;
    if shift + bits > 32 { written[at + 1] |= value >> (32 - shift); }
    written_bits += bits;
}

fn read_block(corner: vec2u) {
    let last = textureDimensions(pixels) - 1;
    for (var index = 0u; index < 16; index++) {
        let at = min(corner * 4 + vec2u(index % 4, index / 4), last);
        block[index] = round(textureLoad(pixels, at, 0) * 255);
    }
}

fn store(at: vec2u, width: u32) {
    let start = (at.y * ((width + ROW - 1) / ROW * ROW) + at.x) * 4;
    for (var index = 0u; index < 4; index++) { blocks[start + index] = written[index]; }
}

// The direction in which the colours of the block change the most; 0 when they are all the same.
fn main_direction(mean: vec4f) -> vec4f {
    var spread = mat4x4f();
    for (var index = 0; index < 16; index++) {
        let away = block[index] - mean;
        spread += mat4x4f(away * away.x, away * away.y, away * away.z, away * away.w);
    }
    var way = spread[0];
    for (var column = 1; column < 4; column++) {
        if dot(spread[column], spread[column]) > dot(way, way) { way = spread[column]; }
    }
    for (var turn = 0; turn < 6; turn++) {
        let longest = max(max(abs(way.x), abs(way.y)), max(abs(way.z), abs(way.w)));
        if longest < 0.001 { return vec4f(0); }
        way = spread * (way / longest);
    }
    let size = length(way);
    if size < 0.001 { return vec4f(0); }
    return way / size;
}

// An end of the colours as mode 6 keeps it: seven bits of each channel, and one that all share.
struct End {
    high: vec4u,
    shared_bit: u32,
}

fn value_of(end: End) -> vec4f {
    return vec4f(end.high * 2 + end.shared_bit);
}

fn end_near(color: vec4f, is_opaque: bool) -> End {
    var best: End;
    var least = 1e9;
    // Only a 1 keeps what is opaque so.
    for (var bit = select(0u, 1u, is_opaque); bit < 2; bit++) {
        let high = vec4u(clamp(round((color - f32(bit)) / 2), vec4f(0), vec4f(127)));
        let end = End(high, bit);
        let away = value_of(end) - color;
        if dot(away, away) < least { least = dot(away, away); best = end; }
    }
    return best;
}

// How much of the second end each step between them has, of 64 parts.
fn share_of(step: u32) -> f32 {
    return floor((f32(step) * 64 + 7) / 15);
}

fn step_near(color: vec4f, a: vec4f, b: vec4f) -> u32 {
    let way = b - a;
    let size = dot(way, way);
    if size == 0 { return 0; }
    return u32(clamp(round(dot(color - a, way) / size * 15), 0, 15));
}

fn squeeze_colors() {
    var mean = vec4f(0);
    var is_opaque = true;
    for (var index = 0; index < 16; index++) {
        mean += block[index] / 16;
        is_opaque = is_opaque && block[index].a == 255;
    }
    let way = main_direction(mean);
    var low = 0.0;
    var high = 0.0;
    for (var index = 0; index < 16; index++) {
        let along = dot(block[index] - mean, way);
        low = min(low, along);
        high = max(high, along);
    }
    var a = clamp(mean + way * low, vec4f(0), vec4f(255));
    var b = clamp(mean + way * high, vec4f(0), vec4f(255));

    var best_a: End;
    var best_b: End;
    var least = 1e9;
    for (var fit = 0; fit < FITS; fit++) {
        let end_a = end_near(a, is_opaque);
        let end_b = end_near(b, is_opaque);
        let from_a = value_of(end_a);
        let from_b = value_of(end_b);
        var wrong = 0.0;
        // What the least squares need: the shares of both ends, and the colours by them.
        var shares = vec3f(0);
        var by_a = vec4f(0);
        var by_b = vec4f(0);
        for (var index = 0; index < 16; index++) {
            let color = block[index];
            let share = share_of(step_near(color, from_a, from_b)) / 64;
            let away = mix(from_a, from_b, share) - color;
            wrong += dot(away, away);
            shares += vec3f((1 - share) * (1 - share), share * share, share * (1 - share));
            by_a += color * (1 - share);
            by_b += color * share;
        }
        if wrong < least { least = wrong; best_a = end_a; best_b = end_b; }
        let scale = shares.x * shares.y - shares.z * shares.z;
        if wrong == 0 || abs(scale) < 0.0001 { break; }
        a = clamp((by_a * shares.y - by_b * shares.z) / scale, vec4f(0), vec4f(255));
        b = clamp((by_b * shares.x - by_a * shares.z) / scale, vec4f(0), vec4f(255));
    }

    // The first pixel has a bit less, so it has to be nearer to the first end.
    if step_near(block[0], value_of(best_a), value_of(best_b)) > 7 {
        let other = best_a;
        best_a = best_b;
        best_b = other;
    }
    write(64, 7);
    for (var channel = 0; channel < 4; channel++) {
        write(best_a.high[channel], 7);
        write(best_b.high[channel], 7);
    }
    write(best_a.shared_bit, 1);
    write(best_b.shared_bit, 1);
    for (var index = 0; index < 16; index++) {
        let step = step_near(block[index], value_of(best_a), value_of(best_b));
        write(select(step, min(step, 7), index == 0), select(4u, 3u, index == 0));
    }
}

// The third number of a relief is not kept, because its length is always 1. The average of several is
// shorter, so without this what is far would look flat.
fn stretch_relief() {
    for (var index = 0; index < 16; index++) {
        let way = max(block[index].xyz / 255 * 2 - 1, vec3f(-1, -1, 0));
        let size = max(length(way), 0.001);
        block[index] = vec4f((way / size + 1) / 2 * 255, 255);
    }
}

// One channel of a relief: its highest and lowest number and six between them.
fn squeeze_channel(channel: u32) {
    var low = 255.0;
    var high = 0.0;
    for (var index = 0; index < 16; index++) {
        low = min(low, block[index][channel]);
        high = max(high, block[index][channel]);
    }
    high = round(high);
    low = round(low);
    write(u32(high), 8);
    write(u32(low), 8);
    for (var index = 0; index < 16; index++) {
        let part = clamp((high - block[index][channel]) / max(high - low, 1), 0, 1);
        let step = u32(round(part * 7));
        // The ends are 0 and 1, and the rest go from the highest to the lowest.
        write(select(select(step + 1, 1, step == 7), 0, step == 0), 3);
    }
}

@compute @workgroup_size(8, 8)
fn colors(@builtin(global_invocation_id) at: vec3u) {
    let size = (textureDimensions(pixels) + 3) / 4;
    if any(at.xy >= size) { return; }
    read_block(at.xy);
    squeeze_colors();
    store(at.xy, size.x);
}

@compute @workgroup_size(8, 8)
fn relief(@builtin(global_invocation_id) at: vec3u) {
    let size = (textureDimensions(pixels) + 3) / 4;
    if any(at.xy >= size) { return; }
    read_block(at.xy);
    stretch_relief();
    squeeze_channel(0);
    squeeze_channel(1);
    store(at.xy, size.x);
}
