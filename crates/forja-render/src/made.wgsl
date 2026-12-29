// Goes after `model.wgsl` when a program says how the surface looks. `forja-made` writes the function
// `made_look`, which goes after this file.
const IS_MADE = true;

@group(1) @binding(11) var made_noises: texture_3d<f32>;
@group(1) @binding(12) var made_sampler: sampler;

struct MadeLook {
    // Where the surface looks, in the model.
    normal: vec3f,
    // How uneven it is inside a pixel, as the mean square of its slopes.
    uneven: f32,
    color: vec3f,
    roughness: f32,
    metal: f32,
}

// How wide a pixel is at the surface, in the metres of the model. It comes from the camera and not
// from the triangles, so that nothing changes when their number does.
fn pixel_width(in: Corner, normal: vec3f, scale: f32) -> f32 {
    let across = view.view_projection;
    let right = length(vec3f(across[0].x, across[1].x, across[2].x));
    let far = 1 / in.clip.w;
    // A room has 256 pixels, as in `reflections.rs`.
    let width = 2 * far / (right * select(view.air.z, 256.0, view.air.z == 0));
    let facing = abs(dot(normal, toward_eye(in.world)));
    return width * exp2(sharpness()) * clamp(inverseSqrt(max(facing, 0.01)), 1.0, 2.5) / scale;
}

fn from_srgb(color: vec3f) -> vec3f {
    let it = saturate(color);
    return select(pow((it + 0.055) / 1.055, vec3f(2.4)), it / 12.92, it <= vec3f(0.04045));
}

// What the program says, with the colour as light. The relief that is too small to be seen makes the
// surface rougher.
fn asked_look(own: vec3f, open: f32, width: f32) -> MadeLook {
    var look = made_look(own, open, width);
    let alpha = look.roughness * look.roughness;
    look.roughness = sqrt(sqrt(saturate(alpha * alpha + min(look.uneven, 0.35))));
    look.color = from_srgb(look.color);
    look.metal = saturate(look.metal);
    return look;
}

// The tiles of `tiles.rs`, where the program was already asked.
struct Tile {
    a: u32,
    b: u32,
    place: u32,
    // How much of it is seen, while it takes the place of a coarser one.
    share: f32,
}
struct Table {
    coarser: vec4f,
    tiles: array<Tile, 8192>,
}
@group(1) @binding(13) var tile_colors: texture_2d<f32>;
@group(1) @binding(14) var tile_looks: texture_2d<f32>;
@group(1) @binding(15) var tile_sampler: sampler;
@group(1) @binding(16) var<storage, read> table: Table;

const TILE_INNER = 64.0;
const TILE_SIDE = 66.0;
const TILE_COLUMNS = 62u;
// Cubes along the axis that share a tile, and how far out of them it has the surface, as a share of all.
const TILE_DEEP = 4.0;
const TILE_MARGIN = 0.03125;
// As `EARLY`, in levels.
const TILE_EARLY = 0.25;
const FINEST = -14.0;
// What `kept_look` gives as normal when no tile has the place.
const NO_LOOK = 2.0;

// The place along an axis, and the two across it. Of 6 axes, the odd ones go backwards.
fn along_axis(at: vec3f, axis: u32) -> vec3f {
    let it = select(select(at.yzx, at.zxy, axis / 2 == 1), at.xyz, axis / 2 == 2);
    return vec3f(it.xy, select(it.z, -it.z, axis % 2 == 1));
}

fn from_axis(it: vec3f, axis: u32) -> vec3f {
    let at = vec3f(it.xy, select(it.z, -it.z, axis % 2 == 1));
    return select(select(at.zxy, at.yzx, axis / 2 == 1), at.xyz, axis / 2 == 2);
}

// The three axes that a surface faces, from the one that sees it best.
fn axes_of(normal: vec3f) -> vec3u {
    let far = abs(normal);
    var order = vec3u(0, 1, 2);
    if far.y > far.x { order = vec3u(1, 0, 2); }
    if far.z > far[order.x] { order = vec3u(2, order.x, order.y); }
    else if far.z > far[order.y] { order = vec3u(order.x, 2, order.y); }
    let is_back = vec3f(normal[order.x], normal[order.y], normal[order.z]) < vec3f(0);
    return order * 2 + select(vec3u(0), vec3u(1), is_back);
}

struct Found {
    place: u32,
    share: f32,
    level: f32,
}

// The sides of what a tile has, where one is along the axis.
fn box_of(side: f32, axis: u32) -> vec3f {
    return side * select(vec3f(1), vec3f(TILE_DEEP), vec3u(0, 1, 2) == vec3u(axis / 2));
}

fn find_tile(own: vec3f, axis: u32, level: f32) -> Found {
    let cube = vec3u(vec3i(floor(own / box_of(exp2(level) * TILE_INNER, axis))) + 0x8000) & vec3u(0xffffu);
    let a = cube.x | (cube.y << 16u);
    let b = cube.z | (axis << 16u) | (u32(level - FINEST) << 19u) | (u32(material.made) << 24u);
    var bits = (a * 0x8da6b343u) ^ (b * 0xd8163841u);
    bits = (bits ^ (bits >> 15u)) * 0x2c1b3c6du;
    var at = (bits ^ (bits >> 13u)) % 8192u;
    for (var tries = 0; tries < 24; tries++) {
        let it = table.tiles[at];
        if it.place == 0xffffffffu { break; }
        if it.a == a && it.b == b { return Found(it.place, it.share, level); }
        at = (at + 1u) % 8192u;
    }
    return Found(0xffffffffu, 0, level);
}

// What a tile has at a place, or nothing when another part of the surface covers it there.
fn look_in_tile(own: vec3f, axis: u32, found: Found) -> MadeLook {
    let inside = fract(own / box_of(exp2(found.level) * TILE_INNER, axis));
    let at = along_axis(inside, axis);
    let corner = vec2f(vec2u(found.place % TILE_COLUMNS, found.place / TILE_COLUMNS)) * TILE_SIDE;
    let uv = (corner + 1 + at.xy * TILE_INNER) / vec2f(textureDimensions(tile_colors));
    let color = textureSampleLevel(tile_colors, tile_sampler, uv, 0);
    let height = (select(at.z, -at.z, axis % 2 == 1) + TILE_MARGIN) / (1 + 2 * TILE_MARGIN);
    if abs(color.a - height) > 0.015 { return MadeLook(vec3f(NO_LOOK), 0, vec3f(0), 1, 0); }
    let look = textureSampleLevel(tile_looks, tile_sampler, uv, 0);
    let flat = look.xy * 2 - 1;
    var normal = vec3f(flat, 1 - abs(flat.x) - abs(flat.y));
    let back = max(-normal.z, 0.0);
    normal -= vec3f(select(vec2f(-back), vec2f(back), flat >= vec2f(0)), 0);
    return MadeLook(from_axis(normalize(normal), axis), 0, color.rgb, look.z, look.w);
}

fn kept_look(own: vec3f, normal: vec3f, width: f32) -> MadeLook {
    let axes = axes_of(normal);
    let wanted = max(log2(width) + TILE_EARLY + table.coarser.x, FINEST);
    // One less, because `tiles.rs` only knows how the surface of each cube leans on the whole.
    let first = max(floor(wanted) - 1, FINEST);
    for (var tries = 0; tries < 27; tries++) {
        let axis = axes[tries % 3];
        let found = find_tile(own, axis, first + f32(tries / 3));
        if found.place == 0xffffffffu { continue; }
        let look = look_in_tile(own, axis, found);
        if look.normal.x > 1 { continue; }
        // Little by little the next level, before it takes its place.
        let share = found.share * (1 - smoothstep(0.6, 1.0, wanted - found.level));
        if share >= 1 { return look; }
        let wider = find_tile(own, axis, found.level + 1);
        if wider.place == 0xffffffffu { return look; }
        let other = look_in_tile(own, axis, wider);
        if other.normal.x > 1 { return look; }
        return MadeLook(
            normalize(mix(other.normal, look.normal, share)), 0,
            mix(other.color, look.color, share), mix(other.roughness, look.roughness, share),
            mix(other.metal, look.metal, share));
    }
    return MadeLook(vec3f(NO_LOOK), 0, vec3f(0), 1, 0);
}

struct TileNumbers {
    corner: vec3f,
    side: f32,
    axis: f32,
    texel: f32,
}
@group(0) @binding(0) var<uniform> numbers: TileNumbers;

struct TileCorner {
    @builtin(position) clip: vec4f,
    @location(0) own: vec3f,
    @location(1) open: f32,
}

@vertex
fn vertex_of_tile(in: Vertex) -> TileCorner {
    let at = along_axis(
        (in.position - numbers.corner) / box_of(numbers.side, u32(numbers.axis)), u32(numbers.axis));
    // The one that is nearest to the end of the axis is in front.
    let high = select(at.z, at.z + 1, u32(numbers.axis) % 2 == 1);
    let flat = (at.xy * TILE_INNER + 1) / TILE_SIDE * 2 - 1;
    let depth = 1 - (high + TILE_MARGIN) / (1 + 2 * TILE_MARGIN);
    return TileCorner(vec4f(flat.x, -flat.y, depth, 1), in.position, in.uv.x);
}

struct TileLook {
    @location(0) color: vec4f,
    @location(1) look: vec4f,
}

@fragment
fn tile(in: TileCorner) -> TileLook {
    let axis = u32(numbers.axis);
    let look = asked_look(in.own, in.open, numbers.texel);
    let along = along_axis((in.own - numbers.corner) / box_of(numbers.side, axis), axis).z;
    let high = select(along, -along, axis % 2 == 1);
    let normal = along_axis(look.normal, axis);
    var flat = normal.xy / (abs(normal.x) + abs(normal.y) + abs(normal.z));
    if normal.z < 0 {
        flat = (1 - abs(flat.yx)) * select(vec2f(-1), vec2f(1), flat >= vec2f(0));
    }
    return TileLook(
        vec4f(look.color, (high + TILE_MARGIN) / (1 + 2 * TILE_MARGIN)),
        vec4f(flat * 0.5 + 0.5, look.roughness, look.metal));
}

fn surface_made(in: Corner) -> Surface {
    let scale = length(in.row_x);
    let x = in.row_x / scale;
    let y = in.row_y / scale;
    let z = cross(x, y);
    let width = pixel_width(in, normalize(in.normal), scale);
    // From afar the corners already have all that can be seen, and the program is not asked.
    let cell = material.occlusion;
    let near = 1 - smoothstep(0.6, 1.0, width / cell);
    var normal = normalize(in.normal);
    var color = in.color.rgb;
    var roughness = in.uv.y;
    var metal = in.color.a;
    if near > 0 {
        let own_normal = x * normal.x + y * normal.y + z * normal.z;
        var look = kept_look(in.own, own_normal, width);
        if look.normal.x > 1 { look = asked_look(in.own, in.uv.x, width); }
        let turned = vec3f(dot(x, look.normal), dot(y, look.normal), dot(z, look.normal));
        normal = normalize(mix(normal, turned, near));
        color = mix(color, look.color * in.tint, near);
        roughness = mix(roughness, look.roughness, near);
        metal = mix(metal, look.metal, near);
    }
    let base = vec4f(color, 1);
    return Surface(
        base,
        normal,
        clamp(roughness, MIN_ROUGHNESS, 1.0),
        base.rgb * (1 - metal),
        mix(vec3f(PLAIN_REFLECTION), base.rgb, metal),
        min(in.uv.x, contact_at(in.clip)));
}
