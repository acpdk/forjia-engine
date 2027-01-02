// What every graphics card of a computer reads: BC7 for colours and materials, always in its mode 6, and
// BC5 for relief.

fn last_step(is_opaque: bool) -> u32 {
    return 15;
}

// How much of the second end each step between them has, of 64 parts.
fn share_of(step: u32, is_opaque: bool) -> f32 {
    return floor((f32(step) * 64 + 7) / 15);
}

// The nearest that mode 6 keeps: seven bits of each channel, and a last one that all share.
fn end_near(color: vec4f, is_opaque: bool) -> vec4f {
    var best: vec4f;
    var least = 1e9;
    // Only a 1 keeps what is opaque so.
    for (var bit = select(0.0, 1.0, is_opaque); bit < 2; bit += 1) {
        let end = clamp(round((color - bit) / 2), vec4f(0), vec4f(127)) * 2 + bit;
        let away = end - color;
        if dot(away, away) < least { least = dot(away, away); best = end; }
    }
    return best;
}

fn squeeze_colors() {
    var ends = fit_colors();
    // The first pixel has a bit less, so it has to be nearer to the first end.
    if step_near(block[0], ends) > 7 { ends = turned(ends); }
    let a = vec4u(ends.a);
    let b = vec4u(ends.b);
    write(64, 7);
    for (var channel = 0; channel < 4; channel++) {
        write(a[channel] / 2, 7);
        write(b[channel] / 2, 7);
    }
    write(a.x % 2, 1);
    write(b.x % 2, 1);
    for (var index = 0; index < 16; index++) {
        let step = step_near(block[index], ends);
        write(select(step, min(step, 7), index == 0), select(4u, 3u, index == 0));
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

fn squeeze_relief() {
    squeeze_channel(0);
    squeeze_channel(1);
}
