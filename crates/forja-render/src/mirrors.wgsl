// What shiny surfaces reflect of the picture itself. From each one a ray goes over the depth of the
// picture until something is in front of it, and the light seen there takes the place of the one from
// the sky or the room. What is out of the picture or behind something is not there to be found.

// From the picture to the scene.
@group(1) @binding(0) var<uniform> to_scene: mat4x4f;
@group(1) @binding(1) var depths: texture_depth_2d;
@group(1) @binding(2) var picture: texture_2d<f32>;
@group(1) @binding(3) var smoothing: sampler;
// Where the surface of each pixel looks and its roughness; 0 without any that shines.
@group(1) @binding(4) var surfaces: texture_2d<f32>;
// The share of what it reflects that reaches the camera.
@group(1) @binding(5) var shares: texture_2d<f32>;

// A rough surface reflects light from so many sides that a ray says nothing: from the first number
// on it counts less, and nothing at the second.
const ROUGH = vec2f(0.35, 0.6);
// A smaller share is not seen.
const LEAST_SHARE = 0.01;
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// The light of the picture with what shines.
@fragment
fn fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let at = vec2i(pixel.xy);
    let own = textureLoad(picture, at, 0);
    let surface = textureLoad(surfaces, at, 0);
    let share = textureLoad(shares, at, 0).rgb;
    let counts = 1 - smoothstep(ROUGH.x, ROUGH.y, surface.w);
    if surface.w == 0 || max(share.r, max(share.g, share.b)) * counts < LEAST_SHARE { return own; }

    let size = vec2f(textureDimensions(depths));
    let part = pixel.xy / size * 2 - 1;
    let start = vec3f(part.x, -part.y, textureLoad(depths, at, 0));
    let place = scene_at(start);
    let toward_eye = normalize(view.eye.xyz - place * view.eye.w);
    let ray = reflect(-toward_eye, surface.xyz);
    let found = found_in_picture(pixel, place, metres_away(start.z), surface.xyz, ray, surface.w, 1);
    let near = reflected(place, ray, surface.w);
    // As `surface.wgsl` found it, because this takes its place.
    let far = mirrored_with(arriving_twice(place, surface.xyz, ray).other, ray, surface.w);
    let known = near.rgb + far * (1 - near.a);
    return vec4f(max(own.rgb + (found.rgb - known) * share * found.a * counts, vec3f(0)), own.a);
}

