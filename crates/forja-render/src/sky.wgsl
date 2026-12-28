struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) toward: vec3f,
    @location(1) start: vec3f,
}

// One triangle that covers the whole picture, with the direction that each pixel looks at.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1;
    let column = column_at(corner);
    // As far as the picture is flat, so that it is right between the corners.
    let front = transpose(view.view_projection)[3].xyz;
    let far = select(1.0, dot(column.toward, front), view.eye.w > 0);
    return Corner(vec4f(corner, 0, 1), column.toward / far, column.start);
}

// Cosines of the angles where the edge of the sun starts and ends: about twice the real one.
const SUN_INSIDE = 0.99996;
const SUN_OUTSIDE = 0.99990;
// How much brighter the sun is than a white surface under it. The real one is much more.
const SUN_BRIGHTNESS = 40.0;

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let toward = normalize(in.toward);
    var light = sky_from(toward, 0);
    // The background is of one colour, and a reflection already has the sun as a highlight.
    if view.ambient.w > 0 && view.sky_ground.w >= 0 {
        let disc = smoothstep(SUN_OUTSIDE, SUN_INSIDE, dot(toward, view.sun.xyz)) * step(0, toward.y);
        light += view.sun_color.rgb * disc * SUN_BRIGHTNESS;
    }
    if view.air.x > 0 { light = through_fog(light, in.start + toward * FAR); }
    return vec4f(light, 1);
}
