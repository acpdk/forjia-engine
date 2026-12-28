// Where each pixel of what moves was in the last picture. Put before the shaders of what may move.

// The rows that take a point of the scene to where it was with its thing.
struct Step {
    @location(11) row_x: vec4f,
    @location(12) row_y: vec4f,
    @location(13) row_z: vec4f,
}

struct Moved {
    // Exactly the one of the picture, because only what is seen there counts.
    @builtin(position) @invariant clip: vec4f,
    @location(0) now: vec4f,
    @location(1) before: vec4f,
}

fn moved_from(clip: vec4f, world: vec3f, step: Step) -> Moved {
    let place = vec4f(world, 1) * mat3x4f(step.row_x, step.row_y, step.row_z);
    return Moved(clip, clip, view.last * vec4f(place, 1));
}

// How far it was, as a part of the picture to the right and down; how many metres from the camera;
// and 1.
@fragment
fn moved(in: Moved) -> @location(0) vec4f {
    let step = (in.before.xy / in.before.w - in.now.xy / in.now.w) * vec2f(0.5, -0.5);
    return vec4f(step + view.style.zw, metres_away(in.before.z / in.before.w), 1);
}
