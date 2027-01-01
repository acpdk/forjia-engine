// Spreads each point of a pool as a soft spot.

struct Substance {
    // Its colour, and the metres of it through which things are seen.
    color: vec4f,
    // Grain, shine, light and foam.
    look: vec4f,
    friction: vec4f,
}
struct Pool {
    // The middle of its box, and the metres of a cell.
    place: vec4f,
    // Cells to the right and up, and the seconds of the game.
    size: vec4f,
    substances: array<Substance, 32>,
}
@group(0) @binding(0) var<uniform> pool: Pool;

// Cells from the middle of a spot to its edge.
const REACH = 1.0;
// With the points of a full cell, all the spots at a place add 1.
const SHARE = 1 / 4.18879;

struct Spot {
    @builtin(position) clip: vec4f,
    @location(0) away: vec2f,
    @location(1) @interpolate(flat) kind: u32,
    @location(2) @interpolate(flat) speed: f32,
    @location(3) @interpolate(flat) mark: f32,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, @location(0) point: vec4f, @location(1) mark: f32) -> Spot {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2 - 1;
    let at = (point.xy / pool.place.w + corner * REACH) / pool.size.xy;
    return Spot(vec4f(at * 2 - 1, 0, 1), corner, u32(point.z), point.w, mark);
}

struct Sums {
    // The colour, and how thick the matter is.
    @location(0) color: vec4f,
    // How clear it is, its foam, the light that it gives and a number of each point.
    @location(1) extra: vec4f,
}

@fragment
fn spot(in: Spot) -> Sums {
    let near = 1 - dot(in.away, in.away);
    if near <= 0 { discard; }
    let weight = near * near * SHARE;
    let it = pool.substances[in.kind];
    let foam = it.look.w * smoothstep(2.0, 7.0, in.speed);
    let clear = it.color.a / (it.color.a + 0.3);
    return Sums(vec4f(it.color.rgb, 1) * weight, vec4f(clear, foam, it.look.z, in.mark) * weight);
}

struct Nearest {
    // From the nearest point, in cells; its number and its substance.
    @location(0) it: vec4f,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn nearest(in: Spot) -> Nearest {
    let away = length(in.away);
    if away >= 1 { discard; }
    return Nearest(vec4f(in.away * REACH, in.mark, f32(in.kind)), away);
}
