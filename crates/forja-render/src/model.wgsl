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

// Textures a little sharper when the picture is enlarged later. As sharp as the large picture would
// need, thin lines in them break, unless several pictures, each a little moved, are joined.
fn sharpness() -> f32 {
    let is_joined = any(view.style.zw != vec2f(0));
    return select(0.5 * log2(view.style.y), log2(view.style.y) - 1.0, is_joined);
}

fn plain_surface(in: Corner, is_front: bool) -> Surface {
    let finer = sharpness();
    let metal_rough = textureSampleBias(metal_rough_texture, metal_rough_sampler, in.uv, finer);
    var relief = textureSampleBias(normal_texture, normal_sampler, in.uv, finer).xyz * 2 - 1;
    // A compressed one only has two numbers.
    if relief.z == -1 { relief.z = sqrt(max(1 - dot(relief.xy, relief.xy), 0)); }
    let shade = textureSampleBias(occlusion_texture, occlusion_sampler, in.uv, finer).r;
    let glow = textureSampleBias(emissive_texture, emissive_sampler, in.uv, finer).rgb;
    let base = textureSampleBias(base_texture, base_sampler, in.uv, finer) * material.base_color * in.color;
    let surface_normal = normalize(in.normal);
    // Seen from behind, the pixels go the other way.
    let lean = select(-material.relief, material.relief, is_front);
    let bumped = add_relief(
        surface_normal, relief * vec3f(lean, lean, 1), in.world, in.uv);
    // In a drawing the relief would break the steps of the light into noise.
    let normal = select(surface_normal, bumped, material.relief != 0 && view.style.x == 0);
    var out: Surface;
    out.color = base.rgb;
    out.opacity = base.a;
    out.normal = select(-normal, normal, is_front);
    out.metallic = material.metallic * metal_rough.b;
    out.roughness = material.roughness * metal_rough.g;
    out.glow = glow * material.emissive.rgb * in.tint;
    out.open = mix(1.0, shade, material.occlusion);
    out.cutoff = material.alpha_cutoff;
    out.is_thin = material.is_see_through > 0;
    out.is_unlit = material.is_unlit > 0;
    out.edge = in.is_figure;
    return out;
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    return plain_surface(in, is_front);
}

// Leaves out the holes of the surface.
@fragment
fn shadow(in: Corner) {
    let base = textureSample(base_texture, base_sampler, in.uv).a * material.base_color.a * in.color.a;
    if base < material.alpha_cutoff { discard; }
}
