// What a material that sees what is behind reads. It goes after `picture_rays.wgsl` and `behind.wgsl`.

// From the picture to the scene.
@group(2) @binding(0) var<uniform> to_scene: mat4x4f;
// The picture and its depth before this thing.
@group(2) @binding(1) var depths: texture_depth_2d;
@group(2) @binding(2) var picture: texture_2d<f32>;
@group(2) @binding(3) var smoothing: sampler;

// The picture is there already, so what it reflects is looked for in it.
fn from_picture(clip: vec4f, place: vec3f, normal: vec3f, mirror: vec3f, roughness: f32) -> vec4f {
    let to_eye = max(dot(normal, toward_eye(place)), 0.02);
    return found_in_picture(clip, place, metres_away(clip.z), normal, mirror, roughness, to_eye);
}
