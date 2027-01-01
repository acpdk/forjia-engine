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
    // 1 for models with bones, and the number of its place.
    @location(5) @interpolate(flat) kind: vec2u,
    // Its place in the model before anything moves it, and how its shapes stretch it there.
    @location(6) rest: vec3f,
    @location(7) along: vec3f,
    @location(8) between: vec3f,
}

struct Vertex {
    @builtin(vertex_index) corner: u32,
    @builtin(instance_index) place: u32,
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
}

fn corner_of(in: Vertex, place: Place) -> Corner {
    let rows = rows_of(place);
    let rest = Bent(vec4f(in.position, 1) * rows, vec4f(in.normal, 0) * rows);
    let bent = bent_corner(rest, in.uv, in.place, false);
    var out: Corner;
    out.clip = view.view_projection * vec4f(bent.world, 1);
    out.world = bent.world;
    out.normal = bent.normal;
    out.uv = in.uv;
    out.color = in.color * place.tint;
    out.tint = place.tint.rgb;
    out.kind = vec2u(0, in.place);
    out.rest = in.position;
    return out;
}

// Where a corner that was at `world` in the last picture was after it bent.
fn last_corner(in: Vertex, place: Place, position: vec3f, normal: vec3f, world: vec3f) -> vec3f {
    if !BENDS { return world; }
    let rows = rows_of(place);
    let rest = Bent(vec4f(position, 1) * rows, vec4f(normal, 0) * rows);
    return bent_corner(rest, in.uv, in.place, true).world;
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
    out.kind.x = 1;
    out.rest = in.position;
    let strain = strain_of(in.corner, place.first_bone);
    out.along = strain.along;
    out.between = strain.between;
    return out;
}

@vertex
fn vertex_with_bones(in: Vertex, place: Place, hold: Hold) -> Corner {
    return posed_corner_of(in, place, hold);
}

@vertex
fn vertex_moved(in: Vertex, place: Place, step: Step) -> Moved {
    let corner = corner_of(in, place);
    return moved_from(corner.clip, last_corner(in, place, in.position, in.normal, corner.world), step);
}

@vertex
fn vertex_with_bones_moved(in: Vertex, place: Place, hold: Hold, step: Step) -> Moved {
    let corner = posed_corner_of(in, place, hold);
    let at = hold.bones + place.first_bone;
    let pose = last_bones[at.x] * hold.weights.x + last_bones[at.y] * hold.weights.y
        + last_bones[at.z] * hold.weights.z + last_bones[at.w] * hold.weights.w;
    let shaped = last_shape(in.position, in.corner, place.first_bone);
    let posed = vec4f(shaped, 1) * pose;
    let last = vec4f(posed, 1) * rows_of(place);
    let normal = turn_normal(in.normal, pose);
    return moved_from(corner.clip, last_corner(in, place, posed, normal, last), step);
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
    let normal = select(surface_normal, bumped, material.relief != 0);
    var out: Surface;
    out.color = base.rgb;
    out.opacity = base.a;
    out.normal = select(-normal, normal, is_front);
    out.metallic = material.metallic * metal_rough.b;
    out.roughness = material.roughness * metal_rough.g;
    out.shine = PLAIN_SHINE;
    out.glow = glow * material.emissive.rgb * in.tint;
    out.open = mix(1.0, shade, material.occlusion);
    out.cutoff = material.alpha_cutoff;
    out.is_thin = material.is_see_through > 0;
    out.is_unlit = material.is_unlit > 0;
    return out;
}
