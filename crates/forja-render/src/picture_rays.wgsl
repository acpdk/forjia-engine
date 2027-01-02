// Rays over the depth of the picture, until something is in front of them. A shader that uses this
// has `to_scene`, `depths`, `picture` and `smoothing`.

// Places looked at along a ray as long as the picture is high, the fewest along a shorter one, and
// how many times the last step is halved.
const STEPS = 48.0;
const FEWEST = 12.0;
const HALVES = 5;
// Metres that a ray goes.
const LENGTH = 60.0;
// How far behind what is seen a ray may be found, in metres, and it still arrived at its surface.
// Further, it went by behind its edge.
const NEAR_SURFACE = 0.015;
const BLURS = 12;
// The widest blur, as a part of the height of the picture.
const WIDEST = 0.08;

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
fn grain(at: vec2f) -> f32 {
    let moved = at + view.style.zw * vec2f(textureDimensions(depths)) * 47;
    return fract(52.9829189 * fract(dot(moved, vec2f(0.06711056, 0.00583715))));
}

// How much what hides a ray counts for what the ray finds behind it, which is not in the picture.
const HIDDEN = 0.6;

// How far along the ray from `start` to `end`, in the picture, something is, and how far it first goes
// behind something else; less than 0 when nothing.
fn hit(start: vec3f, end: vec3f, first: f32) -> vec2f {
    var last = 0.0;
    var hidden = -1.0;
    let size = vec2f(textureDimensions(depths));
    let long = length((end.xy - start.xy) * size) / (2 * size.y);
    let steps = ceil(clamp(long * STEPS, FEWEST, STEPS));
    for (var step = 0.0; step < steps; step += 1) {
        // More steps near the surface.
        let part = (step + first) / steps;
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
            if metres_away(place.z) - front < margin { return vec2f(inside, hidden); }
            if hidden < 0 { hidden = inside; }
        }
        last = along;
    }
    return vec2f(-1, hidden);
}

// The light of the picture around a place of it, as far as `radius` to each side and up.
fn blurred(at: vec2f, radius: vec2f, turn: f32) -> vec3f {
    let size = vec2f(textureDimensions(picture));
    if radius.y < 0.75 { return textureSampleLevel(picture, smoothing, at, 0).rgb; }
    var sum = vec4f(0);
    for (var index = 0; index < BLURS; index++) {
        let angle = (f32(index) * 0.381966 + turn) * 6.2831853;
        let away = sqrt((f32(index) + 0.5) / f32(BLURS)) * radius;
        let color = textureSampleLevel(picture, smoothing, at + vec2f(cos(angle), sin(angle)) * away / size, 0).rgb;
        // One very bright pixel would leave its shape in the blur.
        let weight = 1 / (1 + max(color.r, max(color.g, color.b)));
        sum += vec4f(color, 1) * weight;
    }
    return sum.rgb / sum.a;
}

// How much what the picture shows counts for a surface that reflects that share of the light. So little is
// not looked for: water seen from above looks the same with the sky alone.
fn counts_in_picture(share: f32) -> f32 {
    return smoothstep(0.022, 0.035, share);
}

// What a ray from a surface finds in the picture, and how much it counts. `normal` is where the
// surface looks, and `away` how many metres in front of the camera it is. What is blurred is `wide`
// for each part that it is high.
fn found_in_picture(pixel: vec4f, place: vec3f, away: f32, normal: vec3f, ray: vec3f, roughness: f32, wide: f32) -> vec4f {
    let size = vec2f(textureDimensions(depths));
    let toward_eye = normalize(view.eye.xyz - place * view.eye.w);
    // It starts a little out of the surface, more where a pixel covers more.
    let from_place = place + normal * (0.003 + away * 0.002);
    let begins = view.view_projection * vec4f(from_place, 1);
    let goes = view.view_projection * vec4f(ray, 0);
    // Not further than the camera.
    var far_end = LENGTH;
    if goes.w < 0 { far_end = min(far_end, (begins.w - NEAR * 2) / -goes.w); }
    if far_end <= 0 { return vec4f(0); }
    let ends = begins + goes * far_end;
    let first = begins.xyz / begins.w;
    var last = ends.xyz / ends.w;
    // Nor out of the picture.
    let way = last - first;
    let edges = (select(vec2f(-1), vec2f(1), way.xy >= vec2f(0)) - first.xy)
        / select(way.xy, vec2f(0.000001), abs(way.xy) < vec2f(0.000001));
    last = first + way * clamp(min(edges.x, edges.y), 0, 1);

    let turn = grain(pixel.xy);
    let ends_at = hit(first, last, turn);
    var along = ends_at.x;
    var found = vec3f(0);
    var counts = 1.0;
    if along < 0 {
        // Nothing stops it, so it goes on to the sky.
        if goes.w > 0 { found = vec3f(goes.xy / goes.w, 1); }
        let is_seen = goes.w > 0 && all(abs(found.xy) < vec2f(1)) && depth_at(found.xy) >= 1;
        if !is_seen {
            if ends_at.y < 0 { return vec4f(0); }
            along = ends_at.y;
            counts = HIDDEN;
        }
    }
    var zoom = 1.0;
    if along >= 0 {
        found = mix(first, last, along);
        zoom = distance(scene_at(found), place) / select(1.0, metres_away(found.z), view.eye.w > 0);
    }
    let uv = uv_of(found.xy);
    let height = zoom_of_picture() * size.y / 2;
    let radius = min(roughness * roughness * zoom * height, WIDEST * size.y);
    let seen = blurred(uv, vec2f(wide, 1) * radius, turn);

    // Less near the edges of the picture, where the next pixels would find nothing, and of what comes
    // from the side of the camera, whose back is what it would need.
    let edge = min(uv, 1 - uv);
    let inside = smoothstep(0.0, 0.08, edge.x) * smoothstep(0.0, 0.08, edge.y);
    let behind = 1 - smoothstep(0.3, 0.7, dot(ray, toward_eye));
    return vec4f(seen, inside * behind * counts);
}

// How much larger than a metre a metre is seen from one away, for half the height of the picture.
fn zoom_of_picture() -> f32 {
    return length(transpose(view.view_projection)[1].xyz);
}
