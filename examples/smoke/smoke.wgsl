// Smoke that fills a room. The rules say in the grid how full each cell is, from 0 to 1, and noise gives
// it the shape of clouds.

// How full a place has to be to hide something, and to hide as much as it can.
const EDGE = vec2f(0.2, 0.8);
// Metres after which the noise repeats: that of the large lumps, and that of the small ones.
const LARGE = 5.3;
const SMALL = 1.3;
// How much of the edge the noise eats.
const EATEN = 1.1;
// Light that reaches the deepest places between the lumps.
const BETWEEN = 0.62;
// Metres that the lumps climb in a second.
const CLIMB = 0.12;

fn inside(at: At, plain: Inside) -> Inside {
    var out = plain;
    let amount = amount_at(at.own / at.size + 0.5) * at.numbers.strength;
    if amount <= 0.02 { return out; }
    // `visibility` is the metres after which nearly nothing is seen through it.
    let most = 3 / at.numbers.visibility;
    if for_light() {
        // A little where the noise may still show some, so that it has light.
        out.thick = max(smoothstep(EDGE.x, EDGE.y, amount), amount * 0.02) * most;
        return out;
    }
    let moved = at.world - vec3f(0.4, 1, 0.2) * CLIMB * at.seconds;
    let lumps = lumps_at(moved / LARGE) * 0.65 + lumps_at(moved.zxy / SMALL + 0.37) * 0.35;
    // The noise never puts smoke where the rules have none.
    out.thick = smoothstep(EDGE.x, EDGE.y, amount + (lumps - 0.5) * EATEN) * smoothstep(0.02, 0.25, amount) * most;
    out.open = mix(BETWEEN, 1.0, smoothstep(0.25, 0.75, lumps));
    return out;
}

// How full a place is, from 0 to 1 along each side of the box. Smoke does not show on the other side of a wall:
// where a cell has one beside it, all that half is as its middle.
fn amount_at(place: vec3f) -> f32 {
    let at = place * grid_size();
    let cell = floor(at);
    let sides = u32(cell_at(vec3i(cell)).g);
    if sides == 0 { return grid_at(place).r; }
    let is_open = (vec3u(sides) & vec3u(1, 2, 4)) != vec3u(0);
    let is_open_back = (vec3u(sides) & vec3u(8, 16, 32)) != vec3u(0);
    let most = select(cell + 0.5, cell + 1, is_open);
    let least = select(cell + 0.5, cell, is_open_back);
    return grid_at(clamp(at, least, most) / grid_size()).r;
}

// `lumps.png` has a block of 32 slices, 8 in each row, that repeats to every side. Each slice has 32 pixels of
// a side, and around them those of the other side.
fn lumps_at(place: vec3f) -> f32 {
    let slice = fract(place.z) * 32 - 0.5;
    let low = floor(slice);
    return mix(slice_at(place.xy, low), slice_at(place.xy, low + 1), slice - low);
}

fn slice_at(place: vec2f, slice: f32) -> f32 {
    let index = i32(slice + 32) % 32;
    let corner = vec2f(f32(index % 8), f32(index / 8)) * 34 + 1;
    return numbers_at_level(lumps, soft, (corner + fract(place) * 32) / vec2f(272, 136), 0).r;
}
