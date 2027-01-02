// The light on a surface, whatever draws it. It goes after `light.wgsl` and beside a shader that says
// what `Corner` is, with its place as `clip` and `world`, and what `surface_of` gives for it.

// What nearly every surface that is not metal reflects.
const PLAIN_SHINE = 0.04;
// The share of the light on the other side of a see-through surface that comes out of this one, as in
// the glass of a lantern.
const GOES_THROUGH = 0.5;
// A smaller one makes a highlight too small to see.
const MIN_ROUGHNESS = 0.05;

// What a pixel shows of its surface, before any light. The materials of a game fill it, so its names
// are part of what a game may use.
struct Surface {
    // Linear RGB.
    color: vec3f,
    // Below `cutoff` there is a hole.
    opacity: f32,
    cutoff: f32,
    // Where it looks, with its relief.
    normal: vec3f,
    // From 0 to 1.
    metallic: f32,
    roughness: f32,
    // The share of the light that it reflects seen from the front, where it is not metal: 0 is chalk.
    shine: f32,
    // The share of what is around that it reflects to the eye here, for what knows better than `shine` and
    // `roughness`, such as water with waves too small to be seen. 0 is as they say.
    reflectivity: f32,
    // Light of its own, which may be brighter than 1.
    glow: vec3f,
    // How much of the light from all sides arrives, from 0 to 1.
    open: f32,
    // Whether it is see-through, as the glass of a lantern.
    is_thin: bool,
    // The light that its short hairs send where they are seen from their side, as those of velvet.
    sheen: vec3f,
    // The share of the light behind it that comes through it, as in a curtain or a leaf.
    transmission: f32,
    // Whether its colour is shown as it is, without light.
    is_unlit: bool,
}

fn toward_eye(place: vec3f) -> vec3f {
    return normalize(view.eye.xyz - place * view.eye.w);
}

// The colour that it reflects seen from the front.
fn reflection_of(surface: Surface) -> vec3f {
    return mix(vec3f(surface.shine), surface.color, saturate(surface.metallic));
}

// How much of what is around it sends to the eye.
fn mirrored_share(surface: Surface, to_eye: f32) -> vec3f {
    if surface.reflectivity > 0 { return vec3f(surface.reflectivity); }
    return reflected_share(to_eye, roughness_of(surface), reflection_of(surface));
}

fn roughness_of(surface: Surface) -> f32 {
    return clamp(surface.roughness, MIN_ROUGHNESS, 1.0);
}

// How much of what a surface reflects is added later, by `mirrors.wgsl`.
fn found_later(roughness: f32) -> f32 {
    if !HAS_MIRRORS || !IS_WAITING || view.mirrors.x == 0 { return 0.0; }
    return mirrored_part(roughness);
}

// Which samples of the pixel have something, by how fast the opacity changes across it.
fn covered_by(opacity: f32, cutoff: f32) -> u32 {
    let change = max(length(vec2f(dpdx(opacity), dpdy(opacity))), 0.0001);
    if cutoff <= 0 { return 15u; }
    let count = u32(saturate((opacity - cutoff) / change + 0.5) * 4 + 0.5);
    return array(0u, 1u, 9u, 11u, 15u)[count];
}

// A number from 0 to 1 for each whole place of a plane, and the same with smooth changes between them.
fn drop_chance(at: vec2f) -> f32 {
    let bits = vec2u(vec2i(at)) * vec2u(1597334673, 3812015801);
    let mixed = (bits.x ^ bits.y) * 1597334673;
    return f32((mixed ^ (mixed >> 15)) >> 8) / 16777216;
}
fn unevenness(at: vec2f) -> f32 {
    let low = floor(at);
    let part = fract(at);
    let s = part * part * (3 - 2 * part);
    let above = mix(drop_chance(low), drop_chance(low + vec2f(1, 0)), s.x);
    let below = mix(drop_chance(low + vec2f(0, 1)), drop_chance(low + 1), s.x);
    return mix(above, below, s.y);
}

// How much the rings of the drops that fall turn the water, for drops `wide` metres apart.
fn rings(at: vec2f, wide: f32, seconds: f32) -> vec2f {
    let cell = floor(at / wide);
    let start = drop_chance(cell + 91.0);
    let time = seconds * 1.3 + start;
    let turn = floor(time);
    let age = time - turn;
    let middle = vec2f(drop_chance(cell + turn * 7.0), drop_chance(cell + turn * 7.0 + 53.0)) * 0.4 + 0.3;
    let away = (fract(at / wide) - middle) * wide;
    let far = length(away);
    // From its middle to the sides of its cell.
    let front = age * 0.3 * wide;
    let wave = sin((far - front) / (0.05 * wide) * 1.6) * exp(-pow((far - front) / (0.06 * wide), 2));
    return away / max(far, 0.001) * wave * (1 - age) * (1 - age);
}

// The surface with the water that the rain leaves on it, once `contact_at` knows how much falls there.
fn rained(dry: Surface, world: vec3f) -> Surface {
    if !HAS_RAIN || view.rain.x <= 0 { return dry; }
    var side = normalize(cross(dpdy(world), dpdx(world)));
    side *= select(-1.0, 1.0, dot(side, toward_eye(world)) > 0);
    var out = dry;
    if dry.is_unlit { return out; }
    let got = view.rain.x * rained_on * smoothstep(-0.35, 0.1, side.y);
    if got <= 0.001 { return out; }
    let porous = (1 - saturate(dry.metallic)) * smoothstep(0.25, 0.7, dry.roughness);
    let at = world.xz;
    // The ground is never even, and water goes to where it is lower: to what a noise says, and more to what the
    // scene has, as the foot of a kerb. It runs down what leans.
    let is_flat = smoothstep(0.96, 0.995, side.y);
    let low = 1 - (unevenness(at * 0.55) * 0.5 + unevenness(at * vec2f(0.5, 1.7) + 71) * 0.3
        + unevenness(at * 4.1 + 13) * 0.2);
    let level = low + (view.rain.x - 1) * 0.3 + (lowness - 0.5) * 0.8;
    let puddle = smoothstep(0.64, 0.76, level) * smoothstep(0.997, 0.9997, side.y) * got;
    // On a wall it runs down.
    let along = vec2f(dot(world, vec3f(side.z, 0, -side.x)) * 9, world.y * 0.8 + view.rain.z * 0.3 * view.rain.y);
    let runs = mix(0.75, unevenness(along), 1 - is_flat);
    let film = mix(0.26, 0.15, smoothstep(0.3, 0.62, mix(runs, level, is_flat)));
    out.color *= mix(1.0, 0.3, got * porous);
    // The highest stones come out of it, and each one shines on its own side.
    let covered = got * mix(0.55, 0.15, is_flat);
    let rough = mix(mix(dry.roughness, min(film, dry.roughness), got), 0.05, puddle);
    // It fills the relief, and what is left of it shines.
    var normal = mix(dry.normal, side, max(puddle, covered));
    let q = at * vec2f(2.3, 5.0);
    normal += vec3f(unevenness(q) - 0.5, 0, unevenness(q + 37) - 0.5) * 0.02 * is_flat;
    if view.rain.y > 0 && is_flat > 0 {
        let away = distance(world, view.place.xyz);
        let near = 1 - smoothstep(12.0, 30.0, away);
        if near > 0 {
            let ring = rings(at, 0.23, view.rain.z) + rings(at + 3.7, 0.31, view.rain.z) + rings(at * 1.1 + 9.1, 0.17, view.rain.z);
            normal += vec3f(ring.x, 0, ring.y) * view.rain.y * near * mix(0.06, 0.16, puddle);
        }
    }
    out.normal = normalize(normal);
    out.roughness = rough;
    out.shine = mix(dry.shine, 0.02, puddle);
    out.sheen *= 1 - got;
    return out;
}

fn seen(in: Corner, is_front: bool) -> Seen {
    let shade = contact_at(in.clip);
    let surface = rained(surface_of(in, is_front), in.world);
    if !IS_CLEAN && surface.opacity < surface.cutoff { discard; }
    let alpha = select(1.0, surface.opacity, surface.is_thin);
    if surface.is_unlit {
        return Seen(vec4f(through_fog(surface.color, in.world), alpha), vec4f(0, 0, 0, alpha));
    }

    let normal = surface.normal;
    let roughness = roughness_of(surface);
    let reflection = reflection_of(surface);
    // The colour of its light from below.
    let matt = surface.color * (1 - saturate(surface.metallic));
    let open = min(shade_left(surface.open), shade);
    let eye = toward_eye(in.world);
    let light = view.sun.xyz;
    let direct = matt + highlight(normal, eye, light, roughness, reflection);
    let mirror = reflect(-eye, normal);
    let shine = mirrored_share(surface, max(dot(normal, eye), 0));
    let later = found_later(roughness);
    var near = vec4f(0);
    if later < 1 { near = reflected(in.world, mirror, roughness); }
    let found = from_picture(in.clip, in.world, normal, mirror, roughness, shine);
    var ambient = max(surface.color - shine * later, vec3f(0)) * view.ambient.rgb * open;
    if view.ambient.w > 0 || near.a + found.a > 0 || has_around() {
        var around = Arriving(vec4f(0), vec4f(0));
        var mirrored = vec3f(0);
        if later < 1 {
            around = arriving_twice(in.world, normal, mirror, shine);
            let far = mirrored_with(around.other, mirror, roughness);
            mirrored = mix(near.rgb + far * (1 - near.a), found.rgb, found.a) * (1 - later);
        } else if any(matt > vec3f(0.004)) {
            around.normal = arriving(in.world, normal);
        }
        ambient = (matt * light_with(bounced(in.world, normal), around.normal, normal) + mirrored * shine) * open;
    }
    let is_thin = surface.is_thin || surface.transmission > 0;
    let through = select(surface.color * surface.transmission, matt * GOES_THROUGH, surface.is_thin);
    let is_fuzzy = any(surface.sheen > vec3f(0));
    // Rounded, a dot of two directions may pass 1, and `pow` gives no number for less than 0.
    let fuzz = surface.sheen * pow(1 - clamp(dot(normal, eye), 0, 1), 4);
    if is_fuzzy { ambient += light_around(in.world, normal) * fuzz * open; }
    if surface.transmission > 0 { ambient += light_around(in.world, -normal) * through * 0.5 * open; }
    var of_sun = direct;
    if is_fuzzy { of_sun += surface.sheen * sheen(normal, eye, light); }
    var lit = ambient + of_sun * sun_on(in.world, normal);
    if is_thin { lit += through * sun_on(in.world, -normal); }
    let of_lamps = LitSide(
        normal, eye, matt, select(vec3f(0), through, is_thin), reflection, roughness);
    var left = vec4u(0);
    if are_many() { lit += many_lamps_on(of_lamps, in.world); } else { left = lamps_near(in.clip); }
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        let ray = lamp_at(index, in.world, normal);
        var sent = matt + wide_highlight(normal, eye, ray.toward, roughness, ray.width, reflection);
        if is_fuzzy { sent += surface.sheen * sheen(normal, eye, ray.toward); }
        lit += sent * ray.light;
        if is_thin { lit += through * lamp_at(index, in.world, -normal).light; }
    }
    let whole = lit + surface.glow;
    return seen_in_room(vec4f(through_fog(whole, in.world), alpha), (matt + shine + fuzz) * open, in.world);
}

@fragment
fn fragment(in: Corner, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    var light = vec4f(0);
    if always() { light = seen(in, is_front).light; }
    return light;
}

@fragment
fn fragment_in_room(in: Corner, @builtin(front_facing) is_front: bool) -> Seen {
    return seen(in, is_front);
}

// What a shiny surface reflects of the picture is added later, by `mirrors.wgsl`: where it looks and
// how rough it is, and the share of its reflection that is seen.
@fragment
fn shiny(in: Corner, @builtin(front_facing) is_front: bool) -> Seen {
    if view.rain.x > 0 { _ = contact_at(in.clip); }
    let surface = rained(surface_of(in, is_front), in.world);
    if surface.opacity < surface.cutoff { discard; }
    if surface.is_unlit { return Seen(vec4f(0), vec4f(0)); }
    let facing = max(dot(surface.normal, toward_eye(in.world)), 0);
    let roughness = roughness_of(surface);
    // Without the contact shade: a ray over the whole scene already finds what is close.
    let share = mirrored_share(surface, facing) * shade_left(surface.open);
    return Seen(vec4f(surface.normal, roughness), vec4f(share * fog_before(in.world).a, 1));
}

// Turns the relief of the texture to the surface, whose directions come from how the place and
// the UV change between pixels, so models need no tangents.
fn add_relief(normal: vec3f, relief: vec3f, world: vec3f, uv: vec2f) -> vec3f {
    let across = dpdx(world);
    let down = dpdy(world);
    let uv_across = dpdx(uv);
    let uv_down = dpdy(uv);
    let a = cross(normal, down);
    let b = cross(across, normal);
    let tangent = a * uv_across.x + b * uv_down.x;
    let bitangent = a * uv_across.y + b * uv_down.y;
    let longest = max(dot(tangent, tangent), dot(bitangent, bitangent));
    if longest <= 0 { return normal; }
    // The green of glTF points up the image, and V goes down.
    let turned = (tangent * relief.x - bitangent * relief.y) * inverseSqrt(longest);
    return normalize(turned + normal * relief.z);
}

// Textures a little sharper when the picture is enlarged later. As sharp as the large picture would
// need, thin lines in them break, unless several pictures, each a little moved, are joined.
fn sharpness() -> f32 {
    let is_joined = any(view.style.zw != vec2f(0));
    return select(0.5 * log2(view.style.y), log2(view.style.y) - 1.0, is_joined);
}
