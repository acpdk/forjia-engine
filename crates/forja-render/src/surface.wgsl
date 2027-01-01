// The light on a surface, whatever draws it. It goes after `light.wgsl` and beside a shader that says
// what `Corner` is, with its place as `clip` and `world`, and what `surface_of` gives for it.

// What nearly every surface that is not metal reflects.
const PLAIN_SHINE = 0.04;
// The share of the light on the other side of a see-through surface that comes out of this one, as in
// the glass of a lantern.
const GOES_THROUGH = 0.5;
// A smaller one makes a highlight too small to see.
const MIN_ROUGHNESS = 0.05;
// Whether light may go into the surface, which only some shaders know.
override MAY_BE_SOFT: bool = false;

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
    // Millimetres that red, green and blue light turn inside it before they come out beside, as in skin, wax,
    // marble or milk. Red goes the farthest in them. Without any, light stays where it falls.
    softness: vec3f,
    // The share of its shine that comes from a thin coat of oil or water over it, which is twice as smooth.
    oil: f32,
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
    if !IS_WAITING || view.mirrors.x == 0 { return 0.0; }
    return mirrored_part(roughness);
}

// Which samples of the pixel have something, by how fast the opacity changes across it.
fn covered_by(opacity: f32, cutoff: f32) -> u32 {
    let change = max(length(vec2f(dpdx(opacity), dpdy(opacity))), 0.0001);
    if cutoff <= 0 { return 15u; }
    let count = u32(saturate((opacity - cutoff) / change + 0.5) * 4 + 0.5);
    return array(0u, 1u, 9u, 11u, 15u)[count];
}

// The light that a surface sends to the eye. What went into something soft is apart, before its colour.
struct Sent {
    light: vec3f,
    under: vec3f,
    // The share that it sends of the light of its room.
    share: vec3f,
}

// How much light goes through so many metres of something soft. Far inside it falls evenly.
fn through_soft(metres: f32, softness: vec3f) -> vec3f {
    return 0.5 * exp(-max(metres, 0) * 1000 / max(softness, vec3f(0.01)));
}

// The shine of a surface and that of the oil over it, for a light of a width.
fn shine_of(
    surface: Surface, eye: vec3f, light: vec3f, roughness: f32, width: f32, reflection: vec3f,
) -> vec3f {
    let own = wide_highlight(surface.normal, eye, light, roughness, width, reflection);
    if surface.oil <= 0 { return own; }
    let of_oil = max(roughness * 0.5, MIN_ROUGHNESS);
    return mix(own, wide_highlight(surface.normal, eye, light, of_oil, width, reflection), surface.oil);
}

// Contact shade on something bright: light that bounces in a fold keeps more of its colour (Jimenez and
// others, 2016).
fn open_with(open: f32, color: vec3f) -> vec3f {
    let a = 2.0404 * color - 0.3324;
    let b = -4.7951 * color + 0.6417;
    let c = 2.7552 * color + 0.6903;
    return max(vec3f(open), ((open * a + b) * open + c) * open);
}

// Reads of a shadow map around a place, three to a side, that together weigh the same and change without steps as
// the place moves (a square bell): the pixel and the weight of each.
fn read_around(middle: vec2f, apart: f32, index: i32) -> vec3f {
    let at = middle / apart;
    let nearest = floor(at);
    let part = at - nearest;
    let side = vec2i(index % 3, index / 3);
    let before = 0.5 * (1 - part) * (1 - part);
    let after = 0.5 * part * part;
    let across = vec3f(before.x, 1 - before.x - after.x, after.x);
    let down = vec3f(before.y, 1 - before.y - after.y, after.y);
    return vec3f((nearest + vec2f(side) - 0.5) * apart, across[side.x] * down[side.y]);
}

// How far apart those reads are, so that they take what the light spreads inside.
fn apart_by(softness: vec3f, pixel: f32) -> f32 {
    return clamp(floor(softness.r / 1000 / pixel + 0.5), 1.0, 5.0);
}

// The light that comes in so many metres before. What is beside the thing does not let light in, and nothing is
// thinner than what the map can tell, or its pixels would show as pale spots.
fn let_in(metres: f32, pixel: f32, softness: vec3f) -> vec3f {
    return through_soft(max(metres, 2 * pixel), softness) * smoothstep(-3 * pixel, -pixel, metres);
}

// The light of the sun that goes through what is thin, such as an ear. The first shadow map tells where it goes in.
fn sun_through(place: vec3f, normal: vec3f, softness: vec3f) -> vec3f {
    let facing = saturate(-dot(normal, view.sun.xyz));
    if facing <= 0 || view.sun_color.w == 0 { return vec3f(0); }
    for (var index = 0u; index < u32(view.sun_color.w); index++) {
        let map = view.shadow_maps[index];
        let pixel = view.shadow_pixels[index];
        // A little into the thing, so that what is beside it is not taken for the other side.
        let seen = (map * vec4f(place - normal * pixel * 1.5, 1)).xyz;
        if any(abs(seen.xy) > vec2f(1 - 2 * SHADOW_MARGIN / SHADOW_SIDE)) { continue; }
        let corner = vec2f(f32(index % 2), f32(index / 2));
        let middle = (vec2f(seen.x, -seen.y) * 0.5 + 0.5 + corner) * SHADOW_SIDE;
        let deep = 1 / length(vec3f(map[0].z, map[1].z, map[2].z));
        var light = vec3f(0);
        for (var read = 0; read < 9; read++) {
            let at = read_around(middle, apart_by(softness, pixel), read);
            light += at.z * let_in((seen.z - textureLoad(shadows, vec2i(at.xy), 0)) * deep, pixel, softness);
        }
        return view.sun_color.rgb * facing * light;
    }
    return vec3f(0);
}

// The same for a lamp with shadows.
fn lamp_through(lamp: Lamp, place: vec3f, normal: vec3f, softness: vec3f) -> vec3f {
    let away = place - lamp.place;
    let distance = length(away);
    let facing = saturate(dot(normal, away) / max(distance, 0.0001));
    if facing <= 0 || lamp.color.w == 0 || distance > lamp.reach { return vec3f(0); }
    let pixel = lamp_pixel(lamp, away);
    // A little into the thing.
    let spot = lamp_spot(lamp, away - normal * 1.5 * pixel);
    let far = abs(away[spot.axis]);
    if spot.far <= spot.near { return vec3f(0); }
    var light = vec3f(0);
    for (var read = 0; read < 9; read++) {
        let at = read_around(spot.pixel, apart_by(softness, pixel), read);
        let depth = textureLoad(lamp_shadows, vec2i(at.xy), 0);
        let start = lamp.reach * spot.near / (lamp.reach - depth * (lamp.reach - spot.near));
        light += at.z * let_in((far - start) * distance / far, pixel, softness);
    }
    return lamp.color.rgb * lamp_share(lamp, distance, 0.1) * facing * light;
}

// All the light of a surface that is not unlit.
fn sent_of(in: Corner, surface: Surface) -> Sent {
    let normal = surface.normal;
    let roughness = roughness_of(surface);
    let reflection = reflection_of(surface);
    // The colour of its light from below.
    let matt = surface.color * (1 - saturate(surface.metallic));
    let is_soft = MAY_BE_SOFT && surface.softness.r > 0;
    let open = min(shade_left(surface.open), contact_at(in.clip));
    let eye = toward_eye(in.world);
    let light = view.sun.xyz;
    var under = vec3f(0);
    let mirror = reflect(-eye, normal);
    let shine = mirrored_share(surface, max(dot(normal, eye), 0));
    let later = found_later(roughness);
    var near = vec4f(0);
    if later < 1 { near = reflected(in.world, mirror, roughness); }
    let found = from_picture(in.clip, in.world, normal, mirror, roughness, shine);
    // Light that turns inside bounces in a fold too.
    var open_under = vec3f(open);
    if is_soft { open_under = open_with(open, surface.color); }
    var ambient = vec3f(0);
    if view.ambient.w > 0 || near.a + found.a > 0 || has_around() {
        var around = Arriving(vec4f(0), vec4f(0));
        var mirrored = vec3f(0);
        if later < 1 {
            around = arriving_twice(in.world, normal, mirror);
            let far = mirrored_with(around.other, mirror, roughness);
            mirrored = mix(near.rgb + far * (1 - near.a), found.rgb, found.a) * (1 - later);
        } else if any(matt > vec3f(0.004)) {
            around.normal = arriving(in.world, normal);
        }
        under = light_with(bounced(in.world, normal), around.normal, normal) * open_under;
        ambient = mirrored * shine * open;
    } else if is_soft {
        under = view.ambient.rgb * open_under;
    } else {
        ambient = max(surface.color - shine * later, vec3f(0)) * view.ambient.rgb * open;
    }
    let is_thin = surface.is_thin || surface.transmission > 0;
    let through = select(surface.color * surface.transmission, matt * GOES_THROUGH, surface.is_thin);
    let is_fuzzy = any(surface.sheen > vec3f(0));
    // Rounded, a dot of two directions may pass 1, and `pow` gives no number for less than 0.
    let fuzz = surface.sheen * pow(1 - clamp(dot(normal, eye), 0, 1), 4);
    if is_fuzzy { ambient += light_around(in.world, normal) * fuzz * open; }
    if surface.transmission > 0 { ambient += light_around(in.world, -normal) * through * 0.5 * open; }
    var of_sun = shine_of(surface, eye, light, roughness, 0, reflection);
    if is_fuzzy { of_sun += surface.sheen * sheen(normal, eye, light); }
    let sun = sun_on(in.world, normal);
    var lit = ambient + of_sun * sun;
    under += sun;
    if is_soft { under += sun_through(in.world, normal, surface.softness); }
    if is_thin { lit += through * sun_on(in.world, -normal); }
    let of_lamps = LitSide(
        normal, eye, matt, select(vec3f(0), through, is_thin), reflection, roughness);
    var left = vec4u(0);
    if are_many() { lit += many_lamps_on(of_lamps, in.world); } else { left = lamps_near(in.clip); }
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        let ray = lamp_at(index, in.world, normal);
        var sent = shine_of(surface, eye, ray.toward, roughness, ray.width, reflection);
        if is_fuzzy { sent += surface.sheen * sheen(normal, eye, ray.toward); }
        lit += sent * ray.light;
        under += ray.light;
        if is_soft { under += lamp_through(lamps[index], in.world, normal, surface.softness); }
        if is_thin { lit += through * lamp_at(index, in.world, -normal).light; }
    }
    return Sent(lit + surface.glow, under, (matt + shine + fuzz) * open);
}

fn seen(in: Corner, is_front: bool) -> Seen {
    let surface = surface_of(in, is_front);
    if !IS_CLEAN && surface.opacity < surface.cutoff { discard; }
    let alpha = select(1.0, surface.opacity, surface.is_thin);
    if surface.is_unlit {
        return Seen(vec4f(through_fog(surface.color, in.world), alpha), vec4f(0, 0, 0, alpha));
    }
    let sent = sent_of(in, surface);
    let whole = sent.light + sent.under * surface.color * (1 - saturate(surface.metallic));
    return seen_in_room(vec4f(through_fog(whole, in.world), alpha), sent.share, in.world);
}

// For `soft.wgsl`: the light that stays on the surface, the light that went into it with how far red goes, and the
// root of its colour with how much less green and blue go.
struct Apart {
    @location(0) light: vec4f,
    @location(1) under: vec4f,
    @location(2) color: vec4f,
}

fn apart_of(in: Corner, surface: Surface) -> Apart {
    if !IS_CLEAN && surface.opacity < surface.cutoff { discard; }
    if surface.is_unlit { return Apart(vec4f(through_fog(surface.color, in.world), 1), vec4f(0), vec4f(0)); }
    let sent = sent_of(in, surface);
    let matt = surface.color * (1 - saturate(surface.metallic));
    if surface.softness.r <= 0 {
        return Apart(vec4f(through_fog(sent.light + sent.under * matt, in.world), 1), vec4f(0), vec4f(0));
    }
    let less = vec2u(saturate(surface.softness.gb / surface.softness.r) * 15 + 0.5);
    let color = vec4f(sqrt(saturate(matt * fog_before(in.world).a)), f32(less.x * 16 + less.y) / 255);
    return Apart(vec4f(through_fog(sent.light, in.world), 1), vec4f(sent.under, surface.softness.r), color);
}

@fragment
fn light_apart(in: Corner, @builtin(front_facing) is_front: bool) -> Apart {
    var apart = Apart(vec4f(0), vec4f(0), vec4f(0));
    if always() { apart = apart_of(in, surface_of(in, is_front)); }
    return apart;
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
    let surface = surface_of(in, is_front);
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
