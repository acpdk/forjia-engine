// Finds in the depth of what a room sees where each thing is. Put before the shaders that need it,
// which have it in `depths`.
// Pixels of a side, as in `reflections.rs`.
const SEEN = 256;

// Where a pixel of a side looks at, one metre in front, as in `reflections.rs`.
fn look(face: i32, pixel: vec2f) -> vec3f {
    let at = pixel / f32(SEEN) * 2 - 1;
    switch face {
        case 0: { return vec3f(-1, -at.y, -at.x); }
        case 1: { return vec3f(1, -at.y, at.x); }
        case 2: { return vec3f(-at.x, 1, at.y); }
        case 3: { return vec3f(-at.x, -1, -at.y); }
        case 4: { return vec3f(-at.x, -at.y, 1); }
        default: { return vec3f(at.x, -at.y, -1); }
    }
}

fn place_of(face: i32, pixel: vec2i) -> vec3f {
    let inside = clamp(pixel, vec2i(0), vec2i(SEEN - 1));
    let away = NEAR * FAR / (FAR - textureLoad(depths, inside, face, 0) * (FAR - NEAR));
    return look(face, vec2f(inside) + 0.5) * away;
}

fn normal_of(face: i32, at: vec2i) -> vec3f {
    // One at the edge takes that of the next, because it needs neighbours.
    let pixel = clamp(at, vec2i(1), vec2i(SEEN - 2));
    let place = place_of(face, pixel);
    // The neighbours that are nearer in depth, so that an edge does not tilt it.
    let left = place - place_of(face, pixel - vec2i(1, 0));
    let right = place_of(face, pixel + vec2i(1, 0)) - place;
    let above = place - place_of(face, pixel - vec2i(0, 1));
    let below = place_of(face, pixel + vec2i(0, 1)) - place;
    let across = select(right, left, dot(left, left) < dot(right, right));
    let down = select(below, above, dot(above, above) < dot(below, below));
    let normal = normalize(cross(across, down));
    return select(normal, -normal, dot(normal, place) > 0);
}

