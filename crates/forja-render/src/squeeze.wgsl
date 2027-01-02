// Compresses a texture in blocks of 4 x 4 pixels of 16 bytes each. What each kind of graphics card reads
// is in `squeeze_computer.wgsl` and `squeeze_phone.wgsl`: one of them goes after this one.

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

// Two ends of a line of colours that passes near all those of the block.
struct Ends {
    a: vec4f,
    b: vec4f,
    is_opaque: bool,
}

// How far a colour is from the first end to the second, in steps.
fn step_near(color: vec4f, ends: Ends) -> u32 {
    let way = ends.b - ends.a;
    let size = dot(way, way);
    if size == 0 { return 0; }
    let last = f32(last_step(ends.is_opaque));
    return u32(clamp(round(dot(color - ends.a, way) / size * last), 0, last));
}

fn turned(ends: Ends) -> Ends {
    return Ends(ends.b, ends.a, ends.is_opaque);
}

fn fit_colors() -> Ends {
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

    var best: Ends;
    var least = 1e9;
    for (var fit = 0; fit < FITS; fit++) {
        let ends = Ends(end_near(a, is_opaque), end_near(b, is_opaque), is_opaque);
        var wrong = 0.0;
        // What the least squares need: the shares of both ends, and the colours by them.
        var shares = vec3f(0);
        var by_a = vec4f(0);
        var by_b = vec4f(0);
        for (var index = 0; index < 16; index++) {
            let color = block[index];
            let share = share_of(step_near(color, ends), is_opaque) / 64;
            let away = mix(ends.a, ends.b, share) - color;
            wrong += dot(away, away);
            shares += vec3f((1 - share) * (1 - share), share * share, share * (1 - share));
            by_a += color * (1 - share);
            by_b += color * share;
        }
        if wrong < least { least = wrong; best = ends; }
        let scale = shares.x * shares.y - shares.z * shares.z;
        if wrong == 0 || abs(scale) < 0.0001 { break; }
        a = clamp((by_a * shares.y - by_b * shares.z) / scale, vec4f(0), vec4f(255));
        b = clamp((by_b * shares.x - by_a * shares.z) / scale, vec4f(0), vec4f(255));
    }
    return best;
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
    squeeze_relief();
    store(at.xy, size.x);
}
