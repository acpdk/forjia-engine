// What fills a box with a material of the game, such as smoke. A ray goes from the camera through the box
// and adds what it crosses. It goes after `at.wgsl`, and the file of the game says what there is with `inside`.

// What there is at a place of the box. The materials of a game fill it.
struct Inside {
    // How much it hides in a metre, as the exponent of e: with 3, a metre hides nearly all.
    thick: f32,
    // Linear RGB.
    color: vec3f,
    // The share of the light that reaches it, such as less in the folds of a cloud, from 0 to 1.
    open: f32,
    // Light of its own, as bright as it looks where nothing is seen through it.
    glow: vec3f,
}

// The light in the box, multiplied by how much there is, and that. So the places without anything, which
// may be behind a wall, add nothing to those beside them. Where it is 0, a ray does not ask for more.
@group(2) @binding(0) var lights: texture_3d<f32>;
// The depth of the solid things.
@group(2) @binding(1) var depths: texture_depth_2d;
@group(2) @binding(2) var new_lights: texture_storage_3d<rgba16float, write>;

// Places where the light looks for something on its way, and metres to the first one. Each one is
// farther from the one before.
const LOOKS = 6;
const FIRST_LOOK = 0.3;
const FARTHER = 1.5;
// Light turns many times inside before it leaves, so it gets deeper than a straight ray.
const DEEPER = 0.12;
const DEEP_SHARE = 0.35;
// Of the light on a surface that faces it, what a cloud sends to each side.
const TO_EACH_SIDE = 0.8;
// Metres between two places that a ray looks at, at least, and how many there are at most.
const NEAREST_LOOKS = 0.1;
const MOST_LOOKS = 72.0;
// With less than this left to see, what is behind does not matter.
const HIDDEN = 0.01;

// A box, as one strip of triangles.
@vertex
fn vertex_filled(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let bit = 1u << index;
    let at = vec3f(f32((0x287au & bit) != 0), f32((0x02afu & bit) != 0), f32((0x31e3u & bit) != 0));
    let box = coats.all[0];
    let world = box.middle.xyz + turn(box.turn, (at - 0.5) * box.size.xyz);
    return view.view_projection * vec4f(world, 1);
}

fn into_box(way: vec3f) -> vec3f {
    let turned = coats.all[0].turn;
    return turn(vec4f(-turned.xyz, turned.w), way);
}

var<private> is_for_light = false;

// Whether only `thick` is wanted, to know how much light gets through. It needs no small details.
fn for_light() -> bool {
    return is_for_light;
}

fn filled_at(world: vec3f) -> Inside {
    var found = inside(
        at_of(world, toward_eye(world), vec2f(0), 0), Inside(0, coats.all[0].color.rgb, 1, vec3f(0)));
    found.thick = max(found.thick, 0.0);
    return found;
}

// The share of light that arrives from a direction, at most from so far.
fn through_filled(world: vec3f, toward: vec3f, most: f32) -> f32 {
    let box = coats.all[0];
    let own = into_box(world - box.middle.xyz);
    let way = into_box(toward);
    var hidden = 0.0;
    var away = 0.0;
    var next = FIRST_LOOK;
    for (var index = 0; index < LOOKS && away < most; index++) {
        let step = min(next, most - away);
        let along = away + step / 2;
        // Nothing is outside.
        if any(abs(own + way * along) > box.size.xyz / 2) { break; }
        hidden += filled_at(world + toward * along).thick * step;
        away += step;
        next *= FARTHER;
    }
    return mix(exp(-hidden), exp(-hidden * DEEPER), DEEP_SHARE);
}

@compute @workgroup_size(4, 4, 4)
fn light_filled(@builtin(global_invocation_id) id: vec3u) {
    let cells = textureDimensions(new_lights);
    if any(id >= cells) { return; }
    is_for_light = true;
    let box = coats.all[0];
    let own = ((vec3f(id) + 0.5) / vec3f(cells) - 0.5) * box.size.xyz;
    let place = box.middle.xyz + turn(box.turn, own);
    var thick = filled_at(place).thick;
    for (var index = 0u; index < 8 && thick <= 0; index++) {
        // Something small may be only in a corner.
        let corner = vec3f((vec3u(index) >> vec3u(0, 1, 2)) & vec3u(1)) - 0.5;
        thick = filled_at(place + turn(box.turn, corner * box.size.xyz / vec3f(cells))).thick;
    }
    if thick <= 0 {
        textureStore(new_lights, id, vec4f(0));
        return;
    }
    // The light from all sides comes from the nearest edge.
    let above = through_filled(place, vec3f(0, 1, 0), 100);
    let beside = (through_filled(place, vec3f(1, 0, 0), 100) + through_filled(place, vec3f(-1, 0, 0), 100)
        + through_filled(place, vec3f(0, 0, 1), 100) + through_filled(place, vec3f(0, 0, -1), 100)) / 4;
    var light = light_around(place, vec3f(0, 1, 0)) * above * 0.5
        + light_around(place, vec3f(0, -1, 0)) * beside * 0.5;
    var direct = vec3f(0);
    let sun = sun_at(place, vec3f(0), true);
    if sun > 0 { direct += view.sun_color.rgb * sun * through_filled(place, view.sun.xyz, 100); }
    if view.sky_top.w > 0 {
        for (var index = 0u; index < 128; index++) {
            let lamp = lamps[index];
            let away = lamp.place - place;
            let distance = length(away);
            // Those that do not exist reach nothing.
            if distance >= lamp.reach { continue; }
            let arrives = lamp_share(lamp, distance, 0.5) * lamp_shadow(lamp, -away, vec3f(0));
            if arrives <= 0 { continue; }
            direct += lamp.color.rgb * arrives * through_filled(place, away / max(distance, 0.0001), distance);
        }
    }
    light += direct * TO_EACH_SIDE;
    // The root, so that the thin edge of a cloud counts too.
    let share = min(sqrt(thick), 1.0);
    textureStore(new_lights, id, vec4f(light * share, share));
}

@fragment
fn fragment_filled(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let size = view.air.zw;
    let at = clip.xy / size;
    let column = column_at(vec2f(at.x * 2 - 1, 1 - at.y * 2));
    let toward = column.toward;
    // The part of the ray inside the box.
    let box = coats.all[0];
    let from_ = into_box(column.start - box.middle.xyz);
    let way = into_box(toward);
    let slow = select(way, vec3f(0.000001), abs(way) < vec3f(0.000001));
    let one = (-box.size.xyz / 2 - from_) / slow;
    let other = (box.size.xyz / 2 - from_) / slow;
    let first = min(one, other);
    let last = max(one, other);
    let start = max(max(first.x, first.y), max(first.z, 0.0));
    var end = min(last.x, min(last.y, last.z));
    // The depth is measured straight ahead.
    let front = select(-view.eye.xyz, normalize(transpose(view.view_projection)[3].xyz), view.eye.w > 0);
    let solid = metres_away(textureLoad(depths, vec2i(clip.xy), 0));
    end = min(end, solid / max(dot(toward, front), 0.0001));
    if end <= start { return vec4f(0); }

    let length = end - start;
    let looks = clamp(ceil(length / NEAREST_LOOKS), 1.0, MOST_LOOKS);
    let step = length / looks;
    // When several pictures are joined, each one looks at other places.
    let shift = fract((view.style.z * size.x + view.style.w * size.y) * 0.618 + 0.5);
    var sum = vec3f(0);
    var seen = 1.0;
    var middle = 0.0;
    // Where nothing is near, it goes on faster, but not over a whole cell.
    let cells = box.size.xyz / vec3f(textureDimensions(lights));
    let faster = max(step, min(cells.x, min(cells.y, cells.z)) / 2);
    var next = start + shift * step;
    while next < end {
        let away = next;
        let place = (from_ + way * away) / box.size.xyz + 0.5;
        let light = textureSampleLevel(lights, reflection_sampler, place, 0);
        next += select(step, faster, light.a <= 0);
        if light.a <= 0 { continue; }
        let found = filled_at(column.start + toward * away);
        if found.thick <= 0 { continue; }
        let left = exp(-found.thick * step);
        let part = seen * (1 - left);
        sum += (light.rgb / max(light.a, 0.0001) * found.open * found.color + max(found.glow, vec3f(0))) * part;
        middle += away * part;
        seen *= left;
        if seen < HIDDEN {
            // What is left has the light of the rest, so that nothing gets darker here.
            sum /= 1 - seen;
            middle /= 1 - seen;
            seen = 0.0;
            break;
        }
    }
    let hides = 1 - seen;
    if hides <= 0 { return vec4f(0); }
    // The fog before it.
    let fog = fog_before(column.start + toward * middle / hides);
    return vec4f(sum * fog.a + fog.rgb * hides, hides);
}
