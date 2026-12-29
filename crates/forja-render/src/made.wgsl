// Goes after `model.wgsl` when a program says how the surface looks. `forja-made` writes the function
// `made_look`, which goes after this file.
const IS_MADE = true;

@group(1) @binding(11) var made_noises: texture_3d<f32>;
@group(1) @binding(12) var made_sampler: sampler;

struct MadeLook {
    // Where the surface looks, in the model.
    normal: vec3f,
    // How uneven it is inside a pixel, as the mean square of its slopes.
    uneven: f32,
    color: vec3f,
    roughness: f32,
    metal: f32,
}

// How wide a pixel is at the surface, in the metres of the model. It comes from the camera and not
// from the triangles, so that nothing changes when their number does.
fn pixel_width(in: Corner, normal: vec3f, scale: f32) -> f32 {
    let across = view.view_projection;
    let right = length(vec3f(across[0].x, across[1].x, across[2].x));
    let far = 1 / in.clip.w;
    // A room has 256 pixels, as in `reflections.rs`.
    let width = 2 * far / (right * select(view.air.z, 256.0, view.air.z == 0));
    let facing = abs(dot(normal, toward_eye(in.world)));
    return width * exp2(sharpness()) * clamp(inverseSqrt(max(facing, 0.01)), 1.0, 2.5) / scale;
}

fn from_srgb(color: vec3f) -> vec3f {
    let it = saturate(color);
    return select(pow((it + 0.055) / 1.055, vec3f(2.4)), it / 12.92, it <= vec3f(0.04045));
}

fn surface_made(in: Corner) -> Surface {
    let scale = length(in.row_x);
    let x = in.row_x / scale;
    let y = in.row_y / scale;
    let z = cross(x, y);
    let width = pixel_width(in, normalize(in.normal), scale);
    // From afar the corners already have all that can be seen, and the program is not asked.
    let cell = material.occlusion;
    let near = 1 - smoothstep(0.6, 1.0, width / cell);
    var normal = normalize(in.normal);
    var color = in.color.rgb;
    var roughness = in.uv.y;
    var metal = in.color.a;
    if near > 0 {
        let look = made_look(in.own, in.uv.x, width);
        let turned = vec3f(dot(x, look.normal), dot(y, look.normal), dot(z, look.normal));
        normal = normalize(mix(normal, turned, near));
        color = mix(color, from_srgb(look.color) * in.tint, near);
        // The relief that is too small to be seen makes the surface rougher.
        let alpha = look.roughness * look.roughness;
        let rough = sqrt(sqrt(saturate(alpha * alpha + min(look.uneven, 0.35))));
        roughness = mix(roughness, rough, near);
        metal = mix(metal, saturate(look.metal), near);
    }
    let base = vec4f(color, 1);
    return Surface(
        base,
        normal,
        clamp(roughness, MIN_ROUGHNESS, 1.0),
        base.rgb * (1 - metal),
        mix(vec3f(PLAIN_REFLECTION), base.rgb, metal),
        min(in.uv.x, contact_at(in.clip)));
}
