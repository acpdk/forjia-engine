// What the shaders of images in pixels, `sprite.wgsl`, and of smooth ones, `sprite_smooth.wgsl`, share.
struct Sheet {
    cell: vec2u,
    columns: u32,
    has_relief: u32,
}
@group(1) @binding(0) var<uniform> sheet: Sheet;
// For each tile of a map, 0 when it is empty, or 1 plus the place of its cell in `cells`. One that
// joins with its neighbours has more bits, which `tile_maps.rs` explains.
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
    @location(8) paint: vec2f,
}

fn corner_of(index: u32, place: Place) -> Corner {
    let corner = vec2f(f32(index >> 1), f32(index & 1));
    let world = place.centre + place.across * (corner.x - 0.5) + place.up * (0.5 - corner.y);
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
    return out;
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, place: Place) -> Corner {
    return corner_of(index, place);
}

@vertex
fn vertex_moved(@builtin(vertex_index) index: u32, place: Place, step: Step) -> Moved {
    let corner = corner_of(index, place);
    return moved_from(corner.clip, corner.world, step);
}

// Pixels of the image. A place right between two of them is always of the one after it: each graphics
// card rounds it to another side, and a sprite that is not drawn at its size has whole rows of them.
const BETWEEN = 1.0 / 64;

const JOINS = 1u << 24;
const INNER_CORNERS = 1u << 25;
const IS_SMOOTH = 1u << 26;

// How many cells after the top left one of a block of 3 x 3 is the one that a quarter of a tile shows,
// by which of the three neighbours at its corner go on with the same ground. The layers of a smooth
// sheet have the 9 cells of the block one after another, and then the one with the inner corners.
fn part_of_block(tile: u32, within: vec2f) -> u32 {
    // Whole pixels, also in a cell with an odd side.
    let side = vec2u(vec2u(within * vec2f(sheet.cell)) * 2 >= sheet.cell);
    let is_smooth = (tile & IS_SMOOTH) != 0;
    let beside = extractBits(tile, 16 + side.x, 1u);
    let over = extractBits(tile, 18 + side.y, 1u);
    let across = extractBits(tile, 20 + side.x + 2 * side.y, 1u);
    if beside + over == 2 && across == 0 && (tile & INNER_CORNERS) != 0 {
        return select(3u, 9u, is_smooth);
    }
    let part = select(side * 2, vec2u(1), vec2<bool>(beside == 1, over == 1));
    return part.x + part.y * select(sheet.columns, 3u, is_smooth);
}

struct Spot {
    // The tile, and the place in it from 0 to 1.
    tile: vec2u,
    within: vec2f,
    // -1 in an empty tile.
    cell: i32,
}

fn spot_of(in: Corner) -> Spot {
    let at = in.tile + BETWEEN / vec2f(sheet.cell);
    let place = vec2u(clamp(at, vec2f(0), vec2f(textureDimensions(tiles) - 1)));
    var cell = i32(in.cell);
    if in.cell < 0 {
        let tile = textureLoad(tiles, place, 0).r;
        let number = (tile & 0xffff) - 1;
        if tile > 0 { cell = i32(cells[number / 4][number % 4]); }
        if (tile & JOINS) != 0 { cell += i32(part_of_block(tile, at - vec2f(place))); }
    }
    return Spot(place, at - vec2f(place), cell);
}

// The light on an image whose relief is `bump`. `contact` is how much of the light from all sides
// reaches it.
fn lit_by_relief(in: Corner, bump: vec3f, is_front: bool, contact: f32) -> vec3f {
    let front = select(-in.front, in.front, is_front);
    let normal = normalize(in.across * bump.x + in.up * bump.y + front * bump.z);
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
