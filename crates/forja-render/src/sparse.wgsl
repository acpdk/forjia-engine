// EXPERIMENT. Light computed with a quarter of the pixels, put on surfaces drawn with all of them.
@group(0) @binding(0) var light: texture_2d<f32>;
@group(0) @binding(1) var half_depths: texture_depth_2d;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var normals: texture_2d<f32>;
@group(0) @binding(4) var shares: texture_2d<f32>;

const NEAR = 0.1;
const FAR = 1000.0;
const LEAST = 0.02;

fn metres(depth: f32) -> f32 { return NEAR * FAR / (FAR - depth * (FAR - NEAR)); }

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

fn share_at(pixel: vec2i) -> vec3f {
    let share = textureLoad(shares, pixel, 0);
    return select(vec3f(1), max(share.rgb, vec3f(LEAST)), share.a > 0);
}

// The light without the colour of the surface, and how far it is.
@fragment
fn apart(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(at.xy);
    let last = vec2i(textureDimensions(depths)) - 1;
    let own = metres(textureLoad(half_depths, pixel, 0));
    var sum = vec4f(0);
    for (var index = 0; index < 4; index++) {
        let place = min(pixel * 2 + vec2i(index & 1, index >> 1), last);
        let away = metres(textureLoad(depths, place, 0));
        sum += vec4f(share_at(place), 1) * (0.0001 + exp(-abs(away - own) / (own * 0.01)));
    }
    return vec4f(textureLoad(light, pixel, 0).rgb * sum.a / sum.rgb, own);
}

@fragment
fn join(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(clip.xy);
    let size = vec2i(textureDimensions(depths));
    let small = vec2i(textureDimensions(light));
    if size.x == small.x { return vec4f(textureLoad(light, pixel, 0).rgb * share_at(pixel), 1); }
    let own = metres(textureLoad(depths, pixel, 0));
    let normal = textureLoad(normals, pixel, 0).xyz;
    // How much the distance changes from a pixel to the next on the same surface.
    let l = abs(metres(textureLoad(depths, max(pixel - vec2i(1, 0), vec2i(0)), 0)) - own);
    let r = abs(metres(textureLoad(depths, min(pixel + vec2i(1, 0), size - 1), 0)) - own);
    let u = abs(metres(textureLoad(depths, max(pixel - vec2i(0, 1), vec2i(0)), 0)) - own);
    let d = abs(metres(textureLoad(depths, min(pixel + vec2i(0, 1), size - 1), 0)) - own);
    let slope = min(l, r) + min(u, d);
    let at = clip.xy / 2 - 0.5;
    let start = vec2i(floor(at));
    let part = fract(at);
    var sum = vec4f(0);
    for (var index = 0; index < 4; index++) {
        let step = vec2i(index & 1, index >> 1);
        let place = clamp(start + step, vec2i(0), small - 1);
        let found = textureLoad(light, place, 0);
        let away = abs(vec2f(step) - part);
        // A smooth curve over 4 x 4 places, sharper than a straight mix of 4.
        let near = (1.02 - away.x) * (1.02 - away.y);
        let beside = textureLoad(normals, clamp(place * 2 + vec2i(part * 2), vec2i(0), size - 1), 0).xyz;
        let alike = select(1.0, pow(max(dot(beside, normal), 0.0), 8.0), dot(normal, normal) > 0.5);
        let deep = exp(-abs(found.a - own) / (own * 0.004 + slope * 2.0));
        sum += vec4f(found.rgb, 1) * near * (deep * alike + 0.00001 * exp(-abs(found.a - own) / own));
    }
    return vec4f(sum.rgb / sum.a * share_at(pixel), 1);
}
