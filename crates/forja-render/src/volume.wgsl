// The light in the fog, in cells that go away from the camera: `view.air` says how far, and
// `through_fog` reads them. It is the way of most engines since Wronski, but a cell keeps the colour
// that the fog has up to its end, because how thick it is there has an exact answer in each pixel.

@group(1) @binding(0) var cells: texture_storage_3d<rgba16float, write>;

// Fog sends more light onwards than back, so it shines around the sun: 0 would be the same to all
// sides, and 1 only onwards.
const ONWARDS = 0.5;
// Of the light on a surface that faces it, the part that fog sends to each side.
const TO_EACH_SIDE = 0.25;
// Cells away from the camera between two places where the light from all sides is computed. It takes
// the longest and changes little, so those between them have some of both.
const APART = 2u;

// How much more than to any other side goes on, with the cosine of the angle that it turns.
fn turned(cosine: f32) -> f32 {
    let one = 1 + ONWARDS * ONWARDS - 2 * ONWARDS * cosine;
    return (1 - ONWARDS * ONWARDS) / (one * sqrt(one));
}

// The light of a lamp that the fog at `place` sends towards the camera, which is there from it.
fn lamp_in_air(lamp: Lamp, place: vec3f, camera: vec3f, width: f32) -> vec3f {
    let away = lamp.place - place;
    let distance = length(away);
    let light = lamp.color.rgb * lamp_share(lamp, distance, width);
    if light.r + light.g + light.b <= 0 { return vec3f(0); }
    return light * lamp_shadow(lamp, -away, vec3f(0)) * turned(-dot(away, camera) / max(distance, 0.0001));
}

// The light from all sides at a place in the fog.
fn around_in_air(place: vec3f) -> vec3f {
    if has_prepared() {
        // The same as from above and from below, with one search.
        let all = prepared_on(prepared_at(place, vec3f(0)), vec3f(0));
        let up = vec3f(0, 1, 0);
        return (light_with(bounced(place, up), all, up) + light_with(bounced(place, -up), all, -up)) / 2;
    }
    return (light_around(place, vec3f(0, 1, 0)) + light_around(place, vec3f(0, -1, 0))) / 2;
}

// The light that the fog at `place` sends towards the camera, which is there from it.
fn light_in_air(place: vec3f, around: vec3f, camera: vec3f, pixel: vec4f, width: f32, sun: f32) -> vec3f {
    var one_way = view.sun_color.rgb * sun * turned(-dot(view.sun.xyz, camera));
    var left = vec4u(0);
    if !are_many() { left = lamps_near(pixel); }
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        one_way += lamp_in_air(lamps[index], place, camera, width);
    }
    if are_many() {
        let cell = lamps_of_cell(place);
        let chance = chances_at(pixel.xy).x;
        for (var index = 0u; index < looked_at(cell); index++) {
            let lamp = many_lamps[lamp_of_cell(cell, index, chance)];
            one_way += lamp_in_air(lamp, place, camera, width) * select(1.0, counts_for(cell), index >= ALWAYS);
        }
    }
    return view.fog.rgb * (around + one_way * TO_EACH_SIDE);
}

// The share of the sun in a cell: that of some places spread in it, because a shadow may end inside.
fn sun_in_cell(id: vec2f, start: f32, end: f32, shift: vec2f, deep: f32) -> f32 {
    var spots = array(vec2f(0.375, 0.125), vec2f(0.875, 0.375), vec2f(0.125, 0.625), vec2f(0.625, 0.875));
    var sum = 0.0;
    for (var index = 0; index < 4; index++) {
        let at = (id + fract(spots[index] + shift)) / vec2f(textureDimensions(cells).xy);
        let column = column_at(vec2f(at.x * 2 - 1, 1 - at.y * 2));
        let part = (f32(index) + deep) / 4;
        sum += sun_at(column.start + column.toward * mix(start, end, part), vec3f(0), 0);
    }
    return sum / 4;
}

@compute @workgroup_size(8, 8)
fn light_cells(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(cells);
    // When several pictures are joined, each one looks at another place of its cells.
    let shift = view.style.zw * view.air.zw;
    let at = (vec2f(id.xy) + 0.5 + shift) / vec2f(size.xy);
    let deep = fract(shift.x * 9.9 + 0.5);
    let column = column_at(vec2f(at.x * 2 - 1, 1 - at.y * 2));
    let pixel = vec4f(clamp(at, vec2f(0), vec2f(0.9999)) * view.air.zw, 0, 1);
    var sum = vec3f(0);
    var seen = 1.0;
    var start = 0.0;
    var before = vec3f(0);
    var after = around_in_air(column.start);
    for (var index = 0u; index < size.z; index++) {
        let end = cell_end(f32(index + 1) / f32(size.z));
        let place = column.start + column.toward * mix(start, end, deep);
        let sun = sun_in_cell(vec2f(id.xy), start, end, shift, deep);
        let part = index % APART;
        if part == 0 {
            before = after;
            after = around_in_air(column.start + column.toward * cell_end(f32(index + APART) / f32(size.z)));
        }
        let around = mix(before, after, (f32(part) + deep) / f32(APART));
        let light = light_in_air(place, around, -column.toward, pixel, end - start, sun);
        let left = seen_through(column.start, column.toward * end);
        sum += light * max(seen - left, 0);
        seen = min(left, seen);
        let hidden = 1 - seen;
        // Where there is almost no fog, that of this cell.
        textureStore(cells, vec3u(id.xy, index), vec4f(select(light, sum / hidden, hidden > 0.0001), 1));
        start = end;
    }
}
