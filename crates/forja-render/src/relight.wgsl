// Adds to what a room sees the light that its things send to each other.
@group(1) @binding(0) var sides: texture_2d_array<f32>;
@group(1) @binding(1) var shares: texture_2d_array<f32>;
@group(1) @binding(2) var depths: texture_depth_2d_array;

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) face: i32,
}

// One triangle that covers a side.
@vertex
fn vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) face: u32) -> Corner {
    return Corner(vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1), i32(face));
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let pixel = vec2i(in.clip.xy);
    let light = textureLoad(sides, pixel, in.face, 0).rgb;
    if textureLoad(depths, pixel, in.face, 0) >= 1 { return vec4f(light, 1); }
    let place = rooms[0].middle.xyz + place_of(in.face, pixel);
    let arrives = bounced(place, normal_of(in.face, pixel)).rgb;
    return vec4f(light + textureLoad(shares, pixel, in.face, 0).rgb * arrives, 1);
}
