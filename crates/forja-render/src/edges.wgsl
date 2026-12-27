// Smooths the steps at the edges of things in a finished picture, as FXAA 3.11 of NVIDIA: it finds
// where each step starts and ends, and mixes each pixel with its neighbour by its place in the step.

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;

// Least change of brightness that is an edge: in all, and as a part of the brightest pixel.
const LEAST = 0.0312;
const LEAST_SHARE = 0.125;
// How much a detail smaller than a pixel is smoothed.
const DETAIL = 0.75;
// Pixels that each step of the search advances: 48 in all to each side.
const STRIDES = array<f32, 12>(1, 1, 1, 1, 1, 2, 2, 3, 4, 8, 8, 16);

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
}

// One triangle that covers the whole target.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return Corner(vec4f(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1), corner);
}

// How bright it looks; the root is close to how the eye sees light.
fn brightness(at: vec2f) -> f32 {
    let light = textureSampleLevel(picture, smoothly, at, 0).rgb;
    return sqrt(dot(light, vec3f(0.2126, 0.7152, 0.0722)));
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let pixel = 1 / vec2f(textureDimensions(picture));
    var near: array<f32, 9>;
    for (var index = 0; index < 9; index++) {
        near[index] = brightness(in.at + vec2f(f32(index % 3 - 1), f32(index / 3 - 1)) * pixel);
    }
    let up = near[1];
    let left = near[3];
    let center = near[4];
    let right = near[5];
    let down = near[7];
    let most = max(center, max(max(up, down), max(left, right)));
    let range = most - min(center, min(min(up, down), min(left, right)));
    if range < max(LEAST, most * LEAST_SHARE) {
        return textureSampleLevel(picture, smoothly, in.at, 0);
    }

    // Details: how different the pixel is from what surrounds it.
    let corners = near[0] + near[2] + near[6] + near[8];
    let mean = (2 * (up + down + left + right) + corners) / 12;
    let odd = smoothstep(0, 1, saturate(abs(mean - center) / range));
    let detail = odd * odd * DETAIL;

    // Whether the edge is nearer to horizontal or to vertical, and on which side it is.
    let across_rows = abs(near[0] - 2 * left + near[6]) + 2 * abs(up - 2 * center + down)
        + abs(near[2] - 2 * right + near[8]);
    let across_columns = abs(near[0] - 2 * up + near[2]) + 2 * abs(left - 2 * center + right)
        + abs(near[6] - 2 * down + near[8]);
    let is_flat = across_rows >= across_columns;
    let before = select(left, up, is_flat);
    let after = select(right, down, is_flat);
    let is_before = abs(before - center) >= abs(after - center);
    let side = select(1.0, -1.0, is_before);
    let normal = select(vec2f(pixel.x, 0), vec2f(0, pixel.y), is_flat) * side;
    let along = select(vec2f(0, pixel.y), vec2f(pixel.x, 0), is_flat);

    // Walks along the edge, between its two rows of pixels, until it ends to each side.
    let other = select(after, before, is_before);
    let edge = (center + other) / 2;
    let enough = abs(other - center) / 4;
    let start = in.at + normal / 2;
    var far = vec2f(0);
    var change = vec2f(0);
    var is_end = vec2<bool>(false);
    for (var step = 0; step < 12 && !all(is_end); step++) {
        far += select(vec2f(STRIDES[step]), vec2f(0), is_end);
        if !is_end.x { change.x = brightness(start - along * far.x) - edge; }
        if !is_end.y { change.y = brightness(start + along * far.y) - edge; }
        is_end = abs(change) >= vec2f(enough);
    }

    // Only the half of the step that the edge crosses is mixed, more near its end.
    let nearest = select(change.y, change.x, far.x < far.y);
    let is_crossed = (nearest < 0) != (center < edge);
    let place = select(0.0, 0.5 - min(far.x, far.y) / (far.x + far.y), is_crossed);
    let mixed = in.at + normal * max(place, detail);
    return textureSampleLevel(picture, smoothly, mixed, 0);
}
