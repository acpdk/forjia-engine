// A material that sees what is behind, laid over the whole picture. It goes after `coat.wgsl`.

@vertex
fn vertex_film(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

@fragment
fn fragment_film(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let uv = clip.xy / vec2f(textureDimensions(picture));
    var plain: Surface;
    plain.color = textureLoad(picture, vec2i(clip.xy), 0).rgb;
    plain.opacity = 1;
    plain.cutoff = 0.5;
    plain.open = 1;
    plain.is_unlit = true;
    let world = scene_at(vec3f(vec2f(uv.x, 1 - uv.y) * 2 - 1, 0));
    plain.normal = toward_eye(world);
    let at = at_of(world, plain.normal, uv, 0);
    let found = surface(at, plain);
    return vec4f(max(found.color + found.glow, vec3f(0)), 1);
}
