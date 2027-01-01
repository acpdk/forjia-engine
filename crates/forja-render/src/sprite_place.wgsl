// What the shaders of images in pixels, `sprite.wgsl`, and of smooth ones, `sprite_smooth.wgsl`, share.
// Whether it is a map. A sprite has one tile, which does not have to be looked for.
override HAS_TILES: bool = true;

struct Sheet {
    cell: vec2u,
    columns: u32,
    // 0 when it receives no light, 1 with `relief`, 2 when all of it looks at every light, and 3
    // with a relief worked out from the drawing.
    light: u32,
}
@group(1) @binding(0) var<uniform> sheet: Sheet;
// For each tile of a map, 0 when it is empty, or 1 plus the place of its cell in `cells`.
@group(2) @binding(0) var tiles: texture_2d<u32>;
@group(2) @binding(1) var<uniform> cells: array<vec4u, 64>;

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    // Tiles from the top left corner. A sprite is a map of one tile.
    @location(0) tile: vec2f,
    @location(1) tint: vec3f,
    @location(2) @interpolate(flat) cell: f32,
    @location(3) @interpolate(flat) across: vec3f,
    @location(4) @interpolate(flat) up: vec3f,
    @location(5) @interpolate(flat) front: vec3f,
    @location(6) world: vec3f,
    // How much of it is seen, and its `MIX_` below.
    @location(7) @interpolate(flat) paint: vec2f,
    @location(8) @interpolate(flat) blocks: vec2f,
}

struct Place {
    @location(0) centre: vec3f,
    @location(1) across: vec3f,
    @location(2) up: vec3f,
    @location(3) tint: vec3f,
    // -1 when each tile says its own.
    @location(4) cell: f32,
    @location(5) offset: vec2f,
    @location(6) flip: f32,
    // Its number in `flat_shadows` or 0, and the metres that the light goes into it.
    @location(7) blocks: vec2f,
    @location(8) paint: vec2f,
    // Metres from its front to its back. 0 when it is flat.
    @location(9) thickness: f32,
}

// The point at `corner`, from 0 to 1 to the right and down, `lift` away from the middle of its thickness.
fn corner_at(corner: vec2f, lift: vec3f, place: Place) -> Corner {
    let world = place.centre + place.across * (corner.x - 0.5) + place.up * (0.5 - corner.y) + lift;
    var out: Corner;
    out.clip = view.view_projection * vec4f(world, 1);
    out.clip += vec4f(place.offset * view.sun.w * out.clip.w, 0, 0);
    let column = select(corner.x, 1 - corner.x, place.flip > 0);
    out.tile = vec2f(column, corner.y) * vec2f(textureDimensions(tiles));
    out.world = world;
    out.tint = place.tint;
    out.cell = place.cell;
    out.across = select(1.0, -1.0, place.flip > 0) * normalize(place.across);
    out.up = normalize(place.up);
    out.front = normalize(cross(place.across, place.up));
    out.paint = place.paint;
    out.blocks = place.blocks;
    return out;
}

// Pixels of the image. A place right between two of them is always of the one after it: each graphics
// card rounds it to another side, and a sprite that is not drawn at its size has whole rows of them.
const BETWEEN = 1.0 / 64;

struct Spot {
    // The tile, and the place in it from 0 to 1.
    tile: vec2u,
    within: vec2f,
    // -1 in an empty tile.
    cell: i32,
}

fn spot_of(in: Corner) -> Spot {
    let at = in.tile + BETWEEN / vec2f(sheet.cell);
    if !HAS_TILES { return Spot(vec2u(0), at, i32(in.cell)); }
    let place = vec2u(clamp(at, vec2f(0), vec2f(textureDimensions(tiles) - 1)));
    var cell = i32(in.cell);
    if in.cell < 0 {
        let tile = textureLoad(tiles, place, 0).r;
        if tile > 0 { cell = i32(cells[(tile - 1) / 4][(tile - 1) % 4]); }
    }
    return Spot(place, at - vec2f(place), cell);
}

// Furthest to one side that a light comes from for a drawing with volume, for each metre before it.
const MOST_ASIDE = 1.4;

// How much of a light arrives, next to what the flat front receives: 1 where `normal` looks to the
// front, more where it turns to the light, whatever the depth at which the light is.
fn facing_beside(normal: vec3f, front: vec3f, toward: vec3f) -> f32 {
    let before = dot(toward, front);
    let aside = toward - front * before;
    let far = length(aside);
    let side = aside / max(max(before, 0.0), far / MOST_ASIDE + 0.0001);
    return max(dot(normal, front) + dot(normal, side), 0.0);
}

// The same for each way in which a sheet receives light, as `light` of `Sheet` says.
fn facing_in(way: u32, normal: vec3f, front: vec3f, toward: vec3f) -> f32 {
    if way == 2 { return 1.0; }
    if way == 3 { return facing_beside(normal, front, toward); }
    return dot(normal, toward);
}

// The light on an image that receives it, whose relief is `bump` if it has one. `contact` is how much
// of the light from all sides reaches it.
//
// Each light and its shadow are read in one place for the three ways. The shader compiler of Windows copies
// them to each place that reads them, and when they were four, a flat level was black.
fn light_on(in: Corner, bump: vec3f, is_front: bool, contact: f32) -> vec3f {
    let front = select(-in.front, in.front, is_front);
    own_blocker = in.blocks;
    let way = sheet.light;
    let relief = normalize(in.across * bump.x + in.up * bump.y + front * bump.z);
    let normal = select(relief, front, way == 2);
    // What the surface is for the maps of the shadows.
    let flat = select(front, relief, way == 1);
    var sum = light_around(in.world, normal) * contact;
    let facing = facing_in(way, normal, front, view.sun.xyz);
    if facing > 0 {
        sum += view.sun_color.rgb * facing * sun_at(in.world, flat, 1) * select(1.0, past_near, way == 1);
    }
    if way == 1 && are_many() { return sum + many_lamps_on(matt_side(normal), in.world, in.clip); }
    var left = lamps_near(in.clip);
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        let lamp = lamps[index];
        let away = lamp.place - in.world;
        let distance = length(away);
        let share = lamp_share(lamp, distance, 0.1);
        if share <= 0 { continue; }
        let facing = facing_in(way, normal, front, select(away, away / max(distance, 0.0001), way == 1));
        if facing <= 0 { continue; }
        sum += lamp.color.rgb * share * facing * lamp_shadow(lamp, -away, flat);
    }
    return sum;
}

// As `Mix` in `paints.rs`.
const MIX_ADD = 1.0;
const MIX_MULTIPLY = 2.0;
const MIX_SCREEN = 3.0;

// What goes to the picture of a colour already multiplied by its opacity.
fn painted(in: Corner, image: vec4f) -> vec4f {
    let fog = fog_before(in.world);
    let color = image * in.paint.x;
    // Fog hides what they do too, but only what hides something takes its colour.
    if in.paint.y == MIX_MULTIPLY { return vec4f(1 - max(color.a - color.rgb, vec3f(0)) * fog.a, 1); }
    if in.paint.y == MIX_SCREEN { return vec4f(min(color.rgb * fog.a, vec3f(1)), 0); }
    if in.paint.y == MIX_ADD { return vec4f(color.rgb * fog.a, 0); }
    return vec4f(color.rgb * fog.a + fog.rgb * color.a, color.a);
}
