// Reads the light that `forja-judge` computed before the game is played, as `summed.rs` puts it in
// `probes`: cubes of four cells to a side, smaller where the light changes more. Put after `around.wgsl`.

// Levels of cubes, whose cells are each half as large as those of the one before. They come after the
// boxes in `levels`: the first slot, how many there are less one, 1 when there are cubes, and the side of the
// cells, which is 0 when there are none.
const PREPARED_LEVELS = 6;
// Places along the sides of a cube, and cubes beside each other in the texture. A cube has a tile for
// each floor of each colour.
const CUBE_SIDE = 5;
const CUBES_ACROSS = 27;
const SLOTS_ACROSS = 2048;
// How far from the surface the light is read, in cells, so that it is that of its own side.
const READ_ABOVE = 0.3;

// Leaves this code out of the pipelines of pictures that cannot have it. `HAS_PREPARED`, which `device.rs`
// writes, does it for all those of a game that has no such light.
override KNOWS_PREPARED: bool = true;

fn has_prepared() -> bool {
    return HAS_PREPARED && KNOWS_PREPARED && levels[LEVELS].w > 0;
}

// The same as in `summed.rs`: the two slots where a cube may be are in the low and the high bits.
fn mixed_of(cube: vec3i) -> u32 {
    let parts = bitcast<vec3u>(cube) * vec3u(0x8da6b343, 0xd8163841, 0xcb1ab31f);
    var mixed = parts.x + parts.y + parts.z;
    mixed = (mixed ^ (mixed >> 13)) * 0x5bd1e995;
    return mixed ^ (mixed >> 15);
}

fn slot_at(level: vec4f, slot: u32) -> vec4f {
    let at = i32(level.x) + i32(slot & u32(level.y));
    return textureLoad(probes, vec2i(at % SLOTS_ACROSS, at / SLOTS_ACROSS), 0);
}

// The number of a cube of a level, or -1. Without a loop: inside the one of the levels, the software driver
// of Windows sometimes never ended it.
fn cube_at(level: vec4f, cube: vec3i) -> i32 {
    let mixed = mixed_of(cube);
    let name = vec3f(((cube + 2048) & vec3i(4095)) - 2048);
    let one = slot_at(level, mixed);
    let other = slot_at(level, mixed >> 16);
    let number = select(-2049.0, other.w, all(other.xyz == name));
    return i32(select(number, one.w, all(one.xyz == name))) + 2048;
}

// What a place knows of the light: for each colour, `xyz` along each axis and `w` from all sides.
struct Prepared {
    colors: array<vec4f, 3>,
    is_known: bool,
}

// One colour of a cube, whose first pixel of the floor below is `at`. `part` is how near the next floor is.
fn color_at(at: vec2f, part: f32) -> vec4f {
    let size = vec2f(textureDimensions(probes));
    let next = at + vec2f(f32(CUBE_SIDE), 0);
    let below = textureSampleLevel(probes, reflection_sampler, at / size, 0);
    return mix(below, textureSampleLevel(probes, reflection_sampler, next / size, 0), part);
}

// The one of a surface that looks at `normal`, from the smallest cube that has it. The loop only looks for
// the cube: FXC, the compiler of Windows, refuses it if it also writes to an array.
fn prepared_at(place: vec3f, normal: vec3f) -> Prepared {
    var number = -1;
    var inside = vec3f(0);
    for (var index = PREPARED_LEVELS - 1; index >= 0 && number < 0; index--) {
        let level = levels[LEVELS + index];
        if level.w > 0 && level.z > 0 {
            let at = place / level.w + normal * READ_ABOVE;
            let cube = floor(at / f32(CUBE_SIDE - 1));
            inside = at - cube * f32(CUBE_SIDE - 1);
            number = cube_at(level, vec3i(cube));
        }
    }
    if number < 0 { return Prepared(array<vec4f, 3>(), false); }
    let floor_ = min(floor(inside.z), f32(CUBE_SIDE - 2));
    let part = inside.z - floor_;
    let corner = vec2i(number % CUBES_ACROSS * CUBE_SIDE * 3, number / CUBES_ACROSS) * CUBE_SIDE;
    let red = vec2f(corner) + inside.xy + 0.5 + vec2f(floor_ * f32(CUBE_SIDE), 0);
    let step = vec2f(f32(CUBE_SIDE * CUBE_SIDE), 0);
    return Prepared(
        array(color_at(red, part), color_at(red + step, part), color_at(red + step * 2, part)), true);
}

// The light of it on what looks at `normal`, with 1 when it is known.
fn prepared_on(light: Prepared, normal: vec3f) -> vec4f {
    if !light.is_known { return vec4f(0); }
    let looks = vec4f(normal, 1);
    let found =
        vec3f(dot(light.colors[0], looks), dot(light.colors[1], looks), dot(light.colors[2], looks));
    return vec4f(max(found, vec3f(0)), 1);
}
