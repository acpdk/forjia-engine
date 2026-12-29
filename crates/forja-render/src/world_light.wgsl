// The light that each cell with a surface sends to both of its sides, so that the rays that meet it
// compute none.
struct Lit {
    normal: u32,
    // Of the side that looks at `normal`, and of the other.
    front: u32,
    back: u32,
}
@group(1) @binding(3) var<storage, read_write> lit: array<Lit>;
// The box to light.
@group(1) @binding(5) var<uniform> box: vec4u;

// Cells from a surface to where its rays begin, so that they do not meet it.
const RAISED = 1.6;

struct Surface {
    thing: u32,
    place: vec3f,
    normal: vec3f,
}

// The light that comes straight from the sun and the lamps.
fn straight(place: vec3f, normal: vec3f, level: i32) -> vec3f {
    let side = levels[level].w;
    let start = place + normal * side * RAISED;
    var sum = vec3f(0);
    let facing = dot(normal, view.sun.xyz);
    if facing > 0 && any(view.sun_color.rgb > vec3f(0)) {
        if trace(start, view.sun.xyz, level, 10000).cell < 0 { sum = view.sun_color.rgb * facing; }
    }
    for (var index = 0; index < 128; index++) {
        let lamp = lamps[index];
        // They are together at the beginning.
        if lamp.reach <= 0 { break; }
        let ray = lamp.place - place;
        let away = length(ray);
        // A cell is lit as a whole, so a lamp very near it is not a point.
        let light = lamp.color.rgb * lamp_share(lamp, away, side / 2);
        let falls = dot(ray, normal) / max(away, 0.0001);
        if falls <= 0 || light.r + light.g + light.b <= 0 { continue; }
        let path = lamp.place - start;
        // What holds the lamp casts no shadow of it.
        let reach = length(path) - side;
        if lamp.color.w > 0 && reach > 0 {
            if trace(start, normalize(path), level, reach).cell >= 0 { continue; }
        }
        sum += light * falls;
    }
    return sum;
}

fn surface_in(cell: vec3i, level: i32) -> Surface {
    let index = cell_index(cell, level);
    let thing = 65535 - (cells[index] & 65535);
    let middle = cell_middle(cell, level);
    let step = max(levels[level].w, own_cell(thing)) * 0.25;
    let slope = vec3f(
        distance_to(thing, middle + vec3f(step, 0, 0)) - distance_to(thing, middle - vec3f(step, 0, 0)),
        distance_to(thing, middle + vec3f(0, step, 0)) - distance_to(thing, middle - vec3f(0, step, 0)),
        distance_to(thing, middle + vec3f(0, 0, step)) - distance_to(thing, middle - vec3f(0, 0, step)),
    );
    let steep = length(slope);
    let normal = select(vec3f(0, 1, 0), slope / steep, steep > 0.0001);
    return Surface(thing, middle - normal * distance_to(thing, middle), normal);
}

fn has_surface(cell: vec3i, level: i32) -> bool {
    return cells_to_surface(cells[cell_index(cell, level)]) < TOUCHES;
}

@compute @workgroup_size(4, 4, 4)
fn light_up(@builtin(global_invocation_id) id: vec3u) {
    let level = i32(box.x);
    let cell = vec3i(id);
    if !has_surface(cell, level) { return; }
    let surface = surface_in(cell, level);
    let skin = skin_at(surface.thing, surface.place);
    lit[cell_index(cell, level)] = Lit(
        pack4x8snorm(vec4f(surface.normal, 0)),
        pack_light(skin.color * straight(surface.place, surface.normal, level) + skin.glow),
        pack_light(skin.color * straight(surface.place, -surface.normal, level) + skin.glow),
    );
}

// The light from all sides that this box and the larger ones know, so that a change in a smaller one
// does not reach them.
fn arrived(place: vec3f, normal: vec3f, level: i32) -> vec3f {
    let around = arriving_from(level, place, normal);
    let sky = select(view.ambient.rgb, sky_from(normal, 1), view.ambient.w > 0);
    return around.rgb + sky * (1 - around.a);
}

// Adds the light that the probes found, once.
@compute @workgroup_size(4, 4, 4)
fn bounce(@builtin(global_invocation_id) id: vec3u) {
    let level = i32(box.x);
    let cell = vec3i(id);
    if !has_surface(cell, level) { return; }
    let surface = surface_in(cell, level);
    let color = skin_at(surface.thing, surface.place).color;
    let index = cell_index(cell, level);
    let before = lit[index];
    let front = color * arrived(surface.place, surface.normal, level);
    let back = color * arrived(surface.place, -surface.normal, level);
    lit[index].front = pack_light(unpack_light(before.front) + front);
    lit[index].back = pack_light(unpack_light(before.back) + back);
}
