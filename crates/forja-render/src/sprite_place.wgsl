// What the shaders of images in pixels, `sprite.wgsl`, and of smooth ones, `sprite_smooth.wgsl`, share.
// Whether it is a map. A sprite has one tile, which does not have to be looked for.
override HAS_TILES: bool = true;

// For the light that bounces in a flat level: 1 when only what stops the light is drawn, and 2 when only what
// receives it and stops none is.
override ONLY: u32 = 0;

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
    if ONLY != 0 {
        // The light of a lamp does not go through it to the other side.
        let sides = vec2f(length(place.across), length(place.up));
        out.blocks.y = min(out.blocks.y, min(sides.x, sides.y) / 2);
        // As `casts_shadow` in `paints.rs`. The others are left out of the picture.
        let is_there = place.paint.x >= 0.5 && place.paint.y == 0;
        let is_one = select(place.blocks.x == 0 && sheet.light != 0, place.blocks.x != 0, ONLY == 1);
        if !is_there || !is_one { out.clip = vec4f(2, 2, 2, 1); }
    }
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

// The light on an image that receives it, whose relief is `bump` if it has one. `contact` is how much
// of the light from all sides reaches it.
fn light_on(in: Corner, bump: vec3f, is_front: bool, contact: f32) -> vec3f {
    let front = select(-in.front, in.front, is_front);
    own_blocker = in.blocks;
    if sheet.light == 2 {
        return light_around(in.world, front) * contact
            + view.sun_color.rgb * sun_at(in.world, front, 1)
            + even_lamps_on(in.clip, in.world, front);
    }
    let normal = normalize(in.across * bump.x + in.up * bump.y + front * bump.z);
    if sheet.light == 3 {
        return light_around(in.world, normal) * contact
            + view.sun_color.rgb * sun_at(in.world, front, 1) * facing_beside(normal, front, view.sun.xyz)
            + raised_lamps_on(in.clip, in.world, normal, front);
    }
    return light_around(in.world, normal) * contact + sun_on(in.world, normal)
        + lamps_on(in.clip, in.world, normal);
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
