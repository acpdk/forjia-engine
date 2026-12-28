// The things of the scene as light sees them from afar: boxes, balls, capsules, and models as the
// cells of `Field`. Put before the shaders that read them. `things.rs` writes them.
struct Thing {
    // From the scene to its own axes: metres for a shape, and the metres of its file for a model.
    rows: array<vec4f, 3>,
    // Half the size of a shape, and 0 for a box, 1 for a ball, 2 for a capsule and 3 for a model.
    half: vec4f,
    // What it sends back of the light, and how many metres of the scene one of its own has.
    color: vec4f,
    // The lowest corner of the cells of a model, and the side of one.
    corner: vec4f,
    // How many it has along each axis, and where they begin in `fields`.
    size: vec4u,
}
@group(1) @binding(1) var<storage, read> things: array<Thing>;
// For each cell, the distance to the surface with its colour, and the light that it gives.
@group(1) @binding(2) var<storage, read> fields: array<vec2u>;

fn own_place(thing: u32, place: vec3f) -> vec3f {
    return vec4f(place, 1) * mat3x4f(things[thing].rows[0], things[thing].rows[1], things[thing].rows[2]);
}

// An even ball has an exact answer, and the others one that is right near the surface.
fn to_ball(place: vec3f, radii: vec3f) -> f32 {
    let safe = max(radii, vec3f(0.0001));
    let out = length(place / safe);
    let steep = length(place / (safe * safe));
    if steep < 0.0001 { return -min(safe.x, min(safe.y, safe.z)); }
    return out * (out - 1) / steep;
}

fn field_cell(thing: u32, at: vec3i) -> vec2u {
    let size = vec3i(things[thing].size.xyz);
    let cell = clamp(at, vec3i(0), size - 1);
    return fields[i32(things[thing].size.w) + cell.x + size.x * (cell.y + size.y * cell.z)];
}

fn field_distance(thing: u32, at: vec3i) -> f32 {
    return unpack2x16float(field_cell(thing, at).x & 0xffff).x;
}

// Metres from a place to the surface of a thing; negative inside it.
fn distance_to(thing: u32, place: vec3f) -> f32 {
    let at = own_place(thing, place);
    let half = things[thing].half;
    if half.w == 0 {
        let out = abs(at) - half.xyz;
        return length(max(out, vec3f(0))) + min(max(out.x, max(out.y, out.z)), 0);
    }
    if half.w == 1 { return to_ball(at, half.xyz); }
    if half.w == 2 {
        let side = max(half.y - half.x, 0);
        let end = vec3f(at.x, at.y - clamp(at.y, -side, side), at.z);
        return to_ball(end, vec3f(half.x, half.y - side, half.z));
    }
    let cell = things[thing].corner.w;
    let exact = (at - things[thing].corner.xyz) / cell;
    let inside = clamp(exact, vec3f(0.5), vec3f(things[thing].size.xyz) - 0.5);
    let first = floor(inside - 0.5);
    let part = inside - 0.5 - first;
    var sum = 0.0;
    for (var index = 0; index < 8; index++) {
        let corner = vec3i(index & 1, (index >> 1) & 1, index >> 2);
        let sides = mix(1 - part, part, vec3f(corner));
        sum += field_distance(thing, vec3i(first) + corner) * sides.x * sides.y * sides.z;
    }
    let out = length(exact - inside) * cell;
    // From outside its box, at least as far as both together, because the surface is in it.
    if out > 0 { sum = sqrt(out * out + max(sum, 0) * max(sum, 0)); }
    return sum * things[thing].color.w;
}

// Metres of the scene of a side of the cells of a thing; 0 for a shape.
fn own_cell(thing: u32) -> f32 {
    if things[thing].half.w < 3 { return 0.0; }
    return things[thing].corner.w * things[thing].color.w;
}

struct Skin {
    color: vec3f,
    glow: vec3f,
}

fn skin_at(thing: u32, place: vec3f) -> Skin {
    let color = things[thing].color.rgb;
    if things[thing].half.w < 3 { return Skin(color, vec3f(0)); }
    let at = (own_place(thing, place) - things[thing].corner.xyz) / things[thing].corner.w;
    let cell = field_cell(thing, vec3i(floor(at)));
    let packed = vec3f(vec3u(cell.x >> 27, (cell.x >> 21) & 63, (cell.x >> 16) & 31)) / vec3f(31, 63, 31);
    // As roots, which leave more steps to the dark colours.
    return Skin(packed * packed * color, unpack_light(cell.y) * color);
}

// Light as three numbers of 9 bits and what multiplies them.
fn unpack_light(word: u32) -> vec3f {
    let numbers = vec3f(vec3u(word, word >> 9, word >> 18) & vec3u(511));
    return numbers * exp2(f32(word >> 27) - 24);
}

fn pack_light(light: vec3f) -> u32 {
    let bright = clamp(light, vec3f(0), vec3f(65408));
    let most = max(bright.r, max(bright.g, bright.b));
    if most < 0.000001 { return 0u; }
    let power = clamp(floor(log2(most)) + 16, 0, 31);
    let numbers = vec3u(min(bright * exp2(24 - power) + 0.5, vec3f(511)));
    return numbers.r | (numbers.g << 9) | (numbers.b << 18) | (u32(power) << 27);
}
