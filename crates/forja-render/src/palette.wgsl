struct Color {
    // In Oklab, where the distance between two colours is how different they look.
    look: vec4f,
    // Red, green and blue of sRGB, from 0 to 1.
    bytes: vec4f,
}
struct Palette {
    colors: array<Color, 256>,
    count: vec4u,
}
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> palette: Palette;

// One triangle that covers the whole picture.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    return vec4f(corner * 4 - 1, 0, 1);
}

// The same as `oklab` in palette.rs.
fn oklab(color: vec3f) -> vec3f {
    let cones = color * mat3x3f(
        0.4122214708, 0.5363325363, 0.0514459929,
        0.2119034982, 0.6806995451, 0.1073969566,
        0.0883024619, 0.2817188376, 0.6299787005,
    );
    return pow(max(cones, vec3f(0)), vec3f(1.0 / 3.0)) * mat3x3f(
        0.2104542553, 0.7936177850, -0.0040720468,
        1.9779984951, -2.4285922050, 0.4505937099,
        0.0259040371, 0.7827717662, -0.8086757660,
    );
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let look = oklab(textureLoad(picture, vec2u(position.xy), 0).rgb);
    var nearest = 0u;
    var least = 1000.0;
    for (var index = 0u; index < palette.count.x; index++) {
        let difference = look - palette.colors[index].look.xyz;
        let distance = dot(difference, difference);
        if distance < least {
            least = distance;
            nearest = index;
        }
    }
    return vec4f(palette.colors[nearest].bytes.rgb, 1);
}
