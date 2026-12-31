// Rays through a light copy of the scene, as `small_world.rs` writes it, for what shines. No ray hardware and
// no compute shader: boxes inside boxes, in lists that every card reads.

struct Settings {
    // Lamps of the picture and things of the copy.
    lamps: u32,
    things: u32,
    // 1 when the picture has flat drawings, which are not in the copy.
    has_flat: u32,
    unused: u32,
}
struct Node {
    low: vec3f,
    // The first of its `count` things, or without them the first of its two boxes.
    first: u32,
    high: vec3f,
    count: u32,
}
struct Thing {
    // From the scene to its own axes: metres for a shape, and the metres of its file for a model.
    rows: array<vec4f, 3>,
    // Half the size of a shape, and 0 for a box, 1 for a ball, 2 for a capsule and 3 for a model.
    half: vec4f,
    // Its colour, and how many metres of the scene one of its own has.
    color: vec4f,
    root: u32,
    // How far in the scene its triangles may be from the real ones.
    mistake: f32,
    unused: vec2u,
}
struct Triangle {
    // A corner and the way to the other two. The last numbers are where each corner looks.
    corner: vec4f,
    second: vec4f,
    third: vec4f,
    // The place of each corner in the texture, and the material with the colour that its corners give it, in
    // 5, 6 and 5 bits of its square root.
    rest: vec4u,
}
struct Skin {
    // The last numbers are the layer of its texture, or -1, and the opacity that is a hole.
    color: vec4f,
    glow: vec4f,
    // Metal, roughness, 1 with two sides, and a sum: 1 without light, 2 or 4 when the texture is mirrored
    // or stops at its edges across, and 8 or 16 down.
    looks: vec4f,
}
@group(2) @binding(0) var<uniform> settings: Settings;
@group(2) @binding(1) var<storage, read> tops: array<Node>;
@group(2) @binding(2) var<storage, read> things: array<Thing>;
@group(2) @binding(3) var<storage, read> nodes: array<Node>;
@group(2) @binding(4) var<storage, read> triangles: array<Triangle>;
@group(2) @binding(5) var<storage, read> skins: array<Skin>;
@group(2) @binding(6) var small_textures: texture_2d_array<f32>;
@group(2) @binding(7) var repeated: sampler;

const NEVER = 1e30;
// As in `boxes.rs`: one place for each level.
const DEEP = 28;

// What a ray found so far.
struct Found {
    far: f32,
    // Which thing and which of its triangles; -1 for nothing.
    thing: i32,
    triangle: u32,
    near: vec2f,
}

fn enters(low: vec3f, high: vec3f, start: vec3f, inverse: vec3f, far: f32) -> f32 {
    let a = (low - start) * inverse;
    let b = (high - start) * inverse;
    let near = min(a, b);
    let end = max(a, b);
    let first = max(max(near.x, near.y), max(near.z, 0));
    let last = min(min(end.x, end.y), min(end.z, far));
    return select(NEVER, first, first <= last);
}

fn inverse_of(toward: vec3f) -> vec3f {
    return 1 / select(toward, vec3f(1e-9), abs(toward) < vec3f(1e-9));
}

fn uv_in(triangle: Triangle, near: vec2f) -> vec2f {
    return unpack2x16float(triangle.rest.x) * (1 - near.x - near.y)
        + unpack2x16float(triangle.rest.y) * near.x + unpack2x16float(triangle.rest.z) * near.y;
}

// Where a texture that does not only start again is read.
fn wrapped(uv: vec2f, looks: f32) -> vec2f {
    let how = vec2u(u32(looks) >> 1, u32(looks) >> 3) & vec2u(3);
    let mirrored = 1 - abs(fract(uv / 2) * 2 - 1);
    // Half a pixel inside, because the sampler repeats.
    let edge = 0.5 / vec2f(textureDimensions(small_textures));
    return select(select(uv, mirrored, how == vec2u(1)), clamp(uv, edge, 1 - edge), how == vec2u(2));
}

// The nearest triangle of a model. The direction has any length, so that `far` is the same in the scene.
fn cross_model(thing: i32, start: vec3f, toward: vec3f, is_shadow: bool, before: Found) -> Found {
    var found = before;
    let inverse = inverse_of(toward);
    var waiting: array<u32, DEEP>;
    var gaps: array<f32, DEEP>;
    var count = 0;
    var at = things[thing].root;
    loop {
        let first = nodes[at].first;
        let many = nodes[at].count;
        if many > 0 {
            for (var index = first; index < first + many; index++) {
                let second = triangles[index].second.xyz;
                let third = triangles[index].third.xyz;
                let side = cross(toward, third);
                let facing = dot(second, side);
                // Its back is not drawn, unless it has two sides. From inside a simple thing the ray gets out.
                if facing == 0 { continue; }
                let away = start - triangles[index].corner.xyz;
                let u = dot(away, side) / facing;
                if u < 0 || u > 1 { continue; }
                let other = cross(away, second);
                let v = dot(toward, other) / facing;
                if v < 0 || u + v > 1 { continue; }
                let far = dot(third, other) / facing;
                if far <= 0 || far >= found.far { continue; }
                let skin = triangles[index].rest.w & 0xFFFF;
                if facing < 0 && !is_shadow {
                    if skins[skin].looks.z == 0 { continue; }
                    // What is so near its plane is the real surface, that these triangles hide.
                    let over = abs(dot(away, normalize(cross(second, third))));
                    if over * things[thing].color.w <= things[thing].mistake { continue; }
                }
                if skins[skin].glow.w > 0 && skins[skin].color.w >= 0 {
                    let uv = wrapped(uv_in(triangles[index], vec2f(u, v)), skins[skin].looks.w);
                    let opacity = textureSampleLevel(small_textures, repeated, uv, i32(skins[skin].color.w), 0.0).a;
                    if opacity < skins[skin].glow.w { continue; }
                }
                found = Found(far, thing, index, vec2f(u, v));
                if is_shadow { return found; }
            }
        } else {
            let a = enters(nodes[first].low, nodes[first].high, start, inverse, found.far);
            let b = enters(nodes[first + 1].low, nodes[first + 1].high, start, inverse, found.far);
            let is_second = b < a;
            let farther = max(a, b);
            if min(a, b) < NEVER {
                if farther < NEVER && count < DEEP {
                    waiting[count] = select(first + 1, first, is_second);
                    gaps[count] = farther;
                    count++;
                }
                at = select(first, first + 1, is_second);
                continue;
            }
        }
        var is_done = true;
        while count > 0 {
            count--;
            if gaps[count] < found.far { at = waiting[count]; is_done = false; break; }
        }
        if is_done { break; }
    }
    return found;
}

// Where a ray enters a ball of radius 1 in the middle.
fn cross_ball(start: vec3f, toward: vec3f) -> f32 {
    let a = dot(toward, toward);
    let b = dot(start, toward);
    let c = dot(start, start) - 1;
    let inside = b * b - a * c;
    if inside < 0 || c < 0 { return -1.0; }
    return (-b - sqrt(inside)) / a;
}

fn cross_shape(half: vec4f, start: vec3f, toward: vec3f) -> f32 {
    if half.w == 0 {
        let inverse = inverse_of(toward);
        let a = (-half.xyz - start) * inverse;
        let b = (half.xyz - start) * inverse;
        let near = min(a, b);
        let end = max(a, b);
        let first = max(near.x, max(near.y, near.z));
        return select(-1.0, first, first <= min(end.x, min(end.y, end.z)));
    }
    if half.w == 1 { return cross_ball(start / half.xyz, toward / half.xyz); }
    // A capsule: its straight side, and a ball at each end.
    let straight = max(half.y - half.x, 0);
    let from_side = start.xz / half.xz;
    let to_side = toward.xz / half.xz;
    let a = dot(to_side, to_side);
    let b = dot(from_side, to_side);
    let inside = b * b - a * (dot(from_side, from_side) - 1);
    if inside >= 0 && a > 1e-9 {
        let far = (-b - sqrt(inside)) / a;
        if far > 0 && abs(start.y + toward.y * far) <= straight { return far; }
    }
    let radii = vec3f(half.x, max(half.y - straight, 0.0001), half.z);
    let top = cross_ball((start - vec3f(0, straight, 0)) / radii, toward / radii);
    let bottom = cross_ball((start + vec3f(0, straight, 0)) / radii, toward / radii);
    if top <= 0 { return bottom; }
    if bottom <= 0 { return top; }
    return min(top, bottom);
}

fn own_place(thing: i32, place: vec4f) -> vec3f {
    return place * mat3x4f(things[thing].rows[0], things[thing].rows[1], things[thing].rows[2]);
}

// The first thing in the way of a ray, or with `is_shadow` any of them.
fn cross_world(start: vec3f, toward: vec3f, far: f32, is_shadow: bool) -> Found {
    var found = Found(far, -1, 0, vec2f(0));
    if settings.things == 0 { return found; }
    let inverse = inverse_of(toward);
    var waiting: array<u32, DEEP>;
    var gaps: array<f32, DEEP>;
    var count = 0;
    var at = 0u;
    loop {
        let first = tops[at].first;
        let many = tops[at].count;
        if many > 0 {
            for (var index = i32(first); index < i32(first + many); index++) {
                let own_start = own_place(index, vec4f(start, 1));
                let own_toward = own_place(index, vec4f(toward, 0));
                if things[index].half.w == 3 {
                    found = cross_model(index, own_start, own_toward, is_shadow, found);
                } else {
                    let far = cross_shape(things[index].half, own_start, own_toward);
                    if far > 0 && far < found.far { found = Found(far, index, 0, vec2f(0)); }
                }
                if is_shadow && found.thing >= 0 { return found; }
            }
        } else {
            let a = enters(tops[first].low, tops[first].high, start, inverse, found.far);
            let b = enters(tops[first + 1].low, tops[first + 1].high, start, inverse, found.far);
            let is_second = b < a;
            let farther = max(a, b);
            if min(a, b) < NEVER {
                if farther < NEVER && count < DEEP {
                    waiting[count] = select(first + 1, first, is_second);
                    gaps[count] = farther;
                    count++;
                }
                at = select(first, first + 1, is_second);
                continue;
            }
        }
        var is_done = true;
        while count > 0 {
            count--;
            if gaps[count] < found.far { at = waiting[count]; is_done = false; break; }
        }
        if is_done { break; }
    }
    return found;
}

fn unpacked_direction(packed: f32) -> vec3f {
    let at = unpack2x16snorm(bitcast<u32>(packed));
    let height = 1 - abs(at.x) - abs(at.y);
    let turned = (1 - abs(at.yx)) * select(vec2f(-1), vec2f(1), at >= vec2f(0));
    let flat = select(turned, at, height >= 0);
    return normalize(vec3f(flat.x, height, flat.y));
}

// A surface of the copy.
struct Small {
    place: vec3f,
    normal: vec3f,
    color: vec3f,
    glow: vec3f,
    metallic: f32,
    roughness: f32,
    is_unlit: bool,
}

// What a ray found, whose cone is `wide` metres there.
fn small_surface(found: Found, start: vec3f, toward: vec3f, wide: f32) -> Small {
    let place = start + toward * found.far;
    let thing = found.thing;
    let half = things[thing].half;
    let tint = things[thing].color.rgb;
    var normal: vec3f;
    var small = Small(place, vec3f(0, 1, 0), tint, vec3f(0), 0, 1, false);
    if half.w == 3 {
        let triangle = triangles[found.triangle];
        let skin = skins[triangle.rest.w & 0xFFFF];
        let near = found.near;
        normal = unpacked_direction(triangle.corner.w) * (1 - near.x - near.y)
            + unpacked_direction(triangle.second.w) * near.x + unpacked_direction(triangle.third.w) * near.y;
        let own = vec3f(vec3u(triangle.rest.w >> 16, triangle.rest.w >> 21, triangle.rest.w >> 27) & vec3u(31, 63, 31));
        small.color = tint * skin.color.rgb * pow(own / vec3f(31, 63, 31), vec3f(2));
        if skin.color.w >= 0 {
            let a = unpack2x16float(triangle.rest.x);
            let across = unpack2x16float(triangle.rest.y) - a;
            let down = unpack2x16float(triangle.rest.z) - a;
            // How much of the texture there is in a metre.
            let part = abs(across.x * down.y - across.y * down.x);
            let area = length(cross(triangle.second.xyz, triangle.third.xyz));
            let dense = sqrt(part / max(area, 1e-12)) / things[thing].color.w;
            let level = log2(max(wide * dense * f32(textureDimensions(small_textures).x), 1.0));
            let uv = wrapped(uv_in(triangle, near), skin.looks.w);
            small.color *= textureSampleLevel(small_textures, repeated, uv, i32(skin.color.w), level).rgb;
        }
        small.glow = skin.glow.rgb * tint;
        small.metallic = skin.looks.x;
        small.roughness = skin.looks.y;
        small.is_unlit = (u32(skin.looks.w) & 1) > 0;
    } else {
        let at = own_place(thing, vec4f(place, 1));
        if half.w == 0 {
            let side = abs(at) - half.xyz;
            let most = max(side.x, max(side.y, side.z));
            normal = sign(at) * select(vec3f(0), vec3f(1), side >= vec3f(most));
        } else {
            let straight = select(0.0, max(half.y - half.x, 0), half.w == 2);
            let radii = vec3f(half.x, max(half.y - straight, 0.0001), half.z);
            normal = (at - vec3f(0, clamp(at.y, -straight, straight), 0)) / (radii * radii);
        }
    }
    let rows = things[thing].rows;
    normal = normalize(rows[0].xyz * normal.x + rows[1].xyz * normal.y + rows[2].xyz * normal.z);
    small.normal = select(normal, -normal, dot(normal, toward) > 0);
    return small;
}

// How much of the sun reaches a place of the copy: from the maps of the picture where they are, and with one
// more ray where they are not.
fn small_sun(place: vec3f, normal: vec3f) -> f32 {
    if view.sun_color.w == 0 { return 1.0; }
    for (var index = 0u; index < u32(view.sun_color.w); index++) {
        let raised = place + normal * view.shadow_pixels[index] * 1.5;
        let seen = (view.shadow_maps[index] * vec4f(raised, 1)).xyz;
        if all(abs(seen.xy) < vec2f(1 - 2 * SHADOW_MARGIN / SHADOW_SIDE)) && seen.z > 0 && seen.z < 1 {
            return sun_at(place, normal, 0);
        }
    }
    let found = cross_world(place + normal * 0.01, view.sun.xyz, 200.0, true);
    return select(1.0, 0.0, found.thing >= 0);
}

// The light that a surface of the copy sends back to where `toward` comes from.
fn matt_light(small: Small, toward: vec3f) -> vec3f {
    if small.is_unlit { return small.color; }
    // Seen from here, and not from the camera, which may be on the other side of a wall.
    looked_from = vec4f(-toward, 1);
    let matt = small.color * (1 - small.metallic);
    let mirror = mix(vec3f(0.04), small.color, small.metallic);
    var light = small.glow + matt * light_around(small.place, small.normal);
    let facing = dot(small.normal, view.sun.xyz);
    if facing > 0 && any(view.sun_color.rgb > vec3f(0)) {
        let shine = highlight(small.normal, -toward, view.sun.xyz, max(small.roughness, 0.08), mirror);
        light += (matt + shine) * view.sun_color.rgb * facing * small_sun(small.place, small.normal);
    }
    for (var index = 0u; index < settings.lamps; index++) {
        let away = lamps[index].place - small.place;
        if dot(away, away) >= lamps[index].reach * lamps[index].reach { continue; }
        light += matt * lamp_at(index, small.place, small.normal).light;
    }
    return light;
}

// What arrives from the sky, or from all sides without one.
fn sky_or_ambient(toward: vec3f, width: f32) -> vec3f {
    return select(view.ambient.rgb, sky_from(toward, width), view.ambient.w > 0);
}

// How much of what it reflects a surface of the copy sends back.
fn small_share(small: Small, toward: vec3f) -> vec3f {
    let reflection = mix(vec3f(0.04), small.color, small.metallic);
    return reflected_share(dot(small.normal, -toward), small.roughness, reflection);
}

// The same with what it reflects, which one more ray looks for where it is almost a mirror.
fn small_light(small: Small, toward: vec3f) -> vec3f {
    let light = matt_light(small, toward);
    if small.is_unlit { return light; }
    let mirror = small_share(small, toward);
    if max(mirror.r, max(mirror.g, mirror.b)) < 0.06 { return light; }
    let ray = reflect(toward, small.normal);
    if small.roughness > 0.35 {
        return light + mirror * mirrored_sky(small.place, ray, small.roughness);
    }
    let start = small.place + small.normal * 0.01;
    let found = cross_world(start, ray, FAR, false);
    if found.thing < 0 { return light + mirror * sky_or_ambient(ray, 0); }
    let next = small_surface(found, start, ray, found.far * (0.01 + small.roughness * small.roughness));
    var last = matt_light(next, ray);
    if !next.is_unlit && next.metallic > 0.2 {
        // No more rays: without this, metal would be black.
        last += small_share(next, ray) * mirrored_sky(next.place, reflect(ray, next.normal), next.roughness);
    }
    return light + mirror * last;
}
