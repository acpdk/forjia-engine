// Put before every shader that draws things of the scene. `view.rs` writes the numbers.
struct View {
    view_projection: mat4x4f,
    // A place and 1, or a direction towards the camera and 0.
    eye: vec4f,
    // Where the camera is, and how much fog there is in a metre.
    place: vec4f,
    // Colour of the fog, and the share of a metre in which it gets thinner upwards.
    fog: vec4f,
    // The direction towards the sun, and 1 when images are moved to a whole pixel.
    sun: vec4f,
    // Its light, and how many of `shadow_maps` there are.
    sun_color: vec4f,
    ambient: vec4f,
    // From the scene to each shadow map, the finest first.
    shadow_maps: array<mat4x4f, 4>,
    // Metres that a pixel of each shadow map measures.
    shadow_pixels: vec4f,
}
@group(0) @binding(0) var<uniform> view: View;
// The four maps, two by two.
@group(0) @binding(1) var shadows: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

// Pixels of a side of each shadow map, as in `shadows.rs`.
const SHADOW_SIDE = 1024.0;
// Pixels at the edge of a map that are not used, because the smoothing reads the neighbours.
const SHADOW_MARGIN = 3.0;

// How much of the sun reaches a place whose surface looks at `normal`: 0 in the shadow, 1 outside.
fn sun_at(place: vec3f, normal: vec3f) -> f32 {
    for (var index = 0u; index < u32(view.sun_color.w); index++) {
        // Away from the surface, so that it does not shade itself.
        let raised = place + normal * view.shadow_pixels[index] * 1.5;
        let seen = (view.shadow_maps[index] * vec4f(raised, 1)).xyz;
        if any(abs(seen.xy) > vec2f(1 - 2 * SHADOW_MARGIN / SHADOW_SIDE)) { continue; }
        let corner = vec2f(f32(index % 2), f32(index / 2));
        let middle = (vec2f(seen.x, -seen.y) * 0.5 + 0.5 + corner) / 2;
        var light = 0.0;
        for (var x = -1; x <= 1; x++) {
            for (var y = -1; y <= 1; y++) {
                let at = middle + vec2f(f32(x), f32(y)) / (2 * SHADOW_SIDE);
                light += textureSampleCompareLevel(shadows, shadow_sampler, at, seen.z);
            }
        }
        return light / 9;
    }
    return 1.0;
}

// `color`, seen through the fog between `place` and the camera.
fn through_fog(color: vec3f, place: vec3f) -> vec3f {
    if view.place.w == 0 { return color; }
    let toward = view.place.xyz - place;
    // Without perspective the camera is a plane.
    let ray = select(view.eye.xyz * dot(toward, view.eye.xyz), toward, view.eye.w > 0);
    // The fog between two heights, which has an exact answer.
    let low = clamp(place.y * view.fog.w, -20, 20);
    let rise = clamp((place.y + ray.y) * view.fog.w, -20, 20) - low;
    let mean = select(exp(-low) * (1 - exp(-rise)) / rise, exp(-low - rise / 2), abs(rise) < 0.01);
    return mix(view.fog.rgb, color, exp(-view.place.w * length(ray) * mean));
}

// Light of the sun on a surface that looks at `normal`.
fn sun_on(place: vec3f, normal: vec3f) -> vec3f {
    let facing = dot(normal, view.sun.xyz);
    if facing <= 0 { return vec3f(0); }
    return view.sun_color.rgb * facing * sun_at(place, normal);
}
