struct Sheet {
    cell: vec2u,
    columns: u32,
    // 0 when it receives no light, 1 with `relief`, and 2 when all of it looks at every light.
    light: u32,
}
@group(1) @binding(0) var<uniform> sheet: Sheet;
@group(1) @binding(1) var image: texture_2d<f32>;
@group(1) @binding(2) var relief: texture_2d<f32>;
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
    @location(7) @interpolate(flat) blocks: vec2f,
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
    out.blocks = place.blocks;
    out.cell = place.cell;
    out.across = select(1.0, -1.0, place.flip > 0) * normalize(place.across);
    out.up = normalize(place.up);
    out.front = normalize(cross(place.across, place.up));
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

// The pixel of the image to show. An empty tile shows none.
fn pixel_of(in: Corner) -> vec2u {
    let at = in.tile + BETWEEN / vec2f(sheet.cell);
    let place = vec2u(clamp(at, vec2f(0), vec2f(textureDimensions(tiles) - 1)));
    var cell = u32(max(in.cell, 0));
    if in.cell < 0 {
        let tile = textureLoad(tiles, place, 0).r;
        if tile == 0 { discard; }
        cell = cells[(tile - 1) / 4][(tile - 1) % 4];
    }
    let within = clamp((at - vec2f(place)) * vec2f(sheet.cell), vec2f(0), vec2f(sheet.cell - 1));
    return vec2u(cell % sheet.columns, cell / sheet.columns) * sheet.cell + vec2u(within);
}

fn seen(in: Corner, is_front: bool) -> Seen {
    let pixel = pixel_of(in);
    let color = textureLoad(image, pixel, 0);
    if color.a < 0.5 { discard; }
    let base = color.rgb * in.tint;
    if sheet.light == 0 { return Seen(vec4f(through_fog(base, in.world), 1), vec4f(0)); }

    own_blocker = in.blocks;
    let front = select(-in.front, in.front, is_front);
    if sheet.light == 2 {
        let light = light_around(in.world, front) * contact_at(in.clip)
            + view.sun_color.rgb * unshaded(sun_at(in.world, front, 1)) + even_lamps_on(in.clip, in.world, front);
        return seen_in_room(vec4f(through_fog(base * light, in.world), 1), base, in.world);
    }
    let bump = textureLoad(relief, pixel, 0).xyz * 2 - 1;
    let normal = normalize(in.across * bump.x + in.up * bump.y + front * bump.z);
    let light = light_around(in.world, normal) * contact_at(in.clip) + sun_on(in.world, normal)
        + lamps_on(in.clip, in.world, normal);
    return seen_in_room(vec4f(through_fog(base * light, in.world), 1), base, in.world);
}

@fragment
fn fragment(in: Corner, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    return seen(in, is_front).light;
}

@fragment
fn fragment_in_room(in: Corner, @builtin(front_facing) is_front: bool) -> Seen {
    return seen(in, is_front);
}

@fragment
fn shadow(in: Corner) {
    if textureLoad(image, pixel_of(in), 0).a < 0.5 { discard; }
}
