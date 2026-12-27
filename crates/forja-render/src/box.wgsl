struct Camera { view_projection: mat4x4f }
@group(0) @binding(0) var<uniform> camera: Camera;

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
}

// Two triangles per face, counter-clockwise seen from outside.
const FACE = array(vec2f(-1, -1), vec2f(1, -1), vec2f(1, 1), vec2f(-1, -1), vec2f(1, 1), vec2f(-1, 1));
const LIGHT = vec3f(0.36, 0.80, 0.48);
const AMBIENT = 0.35;

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) position: vec3f,
    @location(1) size: vec3f,
    @location(2) color: vec3f,
) -> Corner {
    let face = index / 6;
    let side = select(-1.0, 1.0, face % 2 == 0);
    var face_corners = FACE;
    let point = face_corners[index % 6];
    // Mirroring one axis on the negative faces keeps their winding.
    let flat = vec3f(point.x * side, point.y, side);
    var corner = flat;
    var normal = vec3f(0, 0, side);
    if face / 2 == 1 { corner = flat.zxy; normal = normal.zxy; }
    if face / 2 == 2 { corner = flat.yzx; normal = normal.yzx; }

    var out: Corner;
    out.clip = camera.view_projection * vec4f(position + corner * size / 2, 1);
    out.color = color * (AMBIENT + (1 - AMBIENT) * max(dot(normal, normalize(LIGHT)), 0));
    return out;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    return vec4f(in.color, 1);
}
