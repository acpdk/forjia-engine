// Takes the corners of a model to their place in the level. Every shader that draws models starts
// with this file, so that a shadow has the same pose as its model.

// The bones of every entity, one entity after another: three rows each.
@group(2) @binding(0) var<storage, read> bones: array<mat3x4f>;

// The ones that they had in the last picture.
@group(2) @binding(1) var<storage, read> last_bones: array<mat3x4f>;

// What the shapes of these triangles do, such as a smile: how many bones the model has, where what
// moves each corner starts and, after the last one, eight numbers for each corner that a shape moves.
// Only a 0 when they have no shapes.
@group(3) @binding(0) var<storage, read> shifts: array<u32>;

// Numbers that a shift takes in `shifts`.
const SHIFT_NUMBERS = 8u;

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

// What the shift at `at` adds to the position and the normal of a corner, and its shape.
struct Shift {
    position: vec3f,
    normal: vec3f,
    shape: u32,
}

fn shift_at(at: u32) -> Shift {
    let normal_and_shape = shifts[at + 4];
    let z = unpack2x16snorm(normal_and_shape).x;
    return Shift(
        bitcast<vec3f>(vec3u(shifts[at], shifts[at + 1], shifts[at + 2])),
        vec3f(unpack2x16snorm(shifts[at + 3]), z) * 2,
        normal_and_shape >> 16);
}

// Where the shifts of a corner start and end; both are the same without any.
fn shifts_of(corner: u32) -> vec2u {
    if shifts[0] == 0 { return vec2u(0); }
    return vec2u(shifts[corner + 1], shifts[corner + 2]);
}

// Where the weights of the shapes start in `bones`: after the bones of their entity, in the order of
// its numbers.
fn weight_place(first_bone: u32, shape: u32) -> vec3u {
    return vec3u(first_bone + shifts[0] + shape / 12, shape % 12 / 4, shape % 4);
}

// Moves a corner and its normal as the shapes that are seen say.
fn shape(position: ptr<function, vec3f>, normal: ptr<function, vec3f>, corner: u32, first_bone: u32) {
    let places = shifts_of(corner);
    for (var at = places.x; at < places.y; at += SHIFT_NUMBERS) {
        let shift = shift_at(at);
        let place = weight_place(first_bone, shift.shape);
        let weight = bones[place.x][place.y][place.z];
        *position += shift.position * weight;
        *normal += shift.normal * weight;
    }
    if places.x < places.y { *normal = normalize(*normal); }
}

// How much the shapes that are seen stretch the surface around a corner along each axis of the model, below 0
// where they press it, and along each two of them.
struct Strain {
    along: vec3f,
    between: vec3f,
}

fn strain_of(corner: u32, first_bone: u32) -> Strain {
    var strain = Strain(vec3f(0), vec3f(0));
    let places = shifts_of(corner);
    for (var at = places.x; at < places.y; at += SHIFT_NUMBERS) {
        let place = weight_place(first_bone, shifts[at + 4] >> 16);
        let weight = bones[place.x][place.y][place.z];
        let low = unpack2x16snorm(shifts[at + 5]);
        let middle = unpack2x16snorm(shifts[at + 6]);
        let high = unpack2x16snorm(shifts[at + 7]);
        strain.along += vec3f(low, middle.x) * weight;
        strain.between += vec3f(middle.y, high) * weight;
    }
    return strain;
}

// Where a corner was in the last picture before its bones moved it.
fn last_shape(position: vec3f, corner: u32, first_bone: u32) -> vec3f {
    var shaped = position;
    let places = shifts_of(corner);
    for (var at = places.x; at < places.y; at += SHIFT_NUMBERS) {
        let shift = shift_at(at);
        let place = weight_place(first_bone, shift.shape);
        shaped += shift.position * last_bones[place.x][place.y][place.z];
    }
    return shaped;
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
