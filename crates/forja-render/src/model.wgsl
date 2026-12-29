struct Material {
    base_color: vec4f,
    emissive: vec4f,
    metallic: f32,
    roughness: f32,
    relief: f32,
    occlusion: f32,
    alpha_cutoff: f32,
    is_see_through: f32,
    is_unlit: f32,
}
@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var base_texture: texture_2d<f32>;
@group(1) @binding(2) var base_sampler: sampler;
@group(1) @binding(3) var metal_rough_texture: texture_2d<f32>;
@group(1) @binding(4) var metal_rough_sampler: sampler;
@group(1) @binding(5) var normal_texture: texture_2d<f32>;
@group(1) @binding(6) var normal_sampler: sampler;
@group(1) @binding(7) var occlusion_texture: texture_2d<f32>;
@group(1) @binding(8) var occlusion_sampler: sampler;
@group(1) @binding(9) var emissive_texture: texture_2d<f32>;
@group(1) @binding(10) var emissive_sampler: sampler;

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) tint: vec3f,
    // 1 for models with bones.
    @location(5) @interpolate(flat) is_figure: f32,
}

// Light a surface that is not metal reflects when seen from the front.
const PLAIN_REFLECTION = 0.04;
// The share of the light on the other side of a see-through surface that comes out of this one, as in
// the glass of a lantern.
const GOES_THROUGH = 0.5;
// A smaller one makes a highlight too small to see.
const MIN_ROUGHNESS = 0.05;

struct Vertex {
    @builtin(vertex_index) corner: u32,
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
}

fn corner_of(in: Vertex, place: Place) -> Corner {
    let rows = rows_of(place);
    let world = vec4f(in.position, 1) * rows;
    var out: Corner;
    out.clip = view.view_projection * vec4f(world, 1);
    out.world = world;
    out.normal = vec4f(in.normal, 0) * rows;
    out.uv = in.uv;
    out.color = in.color * place.tint;
    out.tint = place.tint.rgb;
    return out;
}

@vertex
fn vertex(in: Vertex, place: Place) -> Corner {
    return corner_of(in, place);
}

fn posed_corner_of(in: Vertex, place: Place, hold: Hold) -> Corner {
    let pose = pose_of(hold, place.first_bone);
    var position = in.position;
    var normal = in.normal;
    shape(&position, &normal, in.corner, place.first_bone);
    var posed = in;
    posed.position = vec4f(position, 1) * pose;
    posed.normal = turn_normal(normal, pose);
    var out = corner_of(posed, place);
    out.is_figure = 1;
    return out;
}

@vertex
fn vertex_with_bones(in: Vertex, place: Place, hold: Hold) -> Corner {
    return posed_corner_of(in, place, hold);
}

@vertex
fn vertex_moved(in: Vertex, place: Place, step: Step) -> Moved {
    let corner = corner_of(in, place);
    return moved_from(corner.clip, corner.world, step);
}

@vertex
fn vertex_with_bones_moved(in: Vertex, place: Place, hold: Hold, step: Step) -> Moved {
    let corner = posed_corner_of(in, place, hold);
    let at = hold.bones + place.first_bone;
    let pose = last_bones[at.x] * hold.weights.x + last_bones[at.y] * hold.weights.y
        + last_bones[at.z] * hold.weights.z + last_bones[at.w] * hold.weights.w;
    let shaped = last_shape(in.position, in.corner, place.first_bone);
    let last = vec4f(vec4f(shaped, 1) * pose, 1) * rows_of(place);
    return moved_from(corner.clip, last, step);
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

// How much of the light around a surface sends to the eye: the fit of Brian Karis for phones.
fn reflected_share(to_eye: f32, roughness: f32, reflection: vec3f) -> vec3f {
    let r = roughness * vec4f(-1, -0.0275, -0.572, 0.022) + vec4f(1, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * to_eye)) * r.x + r.y;
    return reflection * (-1.04 * a + r.z) + 1.04 * a + r.w;
}

// The bright edge of a figure in a drawing, which tells it from what is behind: the light from above
// where the surface turns away from the eye, as in Team Fortress 2.
fn edge_light(place: vec3f, normal: vec3f, eye: vec3f) -> vec3f {
    let turned = 1 - saturate(dot(normal, eye));
    let edge = smoothstep(0.55, 0.75, turned) * saturate(normal.y * 0.5 + 0.5);
    return light_around(place, vec3f(0, 1, 0)) * edge * 0.6;
}

// What a pixel shows of its surface, before any light.
struct Surface {
    base: vec4f,
    // Where it looks, with its relief.
    normal: vec3f,
    roughness: f32,
    // The colour of its light from below, and the share that it reflects seen from the front.
    matt: vec3f,
    reflection: vec3f,
    // How much of the light from all sides arrives.
    open: f32,
}

// Textures a little sharper when the picture is enlarged later. As sharp as the large picture would
// need, thin lines in them break, unless several pictures, each a little moved, are joined.
fn sharpness() -> f32 {
    let is_joined = any(view.style.zw != vec2f(0));
    return select(0.5 * log2(view.style.y), log2(view.style.y) - 1.0, is_joined);
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    let finer = sharpness();
    let metal_rough = textureSampleBias(metal_rough_texture, metal_rough_sampler, in.uv, finer);
    var relief = textureSampleBias(normal_texture, normal_sampler, in.uv, finer).xyz * 2 - 1;
    // A compressed one only has two numbers.
    if relief.z == -1 { relief.z = sqrt(max(1 - dot(relief.xy, relief.xy), 0)); }
    let shade = textureSampleBias(occlusion_texture, occlusion_sampler, in.uv, finer).r;
    let base = textureSampleBias(base_texture, base_sampler, in.uv, finer) * material.base_color * in.color;
    let surface_normal = normalize(in.normal);
    // Seen from behind, the pixels go the other way.
    let lean = select(-material.relief, material.relief, is_front);
    let bumped = add_relief(
        surface_normal, relief * vec3f(lean, lean, 1), in.world, in.uv);
    // In a drawing the relief would break the steps of the light into noise.
    let normal = select(surface_normal, bumped, material.relief != 0 && view.style.x == 0);
    let metallic = saturate(material.metallic * metal_rough.b);
    return Surface(
        base,
        select(-normal, normal, is_front),
        clamp(material.roughness * metal_rough.g, MIN_ROUGHNESS, 1.0),
        base.rgb * (1 - metallic),
        mix(vec3f(PLAIN_REFLECTION), base.rgb, metallic),
        min(mix(1.0, shade, material.occlusion), contact_at(in.clip)));
}

fn toward_eye(place: vec3f) -> vec3f {
    return normalize(view.eye.xyz - place * view.eye.w);
}

fn seen(in: Corner, is_front: bool) -> Seen {
    let glow = textureSampleBias(emissive_texture, emissive_sampler, in.uv, sharpness()).rgb;
    let surface = surface_of(in, is_front);
    let base = surface.base;
    if base.a < material.alpha_cutoff { discard; }
    let alpha = select(1.0, base.a, material.is_see_through > 0);
    if material.is_unlit > 0 {
        return Seen(vec4f(through_fog(base.rgb, in.world), alpha), vec4f(0, 0, 0, alpha));
    }

    let normal = surface.normal;
    let roughness = surface.roughness;
    let reflection = surface.reflection;
    let matt = surface.matt;
    let open = surface.open;
    let eye = toward_eye(in.world);
    let light = view.sun.xyz;
    let direct = matt + highlight(normal, eye, light, roughness, reflection);
    var ambient = base.rgb * view.ambient.rgb * open;
    let mirror = reflect(-eye, normal);
    let near = reflected(in.world, mirror, roughness);
    let shine = reflected_share(max(dot(normal, eye), 0), roughness, reflection);
    if view.ambient.w > 0 || near.a > 0 || has_around() {
        let far = mirrored_sky(in.world, mirror, roughness);
        let mirrored = near.rgb + far * (1 - near.a);
        var from_all = vec3f(0);
        let plain = select(-1.0, 1.0, is_front) * normalize(in.normal);
        if textureDimensions(remembered).x > 1 && MODEL_LIGHT == 1 {
            from_all = light_kept_on(in.clip, in.world, plain);
        } else {
            from_all = light_around(in.world, normal);
        }
        if textureDimensions(remembered).x > 1 && MODEL_LIGHT == 0 {
            // The memory knows the surface without its relief, which turns the light as the probes say.
            let bright = vec3f(0.2126, 0.7152, 0.0722);
            let turned = dot(from_all, bright) / max(dot(light_around(in.world, plain), bright), 0.0001);
            from_all = light_kept_on(in.clip, in.world, plain) * clamp(turned, 0.25, 4.0);
        }
        ambient = (matt * from_all + mirrored * shine) * open;
    }
    var lit = ambient + direct * sun_on(in.world, normal);
    let is_thin = material.is_see_through > 0;
    let through = matt * GOES_THROUGH;
    if is_thin { lit += through * sun_on(in.world, -normal); }
    let of_lamps = LitSide(
        normal, eye, matt, select(vec3f(0), through, is_thin), reflection, roughness);
    var left = vec4u(0);
    if are_many() { lit += many_lamps_on(of_lamps, in.world, in.clip); } else { left = lamps_near(in.clip); }
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        let ray = lamp_at(index, in.world, normal);
        let sent = matt
            + highlight(normal, eye, ray.toward, roughness, reflection);
        lit += sent * ray.light;
        if is_thin { lit += through * lamp_at(index, in.world, -normal).light; }
    }
    if view.style.x * in.is_figure > 0 { lit += edge_light(in.world, normal, eye); }
    let whole = lit + glow * material.emissive.rgb * in.tint;
    return seen_in_room(vec4f(through_fog(whole, in.world), alpha), (matt + shine) * open, in.world);
}

@fragment
fn fragment(in: Corner, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    return seen(in, is_front).light;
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
    if surface.base.a < material.alpha_cutoff { discard; }
    if material.is_unlit > 0 { return Seen(vec4f(0), vec4f(0)); }
    let facing = max(dot(surface.normal, toward_eye(in.world)), 0);
    let share = reflected_share(facing, surface.roughness, surface.reflection) * surface.open;
    return Seen(vec4f(surface.normal, surface.roughness), vec4f(share * fog_before(in.world).a, 1));
}

// Leaves out the holes of the surface.
@fragment
fn shadow(in: Corner) {
    let base = textureSample(base_texture, base_sampler, in.uv).a * material.base_color.a * in.color.a;
    if base < material.alpha_cutoff { discard; }
}
