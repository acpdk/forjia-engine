// What the graphics card chooses between, for the shaders that choose and those that draw.

// Some triangles of a mesh.
struct Cluster {
    // The middle and half the size of the box around them, in the model.
    middle: vec3f,
    // Where its indices begin.
    first: u32,
    half: vec3f,
    corners: u32,
    // The balls around the parts of the steps that made it and that take its place, and how wrong
    // each one is. The second is less than 0 when nothing takes its place.
    made: vec4f,
    replaced: vec4f,
    mistakes: vec4f,
}

// A mesh in some places. Each pair is one of its clusters in one of them.
struct Batch {
    first_place: u32,
    clusters: u32,
    first_pair: u32,
    pairs: u32,
    // Where the numbers of its two draws begin.
    draws: u32,
    // 1 for the second draw, whose pairs go from the end of its places in the list to the beginning.
    is_second: u32,
    // Metres that the material of the game may take a corner from its place.
    reach: f32,
}

// Numbers of a place in the buffer: three rows, a colour and the first bone.
const PLACE_NUMBERS = 17u;
