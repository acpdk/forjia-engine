// What a surface reflects of the picture itself: nothing while the picture is being drawn. A material of
// the game that sees what is behind has its own in place of this file, in `through.wgsl`.
// Whether `mirrors.wgsl` adds what it reflects. It does not see what is see-through.
override IS_WAITING: bool = true;
fn from_picture(clip: vec4f, place: vec3f, normal: vec3f, mirror: vec3f, roughness: f32, share: vec3f) -> vec4f {
    return vec4f(0);
}
