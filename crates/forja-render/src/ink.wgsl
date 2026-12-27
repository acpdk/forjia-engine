// The dark line around things in a drawing, found in the depth of the picture.

@group(1) @binding(0) var depths: texture_depth_2d;

// How far one thing has to be behind another for a line between them: these metres, and this share
// of its distance to the camera.
const LEAST_GAP = 0.05;
const LEAST_SHARE = 0.01;
const DARKNESS = 0.85;
// Pixels in the height of the picture for each one of the width of a line.
const HEIGHT_OF_A_PIXEL = 540;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

fn depth_at(pixel: vec2i) -> f32 {
    return textureLoad(depths, clamp(pixel, vec2i(0), vec2i(textureDimensions(depths)) - 1), 0);
}

@fragment
fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(at.xy);
    let depth = depth_at(pixel);
    let away = metres_away(depth);
    let step = max(i32(textureDimensions(depths).y) / HEIGHT_OF_A_PIXEL, 1);
    let across = depth_at(pixel - vec2i(step, 0)) + depth_at(pixel + vec2i(step, 0));
    let down = depth_at(pixel - vec2i(0, step)) + depth_at(pixel + vec2i(0, step));
    // The depth of a flat surface changes the same in each pixel, however much it leans, so there
    // the middle of two neighbours is the depth of this one. The line is on the nearer thing.
    let behind = max(across, down) - depth;
    let gap = metres_away(min(behind, 1)) - away;
    let least = LEAST_GAP + LEAST_SHARE * away;
    let line = smoothstep(least, 2 * least, gap) * DARKNESS;
    // The fog hides it too.
    return vec4f(0, 0, 0, line * exp(-view.place.w * away));
}
