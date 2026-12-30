// Draws the ground from its heights, that nobody keeps as corners. It goes after `model.wgsl`.

struct Land {
    // Width, height and depth of the model.
    size: vec4f,
    // Columns and rows of the heights.
    count: vec4u,
}
@group(2) @binding(0) var<storage, read> heights: array<u32>;
@group(2) @binding(1) var<uniform> land: Land;

// Squares of a side of a node.
const SIDE = 32u;

struct Node {
    // Its first column and row, and how many times its squares were doubled.
    @location(9) at: vec4u,
    // The eye along x and z, the square of how far above the ground it is, and how far this level goes.
    @location(10) eye: vec4f,
}

fn corner_at(at: vec2u) -> vec3f {
    let place = min(at, land.count.xy - 1);
    let index = place.y * land.count.x + place.x;
    let two = heights[index / 2];
    let height = f32(select(two & 0xffff, two >> 16, index % 2 == 1)) / 65535 - 0.5;
    let share = vec2f(place) / vec2f(land.count.xy - 1) - 0.5;
    return vec3f(share.x, height, share.y) * land.size.xyz;
}

fn normal_at(at: vec2u, step: u32) -> vec3f {
    let place = min(at, land.count.xy - 1);
    let before = place - min(place, vec2u(step));
    let east = corner_at(vec2u(place.x + step, place.y)) - corner_at(vec2u(before.x, place.y));
    let south = corner_at(vec2u(place.x, place.y + step)) - corner_at(vec2u(place.x, before.y));
    return normalize(cross(south, east));
}

// Before a level ends, its corners go to those of the next one, so that no holes open between them.
@vertex
fn land_vertex(@builtin(vertex_index) corner: u32, place: Place, node: Node) -> Corner {
    let inside = vec2u(corner % (SIDE + 1), corner / (SIDE + 1));
    let step = 1u << node.at.z;
    let fine = node.at.xy + inside * step;
    let coarse = node.at.xy + (inside - inside % 2) * step;
    let here = corner_at(fine);
    let world = vec4f(here, 1) * rows_of(place);
    let far = world.xz - node.eye.xy;
    let share = sqrt(dot(far, far) + node.eye.z) / node.eye.w;
    let goes = clamp((share - 0.85) / 0.15, 0.0, 1.0);
    let position = mix(here, corner_at(coarse), goes);
    let normal = normalize(mix(normal_at(fine, step), normal_at(coarse, step * 2), goes));
    let uv = position.xz / land.size.xz + 0.5;
    return corner_of(Vertex(corner, 0, position, normal, uv, vec4f(1)), place);
}

const BENDS = false;

struct Bent {
    world: vec3f,
    normal: vec3f,
}

fn bent_corner(rest: Bent, uv: vec2f, place: u32, is_last: bool) -> Bent {
    return rest;
}

// The height at a place between four of them, in metres of the model.
fn height_at(at: vec2f) -> f32 {
    let place = clamp(at, vec2f(0), vec2f(land.count.xy - 1));
    let low = vec2u(place);
    let share = place - vec2f(low);
    let above = mix(corner_at(low).y, corner_at(low + vec2u(1, 0)).y, share.x);
    let below = mix(corner_at(low + vec2u(0, 1)).y, corner_at(low + vec2u(1, 1)).y, share.x);
    return mix(above, below, share.y);
}

// Its normal comes from the heights and not from its corners, which are few from afar.
fn surface_of(in: Corner, is_front: bool) -> Surface {
    var out = plain_surface(in, is_front);
    let last = vec2f(land.count.xy - 1);
    let at = in.uv * last;
    let step = max(max(length(dpdx(at)), length(dpdy(at))) * 0.5, 1.0);
    let east = height_at(at + vec2f(step, 0)) - height_at(at - vec2f(step, 0));
    let south = height_at(at + vec2f(0, step)) - height_at(at - vec2f(0, step));
    let square = land.size.xz / last * step * 2;
    out.normal = normalize(vec3f(-east / square.x, 1, -south / square.y));
    return out;
}

// Leaves out the holes of the surface.
@fragment
fn shadow(in: Corner) {
    let base = textureSample(base_texture, base_sampler, in.uv).a * material.base_color.a * in.color.a;
    if base < material.alpha_cutoff { discard; }
}
