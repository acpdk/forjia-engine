// What shiny surfaces reflect of the picture itself. From each one a ray goes over the depth of the
// picture until something is in front of it, and the light seen there takes the place of the one from
// the sky or the room. What is out of the picture or behind something is not there to be found.

// From the picture to the scene.
@group(1) @binding(0) var<uniform> to_scene: mat4x4f;
@group(1) @binding(1) var depths: texture_depth_2d;
@group(1) @binding(2) var light: texture_2d<f32>;
@group(1) @binding(3) var smoothing: sampler;
// Where the surface of each pixel looks and its roughness; 0 without any that shines.
@group(1) @binding(4) var surfaces: texture_2d<f32>;
// The share of what it reflects that reaches the camera.
@group(1) @binding(5) var shares: texture_2d<f32>;

// Places looked at along a ray, and how many times the last step is halved.
const STEPS = 48;
const HALVES = 5;
// Metres that a ray goes.
const LENGTH = 60.0;
// How far behind what is seen a ray may be found, in metres, and it still arrived at its surface.
// Further, it went by behind its edge.
const NEAR_SURFACE = 0.015;
// A rough surface reflects light from so many sides that a ray says nothing: from the first number
// on it counts less, and nothing at the second.
const ROUGH = vec2f(0.35, 0.6);
// A smaller share is not seen.
const LEAST_SHARE = 0.01;
const BLURS = 12;
// The widest blur, as a part of the height of the picture.
const WIDEST = 0.08;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

fn scene_at(seen: vec3f) -> vec3f {
    let place = to_scene * vec4f(seen, 1);
    return place.xyz / place.w;
}

fn uv_of(seen: vec2f) -> vec2f {
    return vec2f(seen.x, -seen.y) * 0.5 + 0.5;
}

fn depth_at(seen: vec2f) -> f32 {
    let size = vec2f(textureDimensions(depths));
    return textureLoad(depths, vec2i(clamp(uv_of(seen) * size, vec2f(0), size - 1)), 0);
}

// Another number from 0 to 1 for each pixel, and for each of the pictures that are joined.
fn chance(at: vec2f) -> f32 {
    let moved = at + view.style.zw * vec2f(textureDimensions(depths)) * 47;
    return fract(52.9829189 * fract(dot(moved, vec2f(0.06711056, 0.00583715))));
}

// How far along the ray from `start` to `end`, in the picture, something is; less than 0 when nothing.
fn hit(start: vec3f, end: vec3f, first: f32) -> f32 {
    var last = 0.0;
    for (var step = 0; step < STEPS; step++) {
        // More steps near the surface.
        let part = (f32(step) + first) / f32(STEPS);
        let along = part * sqrt(part);
        let at = mix(start, end, along);
        let depth = depth_at(at.xy);
        if at.z > depth && depth < 1 {
            // Between both places the ray went behind what is seen here, or it was already there.
            var out = last;
            var inside = along;
            for (var half = 0; half < HALVES; half++) {
                let middle = (out + inside) / 2;
                let place = mix(start, end, middle);
                if place.z > depth_at(place.xy) { inside = middle; } else { out = middle; }
            }
            let place = mix(start, end, inside);
            let front = metres_away(depth_at(place.xy));
            // One pixel shows several metres of a floor seen from its side.
            let pixel = vec2f(0, 2 / f32(textureDimensions(depths).y));
            let above = abs(metres_away(depth_at(place.xy + pixel)) - front);
            let below = abs(metres_away(depth_at(place.xy - pixel)) - front);
            let halved = metres_away(place.z) - metres_away(mix(start, end, out).z);
            let margin = NEAR_SURFACE + front * 0.002 + min(above, below) + abs(halved);
            if metres_away(place.z) - front < margin { return inside; }
        }
        last = along;
    }
    return -1.0;
}

// The light of the picture around a place of it.
fn blurred(at: vec2f, radius: f32, turn: f32) -> vec3f {
    let size = vec2f(textureDimensions(light));
    if radius < 0.75 { return textureSampleLevel(light, smoothing, at, 0).rgb; }
    var sum = vec4f(0);
    for (var index = 0; index < BLURS; index++) {
        let angle = (f32(index) * 0.381966 + turn) * 6.2831853;
        let away = sqrt((f32(index) + 0.5) / f32(BLURS)) * radius;
        let color = textureSampleLevel(light, smoothing, at + vec2f(cos(angle), sin(angle)) * away / size, 0).rgb;
        // One very bright pixel would leave its shape in the blur.
        let weight = 1 / (1 + max(color.r, max(color.g, color.b)));
        sum += vec4f(color, 1) * weight;
    }
    return sum.rgb / sum.a;
}

// The light of the picture with what shines.
@fragment
fn fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let at = vec2i(pixel.xy);
    let own = textureLoad(light, at, 0);
    let surface = textureLoad(surfaces, at, 0);
    let share = textureLoad(shares, at, 0).rgb;
    let counts = 1 - smoothstep(ROUGH.x, ROUGH.y, surface.w);
    if surface.w == 0 || max(share.r, max(share.g, share.b)) * counts < LEAST_SHARE { return own; }

    let size = vec2f(textureDimensions(depths));
    let part = pixel.xy / size * 2 - 1;
    let start = vec3f(part.x, -part.y, textureLoad(depths, at, 0));
    let place = scene_at(start);
    let away = metres_away(start.z);
    let toward_eye = normalize(view.eye.xyz - place * view.eye.w);
    let ray = reflect(-toward_eye, surface.xyz);
    // It starts a little out of the surface, more where a pixel covers more.
    let from_place = place + surface.xyz * (0.003 + away * 0.002);
    let begins = view.view_projection * vec4f(from_place, 1);
    let goes = view.view_projection * vec4f(ray, 0);
    // Not further than the camera.
    var far_end = LENGTH;
    if goes.w < 0 { far_end = min(far_end, (begins.w - NEAR * 2) / -goes.w); }
    if far_end <= 0 { return own; }
    let ends = begins + goes * far_end;
    let first = begins.xyz / begins.w;
    var last = ends.xyz / ends.w;
    // Nor out of the picture.
    let way = last - first;
    let edges = (select(vec2f(-1), vec2f(1), way.xy >= vec2f(0)) - first.xy)
        / select(way.xy, vec2f(0.000001), abs(way.xy) < vec2f(0.000001));
    last = first + way * clamp(min(edges.x, edges.y), 0, 1);

    let turn = chance(pixel.xy);
    let along = hit(first, last, turn);
    if along < 0 { return own; }
    let found = mix(first, last, along);
    let uv = uv_of(found.xy);
    let distance = distance(scene_at(found), place);
    let zoom = distance / select(1.0, metres_away(found.z), view.eye.w > 0);
    let height = zoom_of_picture() * size.y / 2;
    let radius = min(surface.w * surface.w * zoom * height, WIDEST * size.y);
    let seen = blurred(uv, radius, turn);

    // Less near the edges of the picture, where the next pixels would find nothing, and of what comes
    // from the side of the camera, whose back is what it would need.
    let edge = min(uv, 1 - uv);
    let inside = smoothstep(0.0, 0.08, edge.x) * smoothstep(0.0, 0.08, edge.y);
    let behind = 1 - smoothstep(0.3, 0.7, dot(ray, toward_eye));
    let near = reflected(place, ray, surface.w);
    let far = select(view.ambient.rgb, sky_from(ray, surface.w), view.ambient.w > 0);
    let known = near.rgb + far * (1 - near.a);
    return vec4f(max(own.rgb + (seen - known) * share * inside * behind * counts, vec3f(0)), own.a);
}

// How much larger than a metre a metre is seen from one away, for half the height of the picture.
fn zoom_of_picture() -> f32 {
    return length(transpose(view.view_projection)[1].xyz);
}
