// What shiny surfaces reflect: a ray of each one goes through the light copy of the scene in
// `small_world.wgsl`. Where the picture shows what it finds, it takes the light seen there, which is finer.

// From the picture to the scene.
@group(1) @binding(0) var<uniform> to_scene: mat4x4f;
@group(1) @binding(1) var depths: texture_depth_2d;
@group(1) @binding(2) var picture: texture_2d<f32>;
@group(1) @binding(3) var smoothing: sampler;
// Where the surface of each pixel looks and its roughness; 0 without any that shines.
@group(1) @binding(4) var surfaces: texture_2d<f32>;
// The share of what it reflects that reaches the camera.
@group(1) @binding(5) var shares: texture_2d<f32>;
// What `trace` found.
@group(1) @binding(6) var from_rays: texture_2d<f32>;
@group(1) @binding(7) var ways: texture_2d<f32>;

// A smaller share is not seen.
const LEAST_SHARE = 0.01;
// Rougher than this a pixel also reads what its neighbours found.
const SHARP = 0.09;
const NEIGHBOURS = 16;
// As a part of the height of the picture.
const WIDEST_SHARE = 0.03;
// Brighter light in the picture, from one ray alone of a rough surface, would be a dot.
const BRIGHTEST = 8.0;
// The cosine of what looks away from the camera. The copy does not know it exactly.
const AWAY = -0.2;
// What sends on a smaller share, or is rougher, sends no ray of its own.
const LEAST_SENT = 0.06;
const ROUGH_COPY = 0.35;
// Metres where something may stop the sun.
const SUN_REACH = 200.0;
// What reflects more is looked for in the copy again.
const MIRROR = 0.12;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

fn place_of(at: vec2i) -> vec3f {
    let part = (vec2f(at) + 0.5) / vec2f(textureDimensions(depths)) * 2 - 1;
    return scene_at(vec3f(part.x, -part.y, textureLoad(depths, at, 0)));
}

// How much the reflection of a pixel is looked for.
fn counts_at(at: vec2i, roughness: f32) -> f32 {
    let share = textureLoad(shares, at, 0).rgb;
    let counts = mirrored_part(roughness);
    if roughness == 0 || max(share.r, max(share.g, share.b)) * counts < LEAST_SHARE { return 0.0; }
    return counts;
}

// Two numbers from 0 to 1 for each pixel. In each of the pictures that are joined they move as its edges do,
// which fills the square evenly.
fn chances(at: vec2f) -> vec2f {
    let size = vec2f(textureDimensions(depths));
    let ways = vec2f(0.06711056, 0.00583715);
    let noise = fract(52.9829189 * fract(vec2f(dot(at, ways), dot(at.yx + 47, ways))));
    return fract(noise + view.style.zw * size / 2);
}

// One of the tiny mirrors of a rough surface that `eye` sees, as Eric Heitz chooses it (JCGT 2018).
fn tiny_mirror(eye: vec3f, normal: vec3f, roughness: f32, chance: vec2f) -> vec3f {
    let a = roughness * roughness;
    let side = normalize(cross(select(vec3f(0, 1, 0), vec3f(1, 0, 0), abs(normal.y) > 0.9), normal));
    let up = cross(normal, side);
    let local = vec3f(dot(eye, side), dot(eye, up), dot(eye, normal));
    let wide = normalize(vec3f(local.xy * a, max(local.z, 0.001)));
    let flat = dot(wide.xy, wide.xy);
    let first = select(vec3f(1, 0, 0), vec3f(-wide.y, wide.x, 0) / sqrt(max(flat, 1e-9)), flat > 1e-7);
    let second = cross(wide, first);
    // Its farthest tenth makes most of the noise and little of the light.
    let out = sqrt(chance.x * 0.9);
    let turn = 6.2831853 * chance.y;
    let x = out * cos(turn);
    let half_seen = 0.5 * (1 + wide.z);
    let y = (1 - half_seen) * sqrt(max(1 - x * x, 0)) + half_seen * out * sin(turn);
    let tiny = first * x + second * y + wide * sqrt(max(1 - x * x - y * y, 0));
    let found = normalize(vec3f(tiny.xy * a, max(tiny.z, 0)));
    return side * found.x + up * found.y + normal * found.z;
}

// Whether much of the light seen there is what it reflects, which the picture does not have yet.
fn is_mirror_at(seen: vec2f) -> bool {
    let at = vec2i(uv_of(seen) * vec2f(textureDimensions(depths)));
    let looks = textureLoad(surfaces, at, 0).w;
    if looks == 0 || looks > TOO_ROUGH.y { return false; }
    let share = textureLoad(shares, at, 0).rgb;
    return max(share.r, max(share.g, share.b)) > MIRROR;
}

// What stops a ray in the picture itself, which also has what is flat and the copy does not
// know: its light and how far it is, or -1.
fn flat_along(pixel: vec2f, start: vec3f, toward: vec3f) -> vec4f {
    let nothing = vec4f(0, 0, 0, -1);
    let begins = view.view_projection * vec4f(start, 1);
    let goes = view.view_projection * vec4f(toward, 0);
    var end = LENGTH;
    if goes.w < 0 { end = min(end, (begins.w - NEAR * 2) / -goes.w); }
    if end <= 0 { return nothing; }
    let ends = begins + goes * end;
    let first = begins.xyz / begins.w;
    let way = ends.xyz / ends.w - first;
    let edges = (select(vec2f(-1), vec2f(1), way.xy >= vec2f(0)) - first.xy)
        / select(way.xy, vec2f(0.000001), abs(way.xy) < vec2f(0.000001));
    let last = first + way * clamp(min(edges.x, edges.y), 0, 1);
    let along = hit(first, last, grain(pixel), steps_of(first, last)).x;
    if along < 0 { return nothing; }
    let seen = mix(first, last, along);
    if is_mirror_at(seen.xy) { return nothing; }
    let light = textureSampleLevel(picture, smoothing, uv_of(seen.xy), 0).rgb;
    return vec4f(light, distance(scene_at(seen), start));
}

// The light of the picture at a place of the scene, if it is seen there.
fn shown_at(place: vec3f) -> vec4f {
    let clip = view.view_projection * vec4f(place, 1);
    if clip.w <= NEAR { return vec4f(0); }
    let seen = clip.xyz / clip.w;
    if any(abs(seen.xy) > vec2f(0.995)) { return vec4f(0); }
    let away = metres_away(seen.z);
    if abs(metres_away(depth_at(seen.xy)) - away) > 0.02 + away * 0.006 { return vec4f(0); }
    if is_mirror_at(seen.xy) { return vec4f(0); }
    return vec4f(textureSampleLevel(picture, smoothing, uv_of(seen.xy), 0).rgb, 1);
}

// Where the ray of a pixel goes. Rough surfaces send each pixel to another side.
fn way_of(at: vec2i, eye: vec3f, surface: vec4f) -> vec3f {
    let ray = reflect(-eye, surface.xyz);
    if surface.w <= SHARP { return ray; }
    let toward = reflect(-eye, tiny_mirror(eye, surface.xyz, surface.w, chances(vec2f(at) + 0.5)));
    return select(ray, toward, dot(toward, surface.xyz) > 0.01);
}

// How many of the tiny mirrors look at a direction whose cosine with the surface is `facing`: GGX.
fn many_look(facing: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let rest = facing * facing * (a * a - 1) + 1;
    return a * a / (rest * rest);
}

struct Traced {
    // The light that a ray found and how far, or -1 without a ray.
    @location(0) found: vec4f,
    // Where the ray went, and how many of the tiny mirrors look there.
    @location(1) way: vec4f,
}

// The light that arrives from the end of `ray` through the fog. The cells of the lit one only know what is
// before the camera, so elsewhere the sky lights it.
fn through_fog_along(light: vec3f, start: vec3f, ray: vec3f) -> vec3f {
    if view.place.w == 0 { return light; }
    var fog = view.fog.rgb;
    if view.air.x > 0 { fog *= sky_or_ambient(ray, 1); } else { fog = color_of_fog(start, ray); }
    return mix(fog, light, seen_through(start, ray));
}

// The light that a ray of the picture finds in the whole scene, and how far. What is almost a mirror sends it on
// once, and each place may need a ray toward the sun. The compiler of Direct3D copies every function where it is
// called, and gives up when the search in the copy of the scene is there five times, so one loop sends them
// all. Nor does it take `return` in it.
fn light_along(first_start: vec3f, first_toward: vec3f, away: f32, first_roughness: f32) -> vec4f {
    var start = first_start;
    var toward = first_toward;
    var roughness = first_roughness;
    var share = vec3f(1);
    var light = vec3f(0);
    var far = FAR;
    // Places found until now.
    var places = 0;
    // The light of the sun that waits for its ray, and whether another place is looked for.
    var is_waiting = false;
    var sunlight = vec3f(0);
    var goes_on = true;
    var shaded = vec3f(0);
    // The picture already has the fog before the camera, and `sky.wgsl` says whether the sky has it.
    var has_fog = true;
    for (var step = 0; step < 4; step++) {
        let found = cross_world(select(start, shaded, is_waiting), select(toward, view.sun.xyz, is_waiting),
            select(FAR, SUN_REACH, is_waiting), is_waiting);
        if is_waiting {
            if found.thing < 0 { light += sunlight; }
            is_waiting = false;
            if goes_on { continue; }
            break;
        }
        places++;
        let is_first = places == 1;
        if is_first { far = found.far; }
        if found.thing < 0 {
            light += share * sky_or_ambient(toward, 0);
            if is_first { has_fog = view.air.x > 0; }
            break;
        }
        var wide = found.far * (0.01 + roughness * roughness);
        if is_first {
            // How wide what a pixel reflects is there.
            let angle = 2 / (zoom_of_picture() * f32(textureDimensions(depths).y));
            wide = (away + far) * angle + far * roughness * roughness * 0.5;
        }
        let small = small_surface(found, start, toward, wide);
        // The picture shows the other side of what looks away from the camera.
        if is_first && dot(small.normal, normalize(view.eye.xyz - small.place * view.eye.w)) > AWAY {
            let shown = shown_at(small.place);
            if shown.a > 0 {
                light = shown.rgb;
                has_fog = false;
                break;
            }
        }
        light += share * matt_light(small, toward);
        sunlight = share * sunlight_on(small, toward);
        if any(sunlight > vec3f(0)) {
            let reaches = small_sun(small.place, small.normal);
            is_waiting = reaches < 0;
            light += sunlight * max(reaches, 0);
        }
        shaded = small.place + small.normal * 0.01;
        share *= small_share(small, toward);
        let ray = reflect(toward, small.normal);
        goes_on = !small.is_unlit && max(share.r, max(share.g, share.b)) >= LEAST_SENT;
        if goes_on && (!is_first || small.roughness > ROUGH_COPY) {
            // No more rays: without this, metal would be black.
            light += share * mirrored_sky(small.place, ray, small.roughness);
            goes_on = false;
        }
        start = shaded;
        toward = ray;
        roughness = small.roughness;
        if !goes_on && !is_waiting { break; }
    }
    if has_fog { light = through_fog_along(light, first_start, first_toward * far); }
    return vec4f(light, far);
}

// A place a little out of its surface, more where a pixel covers more.
fn out_of(place: vec3f, normal: vec3f, away: f32) -> vec3f {
    return place + normal * (0.003 + away * 0.002);
}

fn bounded(light: vec3f, roughness: f32) -> vec3f {
    if roughness <= SHARP { return light; }
    let most = max(light.r, max(light.g, light.b)) * view.mirrors.y;
    return light * min(1, BRIGHTEST / max(most, 0.0001));
}

@fragment
fn trace(@builtin(position) pixel: vec4f) -> Traced {
    let at = vec2i(pixel.xy);
    let surface = textureLoad(surfaces, at, 0);
    if counts_at(at, surface.w) == 0 { return Traced(vec4f(0, 0, 0, -1), vec4f(0)); }
    let normal = surface.xyz;
    let place = place_of(at);
    let away = metres_away(textureLoad(depths, at, 0));
    let eye = normalize(view.eye.xyz - place * view.eye.w);
    let toward = way_of(at, eye, surface);
    let light = light_along(out_of(place, normal, away), toward, away, surface.w);
    let had = many_look(max(dot(normalize(toward + eye), normal), 0), surface.w);
    return Traced(vec4f(bounded(light.rgb, surface.w), light.a), vec4f(toward, min(had, 60000)));
}

// The same light where nothing of the picture stops the ray before, and that of the picture where it does. Only
// pictures with flat drawings need it. It is not in `trace` because the compiler of Direct3D gives up with both.
@fragment
fn with_flat(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let at = vec2i(pixel.xy);
    let found = textureLoad(from_rays, at, 0);
    if found.a < 0 { return found; }
    let surface = textureLoad(surfaces, at, 0);
    let start = out_of(place_of(at), surface.xyz, metres_away(textureLoad(depths, at, 0)));
    let flat = flat_along(pixel.xy, start, textureLoad(ways, at, 0).xyz);
    if flat.a < 0 || flat.a >= found.a { return found; }
    return vec4f(bounded(flat.rgb, surface.w), flat.a);
}

// What a rough surface reflects: it joins what its neighbours found, because they sent their rays to other
// sides, and each one counts as much as this surface would have sent a ray there. It is the way of Tomasz
// Stachowiak, "Stochastic Screen-Space Reflections", but over the whole scene.
fn joined(at: vec2i, own: vec4f, surface: vec4f) -> vec4f {
    let size = vec2f(textureDimensions(depths));
    let place = place_of(at);
    let away = metres_away(textureLoad(depths, at, 0));
    let eye = normalize(view.eye.xyz - place * view.eye.w);
    // The width of what it reflects, as it is seen on the surface.
    let wide = surface.w * surface.w * own.a / (away + own.a) * zoom_of_picture() * size.y / 2;
    let radius = clamp(wide, 3, WIDEST_SHARE * size.y);
    let turn = chances(vec2f(at) + 31.5).x * 6.2831853;
    // A surface that is seen from its side is narrow in the picture.
    let ahead = view.view_projection * vec4f(place, 1);
    let raised = view.view_projection * vec4f(place + surface.xyz * away * 0.01, 1);
    let over = (raised.xy / raised.w - ahead.xy / ahead.w) * vec2f(size.x, -size.y);
    let narrow = over / max(length(over), 0.0001);
    let closed = 1 - max(dot(eye, surface.xyz), 0.05);
    var sum = vec4f(0);
    // What is near moves more in the picture, so it counts more.
    var nearness = 0.0;
    for (var index = 0; index <= NEIGHBOURS; index++) {
        let angle = f32(index) * 2.3999632 + turn;
        let step = sqrt(f32(index) / f32(NEIGHBOURS)) * radius;
        let straight = vec2f(cos(angle), sin(angle)) * step;
        let beside = at + vec2i(round(straight - narrow * dot(straight, narrow) * closed));
        if any(beside < vec2i(0)) || any(beside >= vec2i(size)) { continue; }
        let found = textureLoad(from_rays, beside, 0);
        if found.a < 0 { continue; }
        let way = textureLoad(ways, beside, 0);
        let start = place_of(beside);
        // The same place seen from this pixel.
        let seen = normalize(start + way.xyz * found.a - place);
        if dot(seen, surface.xyz) <= 0 { continue; }
        let wanted = many_look(max(dot(normalize(seen + eye), surface.xyz), 0), surface.w);
        let off = abs(dot(start - place, surface.xyz));
        let near = max(1 - off / (0.02 + away * 0.02 + step * away * 0.004), 0);
        let share = min(wanted / max(way.a, 0.0001), 4) * near;
        sum += vec4f(found.rgb, 1) * share;
        nearness += share / max(found.a, 0.01);
    }
    if sum.a <= 0.00001 { return own; }
    return vec4f(sum.rgb / sum.a, sum.a / nearness);
}

// What each pixel reflects, as much as it is looked for, and how far it is, or -1.
fn reflected_at(at: vec2i) -> vec4f {
    let surface = textureLoad(surfaces, at, 0);
    let counts = counts_at(at, surface.w);
    if counts == 0 { return vec4f(0, 0, 0, -1); }
    var found = textureLoad(from_rays, at, 0);
    if surface.w > SHARP { found = joined(at, found, surface); }
    return vec4f(found.rgb * counts, found.a);
}

// Only that, for `settle.wgsl`.
@fragment
fn apart(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    return reflected_at(vec2i(pixel.xy));
}

// The light of the picture with what shines. `surface.wgsl` left its place empty.
@fragment
fn fragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let at = vec2i(pixel.xy);
    let own = textureLoad(picture, at, 0);
    let found = reflected_at(at);
    if found.a < 0 { return own; }
    return vec4f(own.rgb + found.rgb * textureLoad(shares, at, 0).rgb, own.a);
}
