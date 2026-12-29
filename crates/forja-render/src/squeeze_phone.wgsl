// What the graphics card of a phone reads: ASTC for colours and materials, always with one line of colours
// and a step for each pixel, and EAC, a part of ETC2, for relief.

// Without transparency there are fewer numbers to keep, so there is room for finer steps.
fn last_step(is_opaque: bool) -> u32 {
    return select(7u, 15u, is_opaque);
}

// How much of the second end each step between them has, of 64 parts.
fn share_of(step: u32, is_opaque: bool) -> f32 {
    let share = select(step * 9, step * 4 + step / 4, is_opaque);
    return f32(select(share, share + 1, share > 32));
}

// The nearest that ASTC keeps in this room: 192 of the 256 numbers. Up to 127 those that leave 3 when
// divided by 4 are missing, and the rest are like them, counted from 255.
fn end_near(color: vec4f, is_opaque: bool) -> vec4f {
    let is_high = color >= vec4f(127.5);
    let from_side = select(color, 255 - color, is_high);
    let near = min(round(from_side), vec4f(127));
    let is_missing = near % 4 == vec4f(3);
    let is_next_closer = (from_side > near) & (near < vec4f(127));
    let kept = near + select(vec4f(0), select(vec4f(-1), vec4f(1), is_next_closer), is_missing);
    return select(kept, 255 - kept, is_high);
}

// Five numbers from 0 to 2 in eight bits, in the way that ASTC orders them.
fn pack_threes(t: array<u32, 5>) -> u32 {
    var first: u32;
    if t[2] < 2 {
        first = (t[2] << 4) | (t[1] << 2) | t[0];
    } else if t[1] == 2 {
        first = 12 | t[0];
    } else {
        first = (t[1] << 4) | (t[0] << 2) | 3;
    }
    if t[4] < 2 { return (t[4] << 7) | (t[3] << 5) | first; }
    if t[3] < 2 { return (t[3] << 7) | (3 << 5) | first; }
    return ((first >> 2) << 5) | (7 << 2) | (first & 3);
}

// Each end is a number from 0 to 2 and six bits. Those of five numbers go between their bits.
fn write_ends(ends: array<u32, 8>, count: u32) {
    // Where the eight bits of five numbers are cut.
    const CUTS = array(0u, 2, 4, 5, 7, 8);
    for (var start = 0u; start < count; start += 5) {
        let here = min(count - start, 5);
        var threes: array<u32, 5>;
        var bits: array<u32, 5>;
        for (var index = 0u; index < here; index++) {
            let value = ends[start + index];
            let is_high = value > 127;
            let from_side = select(value, 255 - value, is_high);
            threes[index] = from_side % 4;
            bits[index] = from_side / 4 * 2 + u32(is_high);
        }
        let packed = pack_threes(threes);
        for (var index = 0u; index < here; index++) {
            write(bits[index], 6);
            let size = CUTS[index + 1] - CUTS[index];
            write(extractBits(packed, CUTS[index], size), size);
        }
    }
}

fn squeeze_colors() {
    var ends = fit_colors();
    // The other way round it would mean other colours.
    if dot(ends.a.rgb, vec3f(1)) > dot(ends.b.rgb, vec3f(1)) { ends = turned(ends); }
    let a = vec4u(ends.a);
    let b = vec4u(ends.b);
    // A step for each pixel, of 16 or of 8, and then one line, of colours without or with transparency.
    write(select(0x53u, 0x242u, ends.is_opaque), 11);
    write(0, 2);
    write(select(12u, 8u, ends.is_opaque), 4);
    write_ends(array(a.r, b.r, a.g, b.g, a.b, b.b, a.a, b.a), select(8u, 6u, ends.is_opaque));
    // The steps go from the last bit of the block to the first.
    let size = select(3u, 4u, ends.is_opaque);
    for (var index = 0u; index < 16; index++) {
        written_bits = 128 - (index + 1) * size;
        write(reverseBits(step_near(block[index], ends)) >> (32 - size), size);
    }
}

// Some of the 16 tables of EAC, one for each length, and their last four steps. The first four go the
// other way, one more.
const TABLES = array(0u, 2u, 4u, 7u, 9u, 15u);
const STEPS = array(vec4f(2, 5, 8, 14), vec4f(1, 4, 7, 12), vec4f(2, 5, 7, 11), vec4f(2, 4, 7, 10), vec4f(1, 4, 7, 9), vec4f(2, 4, 6, 8));

struct Channel {
    // From 0 to 255.
    middle: f32,
    // How much a step is, from 0 to 2047, and how it is written.
    size: f32,
    times: u32,
    table: u32,
}

// The nearest of the 8 steps.
fn nearest_step(channel: Channel, number: f32) -> u32 {
    // Both halves of a table are alike when they are seen from half a step below its middle.
    let from_middle = (number - channel.middle * 8 - 4) / channel.size + 0.5;
    let away = abs(from_middle) - 0.5;
    let steps = STEPS[channel.table];
    let passed = vec3f(away) > (steps.xyz + steps.yzw) / 2;
    let step = dot(select(vec3u(0), vec3u(1), passed), vec3u(1));
    return step + select(0u, 4u, from_middle > 0);
}

fn squeeze_channel(which: u32) {
    var numbers: array<f32, 16>;
    var low = 2047.0;
    var high = 0.0;
    for (var index = 0u; index < 16; index++) {
        // In columns, unlike the rest.
        let number = block[index % 4 * 4 + index / 4][which] / 255 * 2047;
        numbers[index] = number;
        low = min(low, number);
        high = max(high, number);
    }
    // The table whose ends come nearest to those of the block. Trying the steps of each pixel in all 16
    // is 2 dB nearer, but takes several times as long.
    var best: Channel;
    var least = 1e9;
    for (var table = 0u; table < 6; table++) {
        let steps = STEPS[table].w * 2 + 1;
        let times = clamp(round((high - low) / steps / 8), 0, 15);
        let size = max(times * 8, 1);
        let wrong = abs(high - low - steps * size);
        if wrong < least {
            least = wrong;
            let middle = clamp(round(((low + high + size) / 2 - 4) / 8), 0, 255);
            best = Channel(middle, size, u32(times), table);
        }
    }
    // From the first bit to the last of each byte, so all is written backwards and then turned.
    write(reverseBits(u32(best.middle)) >> 24, 8);
    write(reverseBits(best.times) >> 28, 4);
    write(reverseBits(TABLES[best.table]) >> 28, 4);
    for (var index = 0; index < 16; index++) {
        write(reverseBits(nearest_step(best, numbers[index])) >> 29, 3);
    }
}

fn squeeze_relief() {
    squeeze_channel(0);
    squeeze_channel(1);
    // The first bit of a byte is its highest.
    for (var index = 0; index < 4; index++) {
        written[index] = reverse_in_bytes(written[index]);
    }
}

fn reverse_in_bytes(value: u32) -> u32 {
    let turned = reverseBits(value);
    return (turned >> 24) | ((turned >> 8) & 0xff00) | ((turned << 8) & 0xff0000) | (turned << 24);
}
