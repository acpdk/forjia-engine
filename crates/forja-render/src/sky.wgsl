struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) toward: vec3f,
}

// One triangle that covers the whole picture, with the direction that each pixel looks at.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1;
    // The rows of the matrix are the right, the top and, with perspective, the front.
    let rows = transpose(view.view_projection);
    let right = rows[0].xyz / dot(rows[0].xyz, rows[0].xyz);
    let up = rows[1].xyz / dot(rows[1].xyz, rows[1].xyz);
    let toward = select(-view.eye.xyz, rows[3].xyz + right * corner.x + up * corner.y, view.eye.w > 0);
    return Corner(vec4f(corner, 0, 1), toward);
}

// Cosines of the angles where the edge of the sun starts and ends: about twice the real one.
const SUN_INSIDE = 0.99996;
const SUN_OUTSIDE = 0.99990;
// How much brighter the sun is than a white surface under it. The real one is much more.
const SUN_BRIGHTNESS = 40.0;

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let toward = normalize(in.toward);
    let disc = smoothstep(SUN_OUTSIDE, SUN_INSIDE, dot(toward, view.sun.xyz)) * step(0, toward.y);
    // A reflection already has the sun as a highlight.
    return vec4f(sky_from(toward, 0) + view.sun_color.rgb * disc * SUN_BRIGHTNESS * step(0, view.sky_ground.w), 1);
}
