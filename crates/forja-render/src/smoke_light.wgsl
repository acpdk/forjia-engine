// The light in a smoke, in cells twice as large as those of `amounts`. It changes little from one
// place to the next, so each pixel only has to read it.

// The light, multiplied by how much smoke there is, and that. So the cells without smoke, which may
// be behind a wall, add nothing to those beside them.
@group(1) @binding(2) var lights: texture_storage_3d<rgba16float, write>;

// Places where the light looks for smoke on its way, and metres to the first one. Each one is
// farther from the one before.
const LOOKS = 6;
const FIRST_LOOK = 0.3;
const FARTHER = 1.5;
// Light that enters a smoke turns many times before it leaves, so it gets deeper than a straight ray.
const DEEPER = 0.12;
const DEEP_SHARE = 0.35;
// Of the light on a surface that faces it, what smoke sends to each side.
const TO_EACH_SIDE = 0.8;

// The share of light that arrives through the smoke from a direction, at most from so far.
fn through_smoke(place: vec3f, toward: vec3f, most: f32) -> f32 {
    var sum = 0.0;
    var away = 0.0;
    var next = FIRST_LOOK;
    for (var index = 0; index < LOOKS && away < most; index++) {
        let step = min(next, most - away);
        sum += smoothstep(EDGE.x, EDGE.y, amount_at(place + toward * (away + step / 2))) * step;
        away += step;
        next *= FARTHER;
    }
    let hidden = sum * smoke.color.w;
    return mix(exp(-hidden), exp(-hidden * DEEPER), DEEP_SHARE);
}

@compute @workgroup_size(4, 4, 4)
fn light_smoke(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(lights);
    if any(id >= size) { return; }
    let place = smoke.corner.xyz + (vec3f(id) + 0.5) / vec3f(size) * smoke.size.xyz;
    let amount = amount_at(place);
    if amount <= 0 {
        textureStore(lights, id, vec4f(0));
        return;
    }
    // The light from all sides comes from the nearest edge.
    let above = through_smoke(place, vec3f(0, 1, 0), 100);
    let beside = (through_smoke(place, vec3f(1, 0, 0), 100) + through_smoke(place, vec3f(-1, 0, 0), 100)
        + through_smoke(place, vec3f(0, 0, 1), 100) + through_smoke(place, vec3f(0, 0, -1), 100)) / 4;
    var light = light_around(place, vec3f(0, 1, 0)) * above * 0.5
        + light_around(place, vec3f(0, -1, 0)) * beside * 0.5;
    var direct = vec3f(0);
    let sun = sun_at(place, vec3f(0), true);
    if sun > 0 { direct += view.sun_color.rgb * sun * through_smoke(place, view.sun.xyz, 100); }
    if view.sky_top.w > 0 {
        for (var index = 0u; index < 128; index++) {
            let lamp = lamps[index];
            let away = lamp.place - place;
            let distance = length(away);
            // Those that do not exist reach nothing.
            if distance >= lamp.reach { continue; }
            let arrives = lamp_share(lamp, distance, 0.5) * lamp_shadow(lamp, -away, vec3f(0));
            if arrives <= 0 { continue; }
            direct += lamp.color.rgb * arrives * through_smoke(place, away / max(distance, 0.0001), distance);
        }
    }
    light += direct * TO_EACH_SIDE;
    textureStore(lights, id, vec4f(light * amount, amount));
}
