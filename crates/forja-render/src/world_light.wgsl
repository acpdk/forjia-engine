// The light that each cell with a surface sends to both of its sides, so that the rays that meet it
// compute none.
struct Lit {
    normal: u32,
    // Of the side that looks at `normal`, and of the other.
    front: u32,
    back: u32,
    // Only what came straight.
    front_once: u32,
    back_once: u32,
    // With what bounced once.
    front_again: u32,
    back_again: u32,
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

// Where the distance to a thing grows, times twice the step.
fn slope_at(thing: u32, place: vec3f, step: f32) -> vec3f {
    return vec3f(
        distance_to(thing, place + vec3f(step, 0, 0)) - distance_to(thing, place - vec3f(step, 0, 0)),
        distance_to(thing, place + vec3f(0, step, 0)) - distance_to(thing, place - vec3f(0, step, 0)),
        distance_to(thing, place + vec3f(0, 0, step)) - distance_to(thing, place - vec3f(0, 0, step)),
    );
}

fn surface_in(cell: vec3i, level: i32) -> Surface {
    let index = cell_index(cell, level);
    let thing = 65535 - (cells[index] & 65535);
    let middle = cell_middle(cell, level);
    let step = max(levels[level].w, own_cell(thing)) * 0.25;
    var slope = slope_at(thing, middle, step);
    // In the middle of a thin wall both sides are as near, so it looks from a little aside.
    if length(slope) < step { slope = slope_at(thing, middle + vec3f(0.11, 0.07, 0.05) * step, step * 0.04); }
    let steep = length(slope);
    let normal = select(vec3f(0, 1, 0), slope / steep, steep > 0.00001);
    return Surface(thing, middle - normal * distance_to(thing, middle), normal);
}

fn has_surface(cell: vec3i, level: i32) -> bool {
    return cells_to_surface(cells[cell_index(cell, level)]) < TOUCHES;
}

var<workgroup> is_due: u32;

// Whether a lamp that changed reaches a group of cells.
fn meets_lamp(group: vec3i, level: i32) -> bool {
    let side = levels[level].w;
    let middle = levels[level].xyz + (vec3f(group) + 0.5) * 4 * side;
    for (var index = 0; index < i32(recall(M_LAMPS)); index++) {
        let at = M_LAMP + index * 4;
        let place = vec3f(bitcast<f32>(recall(at)), bitcast<f32>(recall(at + 1)), bitcast<f32>(recall(at + 2)));
        if distance(place, middle) < bitcast<f32>(recall(at + 3)) + side * 4 { return true; }
    }
    return false;
}

@compute @workgroup_size(4, 4, 4)
fn light_up(
    @builtin(global_invocation_id) id: vec3u,
    @builtin(workgroup_id) group: vec3u,
    @builtin(local_invocation_index) order: u32,
) {
    let level = i32(box.x);
    let cell = vec3i(id);
    let own = place_in(vec3i(group), level);
    let kept = M_CELLS_PATH + own * MASK;
    if order == 0 {
        let block = block_of(cell_index(cell, level));
        let is_new = (recall(M_CHANGED + block / 32) >> u32(block % 32) & 1) != 0;
        let due = recall(M_WHOLE + level) != 0 || recall(M_SKY) != 0 || is_new || meets(kept, M_CHANGED) || meets_lamp(vec3i(group), level);
        is_due = u32(due);
        if due { atomicStore(&memory[M_CELLS_NEW + own], recall(M_STAMP)); count(0); }
    }
    if workgroupUniformLoad(&is_due) == 0 { return; }
    if has_surface(cell, level) {
        let surface = surface_in(cell, level);
        let skin = skin_at(surface.thing, surface.place);
        let index = cell_index(cell, level);
        let normal = pack4x8snorm(vec4f(surface.normal, 0));
        let front = pack_light(skin.color * straight(surface.place, surface.normal, level) + skin.glow);
        let back = pack_light(skin.color * straight(surface.place, -surface.normal, level) + skin.glow);
        let before = lit[index];
        if normal != before.normal || !is_close(front, before.front_once) || !is_close(back, before.back_once) {
            lit[index].normal = normal;
            lit[index].front_once = front;
            lit[index].back_once = back;
            mark(M_BIT_ONCE, index);
        }
    }
    workgroupBarrier();
    if order < u32(MASK) { atomicStore(&memory[kept + i32(order)], atomicLoad(&path[order])); }
}

// Whether a probe that lights this group of cells is new, in its box or in the larger ones where it
// is near an edge.
fn has_new_probe(group: vec3i, first: i32, probes_new: i32) -> bool {
    let middle = levels[first].xyz + (vec3f(group) + 0.5) * 4 * levels[first].w;
    let stamp = recall(M_STAMP);
    for (var level = first; level < LEVELS; level++) {
        let at = vec3i(floor((middle - levels[level].xyz) / (levels[level].w * 4)));
        for (var index = 0; index < 27; index++) {
            let probe = at + vec3i(index % 3, index / 3 % 3, index / 9) - 1;
            if any(probe < vec3i(0)) || any(probe >= PROBES) { continue; }
            if recall(probes_new + place_in(probe, level)) == stamp { return true; }
        }
        if all(at > vec3i(1)) && all(at < PROBES - 2) { return false; }
    }
    return false;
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
fn bounce(
    @builtin(global_invocation_id) id: vec3u,
    @builtin(workgroup_id) group: vec3u,
    @builtin(local_invocation_index) order: u32,
) {
    let level = i32(box.x);
    let cell = vec3i(id);
    if order == 0 {
        let is_new = recall(M_CELLS_NEW + place_in(vec3i(group), level)) == recall(M_STAMP);
        is_due = u32(is_new || has_new_probe(vec3i(group), level, select(M_PROBE_NEW, M_PROBE_AGAIN, box.z == 1)));
        if is_due != 0 { count(4); }
    }
    if workgroupUniformLoad(&is_due) == 0 { return; }
    if !has_surface(cell, level) { return; }
    let surface = surface_in(cell, level);
    let color = skin_at(surface.thing, surface.place).color;
    let index = cell_index(cell, level);
    let before = lit[index];
    let front = pack_light(unpack_light(before.front_once) + color * arrived(surface.place, surface.normal, level));
    let back = pack_light(unpack_light(before.back_once) + color * arrived(surface.place, -surface.normal, level));
    if box.z == 0 {
        if !is_close(front, before.front_again) || !is_close(back, before.back_again) {
            lit[index].front_again = front;
            lit[index].back_again = back;
            mark(M_BIT_AGAIN, index);
        }
    } else if !is_close(front, before.front) || !is_close(back, before.back) {
        lit[index].front = front;
        lit[index].back = back;
        mark(M_BIT, index);
    }
}
