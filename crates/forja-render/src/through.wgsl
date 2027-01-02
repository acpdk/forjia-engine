// What a material that sees what is behind reads. It goes after `picture_rays.wgsl` and `behind.wgsl`.

// From the picture to the scene.
@group(2) @binding(0) var<uniform> to_scene: mat4x4f;
// The picture and its depth before this thing.
@group(2) @binding(1) var depths: texture_depth_2d;
@group(2) @binding(2) var picture: texture_2d<f32>;
@group(2) @binding(3) var smoothing: sampler;

// The picture is there already, so what it reflects is looked for in it.
override IS_WAITING: bool = false;
fn from_picture(clip: vec4f, place: vec3f, normal: vec3f, mirror: vec3f, roughness: f32, share: vec3f) -> vec4f {
    let counts = counts_in_picture(max(share.r, max(share.g, share.b)));
    if counts <= 0 { return vec4f(0); }
    let to_eye = max(dot(normal, toward_eye(place)), 0.02);
    let found = found_in_picture(clip, place, metres_away(clip.z), normal, mirror, roughness, to_eye);
    return vec4f(found.rgb, found.a * counts);
}

// Metres in front of the camera of what the picture has there.
fn away_at(uv: vec2f) -> f32 {
    return metres_away(depth_at(vec2f(uv.x, 1 - uv.y) * 2 - 1));
}

// The size of a pixel of the picture, where all of it measures 1.
fn pixel_size() -> vec2f {
    return 1 / vec2f(textureDimensions(picture));
}
