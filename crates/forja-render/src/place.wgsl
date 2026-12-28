// Takes the corners of a model to their place in the level. Every shader that draws models starts
// with this file, so that a shadow has the same pose as its model.

// The bones of every entity, one entity after another: three rows each.
@group(2) @binding(0) var<storage, read> bones: array<mat3x4f>;

// The ones that they had in the last picture.
@group(2) @binding(1) var<storage, read> last_bones: array<mat3x4f>;

struct Place {
    @location(4) row_x: vec4f,
    @location(5) row_y: vec4f,
    @location(6) row_z: vec4f,
    @location(7) tint: vec4f,
    // Where the bones of the entity start in `bones`.
    @location(8) first_bone: u32,
}

// The bones that a corner follows and how much.
struct Hold {
    @location(9) bones: vec4u,
    @location(10) weights: vec4f,
}

fn rows_of(place: Place) -> mat3x4f {
    return mat3x4f(place.row_x, place.row_y, place.row_z);
}

// The rows that move a corner to its pose in the model.
fn pose_of(hold: Hold, first_bone: u32) -> mat3x4f {
    let at = hold.bones + first_bone;
    return bones[at.x] * hold.weights.x + bones[at.y] * hold.weights.y
        + bones[at.z] * hold.weights.z + bones[at.w] * hold.weights.w;
}

// Turns a normal with its surface, also when the scale is uneven or mirrored.
fn turn_normal(normal: vec3f, rows: mat3x4f) -> vec3f {
    let across = mat3x3f(
        cross(rows[1].xyz, rows[2].xyz),
        cross(rows[2].xyz, rows[0].xyz),
        cross(rows[0].xyz, rows[1].xyz));
    let side = select(-1.0, 1.0, dot(rows[0].xyz, across[0]) >= 0);
    return normal * across * side;
}
