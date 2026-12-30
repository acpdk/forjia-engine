// Reads the light that `forja-judge` computed before the game is played, as `summed.rs` puts it in
// `probes`: cubes of four cells to a side, smaller where the light changes more. Put after `around.wgsl`.

// Levels of cubes, whose cells are each half as large as those of the one before. They come after the
// boxes in `levels`: the first slot, how many there are less one, the most to look in, and the side of
// the cells, which is 0 when there are none.
const PREPARED_LEVELS = 6;
// Places along the sides of a cube, and cubes beside each other in the texture. A cube has a tile for
// each floor of each colour.
const CUBE_SIDE = 5;
const CUBES_ACROSS = 27;
const SLOTS_ACROSS = 2048;
// The number that no cube has as its place.
const NO_CUBE = 4096.0;
// How far from the surface the light is read, in cells, so that it is that of its own side.
const READ_ABOVE = 0.3;

// Leaves this code out of the pipelines of pictures that cannot have it.
override KNOWS_PREPARED: bool = true;

fn has_prepared() -> bool {
    return KNOWS_PREPARED && levels[LEVELS].w > 0;
}

// The same as in `summed.rs`.
fn slot_of(cube: vec3i, mask: u32) -> u32 {
    let parts = bitcast<vec3u>(cube) * vec3u(0x8da6b343, 0xd8163841, 0xcb1ab31f);
    var mixed = parts.x ^ parts.y ^ parts.z;
    mixed = (mixed ^ (mixed >> 13)) * 0x5bd1e995;
    return (mixed ^ (mixed >> 15)) & mask;
}

// The number of a cube of a level, or -1.
fn cube_at(level: vec4f, cube: vec3i) -> i32 {
    let mask = u32(level.y);
    let name = vec3f(((cube + 2048) & vec3i(4095)) - 2048);
    var slot = slot_of(cube, mask);
    for (var step = 0; step < i32(level.z); step++) {
        let at = i32(level.x) + i32(slot);
        let found = textureLoad(probes, vec2i(at % SLOTS_ACROSS, at / SLOTS_ACROSS), 0);
        if found.x == NO_CUBE { return -1; }
        if all(found.xyz == name) { return i32(found.w) + 2048; }
        slot = (slot + 1) & mask;
    }
    return -1;
}

// What a place knows of the light: for each colour, `xyz` along each axis and `w` from all sides.
struct Prepared {
    colors: array<vec4f, 3>,
    is_known: bool,
}

// The one of a surface that looks at `normal`, from the smallest cube that has it.
fn prepared_at(place: vec3f, normal: vec3f) -> Prepared {
    for (var index = PREPARED_LEVELS - 1; index >= 0; index--) {
        let level = levels[LEVELS + index];
        if level.w == 0 || level.z == 0 { continue; }
        let at = place / level.w + normal * READ_ABOVE;
        let cube = floor(at / f32(CUBE_SIDE - 1));
        let number = cube_at(level, vec3i(cube));
        if number < 0 { continue; }
        let inside = at - cube * f32(CUBE_SIDE - 1);
        let floor_ = min(floor(inside.z), f32(CUBE_SIDE - 2));
        let corner = vec2i(number % CUBES_ACROSS * CUBE_SIDE * 3, number / CUBES_ACROSS) * CUBE_SIDE;
        let size = vec2f(textureDimensions(probes));
        let low = vec2f(corner) + inside.xy + 0.5 + vec2f(floor_ * f32(CUBE_SIDE), 0);
        var found = Prepared(array<vec4f, 3>(), true);
        for (var color = 0; color < 3; color++) {
            let at = low + vec2f(f32(color * CUBE_SIDE * CUBE_SIDE), 0);
            let next = at + vec2f(f32(CUBE_SIDE), 0);
            let below = textureSampleLevel(probes, reflection_sampler, at / size, 0);
            let above = textureSampleLevel(probes, reflection_sampler, next / size, 0);
            found.colors[color] = mix(below, above, inside.z - floor_);
        }
        return found;
    }
    return Prepared(array<vec4f, 3>(), false);
}

// The light of it on what looks at `normal`, with 1 when it is known.
fn prepared_on(light: Prepared, normal: vec3f) -> vec4f {
    if !light.is_known { return vec4f(0); }
    let looks = vec4f(normal, 1);
    let found =
        vec3f(dot(light.colors[0], looks), dot(light.colors[1], looks), dot(light.colors[2], looks));
    return vec4f(max(found, vec3f(0)), 1);
}
