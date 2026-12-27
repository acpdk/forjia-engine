struct Camera { view_projection: mat4x4f }
@group(0) @binding(0) var<uniform> camera: Camera;

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
}

// A point of an item before it turns, with the direction its surface faces.
struct Surface {
    point: vec3f,
    normal: vec3f,
}

// Two triangles per patch, counter-clockwise seen from outside.
const PATCH = array(vec2f(-1, -1), vec2f(1, -1), vec2f(1, 1), vec2f(-1, -1), vec2f(1, 1), vec2f(-1, 1));
const LIGHT = vec3f(0.36, 0.80, 0.48);
const AMBIENT = 0.35;
const BOX = 0.0;
const BALL = 1.0;
const PI = 3.14159265;
// `painter.rs` counts the vertices of these. The middle band is the straight side of a capsule.
const BANDS = 13u;
const SLICES = 24u;

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) position: vec3f,
    @location(1) rotation: vec4f,
    @location(2) size: vec3f,
    @location(3) color: vec3f,
    @location(4) shape: f32,
) -> Corner {
    var surface: Surface;
    if shape == BOX { surface = cuboid(index, size); } else { surface = round(index, size, shape); }
    let normal = turn(rotation, surface.normal);
    var out: Corner;
    out.clip = camera.view_projection * vec4f(position + turn(rotation, surface.point), 1);
    out.color = color * (AMBIENT + (1 - AMBIENT) * max(dot(normal, normalize(LIGHT)), 0));
    return out;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    return vec4f(in.color, 1);
}

fn cuboid(index: u32, size: vec3f) -> Surface {
    let face = index / 6;
    let side = select(-1.0, 1.0, face % 2 == 0);
    var patch_corners = PATCH;
    let point = patch_corners[index % 6];
    // Mirroring one axis on the negative faces keeps their winding.
    let flat = vec3f(point.x * side, point.y, side);
    var corner = flat;
    var normal = vec3f(0, 0, side);
    if face / 2 == 1 { corner = flat.zxy; normal = normal.zxy; }
    if face / 2 == 2 { corner = flat.yzx; normal = normal.yzx; }
    return Surface(corner * size / 2, normal);
}

fn round(index: u32, size: vec3f, shape: f32) -> Surface {
    var patch_corners = PATCH;
    let corner = vec2u((patch_corners[index % 6] + 1) / 2);
    let slice = (index / 6) % SLICES + corner.x;
    // Rows go from the bottom to the top. The equator is there twice, once for each half.
    let row = index / 6 / SLICES + corner.y;
    let is_top = row > BANDS / 2;
    let step = f32(select(row, row - 1, is_top));
    let latitude = PI * (step / f32(BANDS - 1) - 0.5);
    let longitude = 2 * PI * f32(slice % SLICES) / f32(SLICES);
    let direction = vec3f(cos(latitude) * sin(longitude), sin(latitude), cos(latitude) * cos(longitude));
    // A ball has no straight side. Uneven sizes, which only rules can make, squash both shapes.
    let half_side = select(max(size.y - size.x, 0) / 2, 0, shape == BALL);
    let radii = vec3f(size.x, size.y - 2 * half_side, size.z) / 2;
    let center = vec3f(0, select(-half_side, half_side, is_top), 0);
    return Surface(center + direction * radii, normalize(direction / radii));
}

// Turns `v` by the unit quaternion `q`.
fn turn(q: vec4f, v: vec3f) -> vec3f {
    return v + 2 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}
