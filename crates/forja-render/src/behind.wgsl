// What the picture has behind a surface that is drawn over it, and the sky that such a surface reflects.
// Put after `picture_rays.wgsl`, with the same names.

// The light of the picture at a place of the scene behind the surface, and that place.
struct Behind {
    color: vec3f,
    place: vec3f,
    is_sky: bool,
}

fn behind_at(uv: vec2f) -> Behind {
    let seen = vec2f(uv.x, 1 - uv.y) * 2 - 1;
    let depth = depth_at(seen);
    let color = textureSampleLevel(picture, smoothing, uv, 0).rgb;
    return Behind(color, scene_at(vec3f(seen, depth)), depth >= 1);
}

fn picture_at(place: vec3f) -> vec2f {
    let clip = view.view_projection * vec4f(place, 1);
    return uv_of(clip.xy / max(clip.w, 0.0001));
}

// The sky that is seen from a place, behind the fog on the way to it.
fn sky_behind_fog(place: vec3f, toward: vec3f, roughness: f32) -> vec3f {
    let sky = mirrored_sky(place, toward, roughness);
    // Only the fog with light covers the sky, as in `sky.wgsl`.
    if view.place.w == 0 || view.air.x <= 0 { return sky; }
    // The light of the fog is known where the camera looks, so it is the one there that is closest.
    let ahead = view.place.xyz + toward * view.air.y;
    let seen = seen_through(place, toward * FAR);
    return mix(color_of_fog(ahead, toward * view.air.y), sky, seen);
}
