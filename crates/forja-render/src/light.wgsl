// Put before every shader that draws things of the scene. `view.rs` writes the numbers.
struct View {
    view_projection: mat4x4f,
    // A place and 1, or a direction towards the camera and 0.
    eye: vec4f,
    // Where the camera is, and how much fog there is in a metre.
    place: vec4f,
    // Colour of the fog, and the share of a metre in which it gets thinner upwards.
    fog: vec4f,
    // The direction towards the sun, and 1 when images are moved to a whole pixel.
    sun: vec4f,
    // Its light, and how many of `shadow_maps` there are.
    sun_color: vec4f,
    // The light from all sides, and 1 when the sky takes its place.
    ambient: vec4f,
    // The last numbers of these are 1 when there are lamps, 1 when there is contact shade, and how
    // many `rooms` there are, or -1 while what the only one reflects is drawn.
    sky_top: vec4f,
    sky_horizon: vec4f,
    sky_ground: vec4f,
    // From the scene to each shadow map, the finest first.
    shadow_maps: array<mat4x4f, 4>,
    // Metres that a pixel of each shadow map measures.
    shadow_pixels: vec4f,
    // The first number is how many metres deep the first map is when it is of what matters, or 0. The second
    // is the share of the width of the final picture that is drawn before it is enlarged. The others say how much of the picture
    // everything is moved, to the right and down.
    style: vec4f,
    // From the scene to the last picture.
    last: mat4x4f,
    // For the light in the fog: 0 when it has only its colour, 1 when `cells_of_fog` have it, and -1
    // when only the light from all sides is known; how many metres away the cells end; and the
    // pixels of the picture.
    air: vec4f,
    // The middle and the radius of the ball around what matters, or 0.
    matters: vec4f,
    // 1 when `mirrors.wgsl` adds later what shiny surfaces reflect.
    mirrors: vec4f,
}
@group(0) @binding(0) var<uniform> view: View;
// The four maps, two by two.
@group(0) @binding(1) var shadows: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

struct Lamp {
    place: vec3f,
    reach: f32,
    // Light at one metre, and the pixels of a side of its shadow maps, or 0 without them.
    color: vec4f,
    // Where the maps begin for each axis, and which is the first.
    maps: vec4f,
    // 1 plus its row in `flat_shadows`, or 0 without one; and half its width there.
    flat_row: vec4f,
}
@group(0) @binding(3) var<uniform> lamps: array<Lamp, 128>;
// The lamps that reach each tile of the picture, one for each bit.
@group(0) @binding(4) var lamp_tiles: texture_2d<u32>;
// Pixels of a side of each tile, as in `lamps.rs`.
const LAMP_TILE = 32u;
// The maps of every lamp with shadows, six for each.
@group(0) @binding(6) var lamp_shadows: texture_depth_2d;

// Pixels of a side of each shadow map, as in `shadows.rs`.
const SHADOW_SIDE = 1024.0;
// Pixels at the edge of a map that are not used, because the smoothing reads the neighbours.
const SHADOW_MARGIN = 3.0;
// Pixels of the map that a place is away from its surface, so that it does not shade itself.
const RAISED_FOR_SUN = 1.5;
// The same in pixels of the picture: from far, what it shows of a model is simpler than what the sun sees, and is wrong
// by a part of one.
const RAISED_FROM_FAR = 1.0;

// Whether something may matter. Without it, the pipelines of `Stage` leave the soft shadows out: with the
// software driver of Mesa, only to ask took pictures 2 to 5 percent longer.
override KNOWS_SOFT: bool = false;
// Whether it matters where a surface looks. It does not for what only draws where things are.
override SHOWS_NORMALS: bool = true;
// Whether it draws samples whose depth `first_depth` already found, holes included.
override IS_CLEAN: bool = false;

// Always true, but a shader only finds it out while it runs. With several samples of each pixel, the software
// driver of Linux runs the whole shader also where everything is hidden, and leaves out only what is inside
// a condition.
fn is_drawn() -> bool {
    return view.sun_color.w >= 0;
}

// How wide the sun is seen, as a part of how far it is: 0.53 degrees.
const SUN_WIDTH = 0.0093;
// Places of the map that are read to know how far away what casts the shadow is, and how much farther than
// the edge they go, so that the edge ends before they stop finding it.
const FIND_SUN = 16;
const FIND_LAMP = 10;
const FIND_WIDER = 1.6;
// About how many places are read for a soft edge.
const EDGE_READS = 50.0;
// How much wider than half the edge the disc of those places is: what each one counts goes down to its rim,
// so a disc as wide as the edge would leave it too narrow.
const EDGE_WIDER = 1.6;
// Metres that something has to be in front of a place to shade it whole, so that what is almost flat does not
// jump between light and shadow.
const SHADES_WHOLE = 0.004;
// The most that half of a soft edge measures: pixels of the map of the sun, and the share of one of a lamp.
const SUN_SOFTEST = 18.0;
const LAMP_SOFTEST = 0.03;

// The place `index` of `count` that fill a disc evenly.
fn on_disc(index: i32, count: i32) -> vec2f {
    let turn = f32(index) * 2.3999632;
    return sqrt((f32(index) + 0.5) / f32(count)) * vec2f(cos(turn), sin(turn));
}

// Which pixels of a map a disc of `radius` pixels reads: one of `x` in each row, `y` further in each row than in
// the one before. The numbers keep the pixels that are near each other from sharing a row or a column, so that no
// edge passes many of them at once.
fn sieve_for(radius: f32) -> vec2i {
    let one_of = radius * radius * 3.1415927 / EDGE_READS;
    if one_of < 1.5 { return vec2i(1, 0); }
    if one_of < 3.5 { return vec2i(2, 1); }
    if one_of < 7.5 { return vec2i(5, 2); }
    if one_of < 13.5 { return vec2i(10, 3); }
    if one_of < 25.5 { return vec2i(17, 4); }
    return vec2i(34, 13);
}

// The light that arrives at `spot`, in pixels of a map, through a disc of `radius` pixels between `low` and `high`.
// The places that are read are always the same pixels of the map, and what each one counts goes down to nothing at
// the rim. Places that go with `spot` instead leave steps, and turning them leaves grain. The surface has
// `depth` at `spot` and changes by `slope` in each pixel, and what is 1 / `whole` in front of it shades it whole.
fn soft_edge(
    map: texture_depth_2d, spot: vec2f, low: vec2f, high: vec2f, radius: f32, depth: f32, slope: vec2f, whole: f32,
) -> f32 {
    let sieve = sieve_for(radius);
    var light = 0.0;
    var all = 0.0;
    for (var y = i32(ceil(spot.y - radius - 0.5)); y <= i32(spot.y + radius - 0.5); y++) {
        let down = f32(y) + 0.5 - spot.y;
        let half_row = sqrt(max(radius * radius - down * down, 0));
        let start = i32(ceil(spot.x - half_row - 0.5));
        // What is left to the first pixel of the row that is read. The large number keeps it above 0.
        let left = (sieve.x * 65536 - start - y * sieve.y) % sieve.x;
        for (var x = start + left; x <= i32(spot.x + half_row - 0.5); x += sieve.x) {
            let away = vec2f(f32(x) + 0.5 - spot.x, down);
            let share = 1 - dot(away, away) / (radius * radius);
            let near = textureLoad(map, vec2u(clamp(vec2f(f32(x), f32(y)), low, high)), 0);
            light += share * (1 - clamp((depth + dot(slope, away) - near) * whole, 0, 1));
            all += share;
        }
    }
    return eased(light / all);
}

// Both ends of the edge that something round leaves begin slowly.
fn eased(light: f32) -> f32 {
    return light * light * (3 - 2 * light);
}

// How much the depth of a flat surface that looks at `normal` changes in each pixel of the first map. Without it,
// a surface that is not straight to the sun shades itself in a wide edge.
fn slope_of(normal: vec3f) -> vec2f {
    let map = view.shadow_maps[0];
    let right = vec3f(map[0].x, map[1].x, map[2].x);
    let up = vec3f(map[0].y, map[1].y, map[2].y);
    let deeper = vec3f(map[0].z, map[1].z, map[2].z);
    // One almost along the light would change without end.
    let facing = min(dot(normal, deeper), -0.2 / view.style.x);
    let pixel = view.shadow_pixels[0] / view.style.x;
    return vec2f(-dot(normal, right), dot(normal, up)) / facing * pixel * pixel * SHADOW_SIDE / 2;
}

// How much of the sun reaches a place of the first map, with an edge as wide as the real sun gives it: fine
// where two things touch, and softer the farther it is from what casts it.
fn soft_sun(middle: vec2f, depth: f32, normal: vec3f) -> f32 {
    let spot = middle * 2 * SHADOW_SIDE;
    let high = vec2f(SHADOW_SIDE - 1);
    let slope = slope_of(normal);
    let whole = view.style.x / SHADES_WHOLE;
    var sum = 0.0;
    var shares = 0.0;
    // Those with something in front, and those where it shades the place whole.
    var count = 0;
    var hidden = 0;
    for (var index = 0; index < FIND_SUN; index++) {
        let away = on_disc(index, FIND_SUN) * SUN_SOFTEST * FIND_WIDER;
        let near = textureLoad(shadows, vec2u(clamp(spot + away, vec2f(0), high)), 0);
        let behind = depth + dot(slope, away) - near;
        if behind * whole > 0.5 {
            // Those near the rim count less, so that the edge does not change at once when one finds something.
            let share = 1 - f32(index) / f32(FIND_SUN);
            sum += behind * share;
            shares += share;
            count++;
            if behind * whole >= 1 { hidden++; }
        }
    }
    if count == 0 { return 1.0; }
    let metres = sum / shares * view.style.x;
    let radius = clamp(metres * SUN_WIDTH / 2 / view.shadow_pixels[0], 1.0, SUN_SOFTEST) * EDGE_WIDER;
    if hidden == FIND_SUN {
        // A narrow edge may be between those places.
        for (var index = 0; index < 4; index++) {
            let away = (vec2f(f32(index & 1), f32(index >> 1)) - 0.5) * radius;
            let near = textureLoad(shadows, vec2u(clamp(spot + away, vec2f(0), high)), 0);
            if (depth + dot(slope, away) - near) * whole >= 1 { hidden++; }
        }
        if hidden == FIND_SUN + 4 { return 0.0; }
    }
    return soft_edge(shadows, spot, vec2f(0), high, radius, depth, slope, whole);
}

// The smoothing of an edge reads both sides of a thin wall, so light would come in where the wall meets the
// floor. Where something that stands over the surface is only a few pixels of the map away towards the sun,
// the edge begins at it. `middle` and `depth` are those of the raised place.
fn beside_wall(light: f32, middle: vec2f, depth: f32, normal: vec3f, index: u32, raise: f32) -> f32 {
    let rows = transpose(view.shadow_maps[index]);
    let pixel = view.shadow_pixels[index];
    // The surface as the map sees it: to the right, down and away from the sun.
    let looks = vec3f(dot(normalize(rows[0].xyz), normal), -dot(normalize(rows[1].xyz), normal), -dot(view.sun.xyz, normal));
    let deep = length(rows[2].xyz) * pixel;
    let at = middle * 2 * SHADOW_SIDE;
    let first = floor(at) - 1;
    var wall = 0.0;
    for (var beside = 0; beside < 9; beside++) {
        let there = first + vec2f(f32(beside % 3), f32(beside / 3));
        let away = (depth - textureLoad(shadows, vec2i(there), 0)) / deep;
        // How far it is over the surface. What is round is under it, and does not shade itself.
        let over = dot(vec3f(there + 0.5 - at, -away), looks) + raise / pixel;
        // A pixel of the map comes and goes little by little, or its square would be seen.
        let aside = abs(there + 0.5 - at);
        let near = saturate(3 - 2 * max(aside.x, aside.y));
        if away > 0 { wall = max(wall, near * smoothstep(0.5, 1.0, over) * (1 - smoothstep(3.0, 8.0, away))); }
    }
    // What is mostly in the sun is beside something thinner than a pixel, not behind a wall.
    let least = wall * 0.85 * (1 - smoothstep(0.6, 0.8, light));
    return saturate((light - least) / (1 - least));
}

// Metres that a pixel of the picture covers at a place.
fn pixel_at(place: vec3f) -> f32 {
    let rows = transpose(view.view_projection);
    let away = dot(rows[3], vec4f(place, 1));
    return max(away, 0) * 2 / (length(rows[1].xyz) * max(view.air.w, 1));
}

// How much of the sun reaches a place whose surface looks at `normal`: 0 in the shadow, 1 outside.
// The edge of the shadow is softer with more pixels of its map around.
fn sun_at(place: vec3f, normal: vec3f, around: i32) -> f32 {
    let pixel = pixel_at(place);
    for (var index = 0u; index < u32(view.sun_color.w); index++) {
        // Away from the surface, so that it does not shade itself.
        let raise = max(view.shadow_pixels[index] * RAISED_FOR_SUN, pixel * RAISED_FROM_FAR);
        let raised = place + normal * raise;
        let seen = (view.shadow_maps[index] * vec4f(raised, 1)).xyz;
        if any(abs(seen.xy) > vec2f(1 - 2 * SHADOW_MARGIN / SHADOW_SIDE)) { continue; }
        let corner = vec2f(f32(index % 2), f32(index / 2));
        let middle = (vec2f(seen.x, -seen.y) * 0.5 + 0.5 + corner) / 2;
        // What has no side, such as smoke, is seen through and has no edge to soften.
        if KNOWS_SOFT && index == 0 && view.style.x > 0 && any(normal != vec3f(0)) { return soft_sun(middle, seen.z, normal); }
        var light = 0.0;
        for (var x = -around; x <= around; x++) {
            for (var y = -around; y <= around; y++) {
                let at = middle + vec2f(f32(x), f32(y)) / (2 * SHADOW_SIDE);
                light += textureSampleCompareLevel(shadows, shadow_sampler, at, seen.z);
            }
        }
        let side = f32(2 * around + 1);
        light /= side * side;
        if around == 0 || light <= 0 || light >= 1 { return light; }
        return beside_wall(light, middle, seen.z, normal, index, raise);
    }
    return 1.0;
}

// What a pixel of the picture looks at.
struct Column {
    start: vec3f,
    toward: vec3f,
}

// At a place of the picture, from -1 to 1.
fn column_at(corner: vec2f) -> Column {
    // The rows of the matrix are the right, the top and, with perspective, the front.
    let rows = transpose(view.view_projection);
    let right = rows[0].xyz / dot(rows[0].xyz, rows[0].xyz);
    let up = rows[1].xyz / dot(rows[1].xyz, rows[1].xyz);
    if view.eye.w > 0 {
        return Column(view.place.xyz, normalize(rows[3].xyz + right * corner.x + up * corner.y));
    }
    let middle = (view.view_projection * vec4f(view.place.xyz, 1)).xy;
    let away = corner - middle;
    return Column(view.place.xyz + right * away.x + up * away.y, -view.eye.xyz);
}

// The light of the fog, as `volume.wgsl` writes it.
@group(0) @binding(11) var cells_of_fog: texture_3d<f32>;

// Where the cells end that are a part of all, in metres. They are longer the farther they are.
fn cell_end(part: f32) -> f32 {
    return view.air.y * part * part;
}

// The colour of all the fog between the camera and a place at the end of `ray`.
fn color_of_fog(place: vec3f, ray: vec3f) -> vec3f {
    if view.air.x == 0 { return view.fog.rgb; }
    if view.air.x < 0 {
        let sky = (sky_from(vec3f(0, 1, 0), 1) + sky_from(vec3f(0, -1, 0), 1)) / 2;
        return view.fog.rgb * select(view.ambient.rgb, sky, view.ambient.w > 0);
    }
    let clip = view.view_projection * vec4f(place, 1);
    let at = vec2f(clip.x, -clip.y) / clip.w * 0.5 + 0.5;
    // Each cell has the colour of the fog up to its end.
    let deep = sqrt(length(ray) / view.air.y) - 0.5 / f32(textureDimensions(cells_of_fog).z);
    return textureSampleLevel(cells_of_fog, reflection_sampler, vec3f(at, deep), 0).rgb;
}

// How much of what is behind the fog between `place` and the end of `ray` is seen.
fn seen_through(place: vec3f, ray: vec3f) -> f32 {
    // The fog between two heights, which has an exact answer.
    let low = clamp(place.y * view.fog.w, -20, 20);
    let high = clamp((place.y + ray.y) * view.fog.w, -20, 20);
    let mean = select((exp(-low) - exp(-high)) / (ray.y * view.fog.w), exp(-(low + high) / 2), abs(high - low) < 0.01);
    return exp(-view.place.w * length(ray) * mean);
}

// The fog between `place` and the camera: the light that it adds, and how much of what is behind it
// is seen.
fn fog_before(place: vec3f) -> vec4f {
    if view.place.w == 0 { return vec4f(0, 0, 0, 1); }
    let toward = view.place.xyz - place;
    // Without perspective the camera is a plane.
    let ray = select(view.eye.xyz * dot(toward, view.eye.xyz), toward, view.eye.w > 0);
    let seen = seen_through(place, ray);
    return vec4f(color_of_fog(place, ray) * (1 - seen), seen);
}

fn through_fog(color: vec3f, place: vec3f) -> vec3f {
    let fog = fog_before(place);
    return fog.rgb + color * fog.a;
}

// Light of the sky that comes from around a direction: from it alone with a `width` of 0, and from
// the whole half of the sky that looks at it with 1.
fn sky_from(toward: vec3f, width: f32) -> vec3f {
    let height = saturate(toward.y);
    // How much of the way from the horizon to the top; the horizon is a narrow band.
    let climb = mix(sqrt(height), mix(0.6, 0.8, height), width);
    let above = mix(view.sky_horizon.rgb, view.sky_top.rgb, climb);
    let share = saturate(0.5 + toward.y / (2 * max(width, 0.01)));
    return mix(view.sky_ground.rgb, above, share);
}

// A box inside which light bounces, and what shines reflects what is seen from its middle.
struct Room {
    // From the scene to the box, whose sides are at -1 and 1.
    rows: array<vec4f, 3>,
    middle: vec4f,
}
// The smallest first.
@group(0) @binding(7) var<uniform> rooms: array<Room, 8>;
// What each one sees to all sides, folded in a square as an octahedron. Its small copies are what
// a rough surface reflects, up to the roughest.
@group(0) @binding(8) var reflections: texture_2d_array<f32>;
@group(0) @binding(9) var reflection_sampler: sampler;
// The share of a room around it in which its light turns into that of the sky.
const ROOM_EDGE = 0.1;
// Places along each side of a room where the light from all sides is known, as in `reflections.rs`.
const BOUNCES = 8.0;

fn room_count() -> i32 {
    return i32(abs(view.sky_ground.w));
}

// A place (with a 1) or a direction (with a 0) in the box of a room.
fn in_room(index: i32, it: vec4f) -> vec3f {
    let rows = rooms[index].rows;
    return vec3f(dot(rows[0], it), dot(rows[1], it), dot(rows[2], it));
}

// 1 inside, and less in the edge around it.
fn share_of_room(at: vec3f) -> f32 {
    let furthest = max(abs(at.x), max(abs(at.y), abs(at.z)));
    return saturate((1 + ROOM_EDGE - furthest) / ROOM_EDGE);
}

// Where a direction is in the folded square of `side` pixels. The middles of the pixels at the edge
// are the fold, so that the smoothing needs none beyond it.
fn fold(toward: vec3f, side: f32) -> vec2f {
    let flat = toward / (abs(toward.x) + abs(toward.y) + abs(toward.z));
    let turned = (1 - abs(flat.zx)) * select(vec2f(-1), vec2f(1), flat.xz >= vec2f(0));
    let at = select(turned, flat.xz, flat.y >= 0);
    return ((at * 0.5 + 0.5) * (side - 1) + 0.5) / side;
}

// The direction of a pixel: the way back of `fold`.
fn unfold(pixel: vec4f, side: f32) -> vec3f {
    let at = (pixel.xy - 0.5) / (side - 1) * 2 - 1;
    let height = 1 - abs(at.x) - abs(at.y);
    let turned = (1 - abs(at.yx)) * select(vec2f(-1), vec2f(1), at >= vec2f(0));
    let flat = select(turned, at, height >= 0);
    return normalize(vec3f(flat.x, height, flat.y));
}

// How much of the light around a surface sends to the eye: the fit of Brian Karis for phones.
fn reflected_share(to_eye: f32, roughness: f32, reflection: vec3f) -> vec3f {
    let r = roughness * vec4f(-1, -0.0275, -0.572, 0.022) + vec4f(1, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * to_eye)) * r.x + r.y;
    return reflection * (-1.04 * a + r.z) + (1.04 * a + r.w) * grazed(reflection);
}

// How much of what a surface reflects `mirrors.wgsl` looks for, when it is there. A rough one reflects light
// from so many sides that a ray says nothing: from the first number on it counts less, and nothing at the
// second.
const TOO_ROUGH = vec2f(0.4, 0.6);
fn mirrored_part(roughness: f32) -> f32 {
    return 1 - smoothstep(TOO_ROUGH.x, TOO_ROUGH.y, roughness);
}

// What a surface at `place` reflects from a direction, and how much of it the rooms know.
fn reflected(place: vec3f, toward: vec3f, roughness: f32) -> vec4f {
    // Until the reflections are drawn, the light that arrives from there takes their place.
    if view.sky_ground.w < 0 { return vec4f(light_around(place, toward), 1); }
    var sum = vec4f(0);
    for (var index = 0; index < room_count(); index++) {
        let at = in_room(index, vec4f(place, 1));
        let share = share_of_room(at) * (1 - sum.a);
        if share <= 0 { continue; }
        // The wall of the box that it reflects, seen from the middle.
        let turned = in_room(index, vec4f(toward, 0));
        let going = select(vec3f(-1), vec3f(1), turned >= vec3f(0));
        let walls = (going - clamp(at, vec3f(-1), vec3f(1))) / (going * max(abs(turned), vec3f(0.000001)));
        let wall = place + toward * min(walls.x, min(walls.y, walls.z)) - rooms[index].middle.xyz;
        // A rough surface reflects so much of the room that no wall is right for all of it.
        let seen = mix(normalize(wall), toward, roughness * roughness);
        let last = f32(textureNumLevels(reflections) - 1);
        let side = f32(textureDimensions(reflections).x);
        let level = roughness * last;
        let fine = floor(level);
        let rough = min(fine + 1, last);
        // A surface that is almost a mirror spreads it very little.
        let part = select(level - fine, level * level, level < 1);
        let a = textureSampleLevel(
            reflections, reflection_sampler, fold(seen, side / exp2(fine)), index, fine);
        let b = textureSampleLevel(
            reflections, reflection_sampler, fold(seen, side / exp2(rough)), index, rough);
        sum += vec4f(mix(a.rgb, b.rgb, part), 1) * share;
    }
    return sum;
}

// How much light from all sides reaches what is seen in a pixel, how far it is, and the share of the
// sun that something close hides.
@group(0) @binding(5) var contact: texture_2d<f32>;

// The camera draws nothing nearer or further, in metres, as in `scene.rs`.
const NEAR = 0.1;
const FAR = 1000.0;

// How far in front of the camera a depth of the picture is.
fn metres_away(depth: f32) -> f32 {
    if view.eye.w == 0 { return mix(NEAR, FAR, depth); }
    return NEAR * FAR / (FAR - depth * (FAR - NEAR));
}

// How much of the sun gets past what is close to the pixel that is being drawn, once `contact_at` has
// looked at it.
var<private> past_near: f32 = 1.0;

// It has half the pixels of the picture, so it joins the four around that are as far as this one.
fn contact_at(pixel: vec4f) -> f32 {
    if view.sky_horizon.w == 0 { return 1.0; }
    let size = vec2i(textureDimensions(contact));
    let away = metres_away(pixel.z);
    let at = pixel.xy / 2 - 0.5;
    let part = fract(at);
    var sum = vec2f(0);
    var hidden = 0.0;
    for (var index = 0; index < 4; index++) {
        let corner = vec2i(index & 1, index >> 1);
        let shade = textureLoad(contact, clamp(vec2i(floor(at)) + corner, vec2i(0), size - 1), 0).rgb;
        let beside = mix(1 - part, part, vec2f(corner));
        let weight = (beside.x * beside.y + 0.01) * max(1 - abs(shade.g - away) / (away * 0.03), 0);
        sum += vec2f(shade.r, 1) * weight;
        hidden += shade.b * weight;
    }
    past_near = 1 - hidden / max(sum.g, 0.0001);
    return select(1.0, sum.r / max(sum.g, 0.0001), sum.g > 0.0001);
}

// The light that arrives from all sides at places spread through each room, as in `bounce.wgsl`.
@group(0) @binding(10) var bounces: texture_2d_array<f32>;

// Light on a surface that looks along an axis, 0 to 5, `at` cells from the corner of a room.
fn bounced_along(room: i32, at: vec3f, axis: u32) -> vec3f {
    let size = vec2f(textureDimensions(bounces));
    let deep = floor(at.z);
    let v = (at.y + 0.5 + f32(axis) * BOUNCES) / size.y;
    let u = at.x + 0.5 + deep * BOUNCES;
    let a = textureSampleLevel(bounces, reflection_sampler, vec2f(u / size.x, v), room, 0);
    let next = u + select(BOUNCES, 0, deep >= BOUNCES - 1);
    let b = textureSampleLevel(bounces, reflection_sampler, vec2f(next / size.x, v), room, 0);
    return mix(a.rgb, b.rgb, at.z - deep);
}

// Light that the things of its room send to a surface at `place` that looks at `normal`, and how much
// of all that arrives there the rooms know.
fn bounced(place: vec3f, normal: vec3f) -> vec4f {
    var sum = vec4f(0);
    for (var index = 0; index < room_count(); index++) {
        let at = in_room(index, vec4f(place, 1));
        let share = share_of_room(at) * (1 - sum.a);
        if share <= 0 { continue; }
        let cell = clamp((at * 0.5 + 0.5) * BOUNCES - 0.5, vec3f(0), vec3f(BOUNCES - 1));
        let weight = normal * normal;
        let light = bounced_along(index, cell, select(1u, 0u, normal.x >= 0)) * weight.x
            + bounced_along(index, cell, select(3u, 2u, normal.y >= 0)) * weight.y
            + bounced_along(index, cell, select(5u, 4u, normal.z >= 0)) * weight.z;
        sum += vec4f(light, 1) * share;
    }
    return sum;
}

// Light from all sides on a surface at `place` that looks at `normal`: that of its room, that of the
// things around the camera, and that of the sky.
fn light_around(place: vec3f, normal: vec3f) -> vec3f {
    let near = bounced(place, normal);
    if near.a >= 1 { return near.rgb; }
    let around = arriving(place, normal);
    let sky = select(view.ambient.rgb, sky_from(normal, 1), view.ambient.w > 0);
    return near.rgb + (around.rgb + sky * (1 - around.a)) * (1 - near.a);
}

// The same when what the rooms and the things around the camera send is known. `light_around` does not call
// it, because with the software driver of Mesa that made boxes and balls take 10 percent longer.
fn light_with(near: vec4f, around: vec4f, normal: vec3f) -> vec3f {
    let sky = select(view.ambient.rgb, sky_from(normal, 1), view.ambient.w > 0);
    return near.rgb + (around.rgb + sky * (1 - around.a)) * (1 - near.a);
}

// What the middle of a room sees of a surface.
struct Seen {
    @location(0) light: vec4f,
    // The share that it would send of the light that things leave around it, which is added later.
    @location(1) share: vec4f,
}

fn seen_in_room(light: vec4f, share: vec3f, place: vec3f) -> Seen {
    // The fog hides it too.
    let clear = share * fog_before(place).a;
    return Seen(light, vec4f(clear, light.a));
}

// Light of the sun on a surface that looks at `normal`.
fn sun_on(place: vec3f, normal: vec3f) -> vec3f {
    let facing = dot(normal, view.sun.xyz);
    if facing <= 0 && !LIGHTS_BEHIND { return vec3f(0); }
    return view.sun_color.rgb * lit_share(facing, sun_at(place, normal, 1) * past_near);
}

// Light that arrives at a surface that looks at a direction, and where it comes from.
struct Ray {
    light: vec3f,
    toward: vec3f,
}

// What a surface reflects seen from its side: all, unless it reflects less from the front than any real
// material does.
fn grazed(reflection: vec3f) -> f32 {
    return saturate(max(reflection.r, max(reflection.g, reflection.b)) * 50);
}

// Highlight of the light: GGX with the height-correlated Smith term, as in the glTF definition.
fn highlight(normal: vec3f, eye: vec3f, light: vec3f, roughness: f32, reflection: vec3f) -> vec3f {
    let half_way = normalize(eye + light);
    let to_light = max(dot(normal, light), 0);
    // A material of the game may light the side that looks away, which has no shine.
    if to_light == 0 { return vec3f(0); }
    let to_eye = max(dot(normal, eye), 0.0001);
    let to_half = max(dot(normal, half_way), 0);
    let a = roughness * roughness;
    let a2 = a * a;
    let spread = to_half * to_half * (a2 - 1) + 1;
    let hidden = to_light * sqrt(to_eye * to_eye * (1 - a2) + a2)
        + to_eye * sqrt(to_light * to_light * (1 - a2) + a2);
    // Rounded, a dot of two directions may pass 1, and `pow` gives no number for less than 0.
    let grazing = pow(1 - saturate(dot(eye, half_way)), 5);
    let fresnel = reflection + (grazed(reflection) - reflection) * grazing;
    return fresnel * (a2 / (spread * spread) * 0.5 / max(hidden, 0.0001));
}

// For each lamp of a flat level two rows, or four if it is soft. The first has, in each direction, 1 divided by how far the
// nearest edge is along the axis of its side, and the number of what has it. The second has, for each
// `COARSE` directions, the nearest edge that may shade there. The others have the directions joined in
// groups of 2 to 128, whose number has half the share that the edges take added. As in
// `flat_shadows.rs`.
@group(0) @binding(16) var flat_shadows: texture_2d<f32>;
const FLAT_SIDE = 1024.0;
const DIRECTIONS = 4096;
const COARSE = 16;
// Most groups of directions that are read to each side for a soft edge.
const SOFT_STEPS = 32;

// The number in `flat_shadows` of what is being drawn, or 0, and the metres that light goes into it.
// Whether any lamp has them. Without it, the pipelines of `Stage` leave this code out.
override KNOWS_FLAT: bool = false;
var<private> own_blocker: vec2f = vec2f(0);

// Whether the light gets to a place through a direction, from 0 to 1. The place is so many metres
// away along the axis of its side, and `stretch` times more in a straight line.
fn past_edge(edge: vec2f, away: f32, stretch: f32) -> f32 {
    if edge.x * away <= 1 { return 1.0; }
    if own_blocker.x == 0 || edge.y != own_blocker.x { return 0.0; }
    let left = saturate(1 - (away - 1 / edge.x) * stretch / own_blocker.y);
    return left * left;
}

// How much of a lamp reaches a place across x and y, `away` from it.
fn flat_shadow(lamp: Lamp, away: vec2f) -> f32 {
    let row = i32(lamp.flat_row.x) - 1;
    // The sides follow each other counter-clockwise from the right.
    var side = 0;
    var seen = away;
    if abs(away.y) > abs(away.x) { side = 1; seen = vec2f(away.y, -away.x); }
    if seen.x < 0 { side += 2; seen = -seen; }
    if seen.x < 0.001 { return 1.0; }
    let slope = seen.y / seen.x;
    let stretch = sqrt(1 + slope * slope);
    let at = (f32(side) + slope * 0.5 + 0.5) * FLAT_SIDE - 0.5;
    let nearest = textureLoad(flat_shadows, vec2i(i32(at + 0.5) / COARSE % (DIRECTIONS / COARSE), row + 1), 0).x;
    if nearest * seen.x <= 1 { return 1.0; }
    // Half the directions that the soft edge of the nearest thing takes here.
    let around = lamp.flat_row.y * (nearest - 1 / seen.x) * stretch * FLAT_SIDE / 2;
    if around < 1 {
        let first = i32(floor(at)) + DIRECTIONS;
        let a = textureLoad(flat_shadows, vec2i(first % DIRECTIONS, row), 0).xy;
        let b = textureLoad(flat_shadows, vec2i((first + 1) % DIRECTIONS, row), 0).xy;
        return mix(past_edge(a, seen.x, stretch), past_edge(b, seen.x, stretch), fract(at));
    }
    return soft_shadow(lamp.flat_row.y, row, seen.x, stretch, at, around);
}

// The share of a wide lamp that is seen from a place, `away` along the axis of its side and in the
// direction `at`. Each group of directions that is read hides the part of the lamp that is behind its
// edges. They are larger the farther they are from the direction of the place, because only what is near
// the lamp matters there.
fn soft_shadow(half_width: f32, row: i32, away: f32, stretch: f32, at: f32, around: f32) -> f32 {
    let middle = i32(floor(at + 0.5));
    // Directions that an edge right at the lamp would take, for each unit of the first number.
    let wide = half_width * stretch * FLAT_SIDE / 2;
    // To the left and to the right at once: what is hidden, and how much of that half of the lamp was looked
    // at, from its middle at 0 to its end at 1. Where the edges jump from near to far, what is between them is
    // hidden too, or light would come through solid things in thin lines.
    var left = Half(0, -1, false);
    var right = Half(0, -1, false);
    var places = vec2i(middle) + DIRECTIONS;
    for (var index = 0; index < SOFT_STEPS; index++) {
        let gone = abs(places - middle - DIRECTIONS);
        let are_left = (vec2f(gone) <= vec2f(around + 1)) & (vec2f(left.seen, right.seen) < vec2f(1));
        if !any(are_left) { break; }
        // As large as its place allows, and up to a part of how far it is.
        let levels = min(min(firstTrailingBit(places), firstLeadingBit(max(gone / 2, vec2i(1)))), vec2i(7));
        let sizes = vec2i(1) << vec2u(levels);
        places.x -= sizes.x;
        // How many directions from that of the place each group begins.
        let starts = vec2f(at + 0.5 - f32(places.x + sizes.x - DIRECTIONS), f32(places.y - DIRECTIONS) - at - 0.5);
        if are_left.x { left = look_at(left, row, levels.x, places.x, starts.x, f32(sizes.x), wide, away, stretch); }
        if are_left.y { right = look_at(right, row, levels.y, places.y, starts.y, f32(sizes.y), wide, away, stretch); }
        places.y += sizes.y;
        if left.hidden + right.hidden >= 1 { return 0.0; }
    }
    return saturate(1 - left.hidden - right.hidden);
}

// What is known of the half of a lamp at one side.
struct Half {
    // The share of the whole lamp that is hidden.
    hidden: f32,
    seen: f32,
    // Whether all the directions of the last group had an edge before the place.
    was_whole: bool,
}

// The same after the edges in a group of directions, which starts so many directions away from the place.
fn look_at(half: Half, row: i32, level: i32, place: i32, start: f32, size: f32, wide: f32, away: f32, stretch: f32) -> Half {
    let index = place % DIRECTIONS;
    var near = vec2f(0);
    var far = vec2f(0);
    if level == 0 {
        near = textureLoad(flat_shadows, vec2i(index, row), 0).xy + vec2f(0, 0.5);
    } else {
        // The groups of each size go after the ones of half of it.
        let column = DIRECTIONS - ((2 * DIRECTIONS) >> u32(level)) + (index >> u32(level));
        near = textureLoad(flat_shadows, vec2i(column, row + 2), 0).xy;
        // Without a far one, the near one has all the directions with an edge.
        if near.x > 0 && fract(near.y) < 0.499 { far = textureLoad(flat_shadows, vec2i(column, row + 3), 0).xy; }
    }
    // How many directions half of the lamp takes, seen through each edge, and the share of them that has it.
    let wides = wide * (vec2f(near.x, far.x) - 1 / away);
    let numbers = floor(vec2f(near.y, far.y));
    let shares = select(vec2f(0), (vec2f(near.y, far.y) - numbers) * 2, wides > vec2f(0));
    let share = shares.x + shares.y;
    if share <= 0 { return Half(half.hidden, half.seen, false); }
    let whole = dot(wides, shares) / share;
    let first = select(max(start / whole, half.seen), half.seen, half.was_whole);
    let last = min((start + size) / whole, 1.0);
    let is_whole = share > 0.99;
    if last <= first { return Half(half.hidden, max(last, half.seen), is_whole); }
    var hides = shares.x * (1 - past_edge(vec2f(near.x, numbers.x), away, stretch));
    if shares.y > 0 { hides += shares.y * (1 - past_edge(vec2f(far.x, numbers.y), away, stretch)); }
    return Half(half.hidden + (last - first) / 2 * hides, last, is_whole);
}

// How much of a lamp reaches a place, which is `away` from it, whose surface looks at `normal`.
fn lamp_shadow(lamp: Lamp, away: vec3f, normal: vec3f) -> f32 {
    if !KNOWS_FLAT || lamp.flat_row.x == 0 { return deep_shadow(lamp, away, normal); }
    let light = flat_shadow(lamp, away.xy);
    if light <= 0 { return 0.0; }
    return light * deep_shadow(lamp, away, normal);
}

// The same as `soft_sun` for a lamp as wide as its box, whose map ends between `low` and `high`. `far` and
// `near` are how far the place and the beginning of the map are along the axis of the map.
fn soft_lamp(lamp: Lamp, middle: vec2f, low: vec2f, depth: f32, far: f32, near: f32) -> f32 {
    let high = low + lamp.color.w - 2 * SHADOW_MARGIN;
    let widest = LAMP_SOFTEST * lamp.color.w;
    var sum = 0.0;
    var count = 0;
    for (var index = 0; index < FIND_LAMP; index++) {
        let at = clamp(middle + on_disc(index, FIND_LAMP) * widest * FIND_WIDER, low, high);
        let read = textureLoad(lamp_shadows, vec2u(at), 0);
        if read < depth {
            sum += lamp.reach * near / (lamp.reach - read * (lamp.reach - near));
            count++;
        }
    }
    if count == 0 { return 1.0; }
    if count == FIND_LAMP { return 0.0; }
    let before = sum / f32(count);
    let half = (lamp.maps.x + lamp.maps.y + lamp.maps.z) / 3;
    let radius = clamp(half * (far - before) / (before * far) * lamp.color.w / 2, 1.0, widest);
    // Its map is not as deep in all places, so what is in front at all shades.
    return soft_edge(lamp_shadows, middle, low, high, radius * EDGE_WIDER, depth, vec2f(0), 1e6);
}

// What the maps of a lamp have at a place.
struct LampSpot {
    // In pixels of all the maps, and where the map that has it begins.
    pixel: vec2f,
    corner: vec2f,
    // The axis of the lamp that the map looks along, how far the place is along it, and where the map begins.
    axis: u32,
    far: f32,
    near: f32,
}

// Metres that a pixel of the maps of a lamp measures in a place that is `away` from it.
fn lamp_pixel(lamp: Lamp, away: vec3f) -> f32 {
    let reach = max(abs(away.x), max(abs(away.y), abs(away.z)));
    return 2 * reach / (lamp.color.w - 2 * SHADOW_MARGIN);
}

fn lamp_spot(lamp: Lamp, away: vec3f) -> LampSpot {
    let size = abs(away);
    // The axis it looks along goes first, then the one that is up in the map.
    var axis = 0u;
    var seen = away;
    if size.y >= size.x && size.y >= size.z { axis = 1; seen = away.yzx; }
    else if size.z >= size.x { axis = 2; seen = away.zxy; }
    let far = abs(seen.x);
    // The part of the map without the margin.
    let part = 1 - 2 * SHADOW_MARGIN / lamp.color.w;
    let across = vec2f(seen.z * sign(seen.x), -seen.y) / far * part * 0.5 + 0.5;
    let columns = u32(f32(textureDimensions(lamp_shadows).x) / lamp.color.w);
    let index = u32(lamp.maps.w) + axis * 2 + select(0u, 1u, seen.x < 0);
    let corner = vec2f(f32(index % columns), f32(index / columns)) * lamp.color.w;
    return LampSpot(corner + across * lamp.color.w, corner, axis, far, lamp.maps[axis]);
}

// The same as `lamp_shadow` for what has depth.
fn deep_shadow(lamp: Lamp, away: vec3f, normal: vec3f) -> f32 {
    if lamp.color.w == 0 { return 1.0; }
    // Away from the surface, so that it does not shade itself.
    let spot = lamp_spot(lamp, away + normal * 1.5 * lamp_pixel(lamp, away));
    let far = spot.far;
    let near = spot.near;
    if far <= near { return 1.0; }
    let depth = lamp.reach * (far - near) / (far * (lamp.reach - near));
    if KNOWS_SOFT && distance(lamp.place + away, view.matters.xyz) < view.matters.w && any(normal != vec3f(0)) {
        return soft_lamp(lamp, spot.pixel, spot.corner + SHADOW_MARGIN, depth, far, near);
    }
    let atlas = vec2f(textureDimensions(lamp_shadows));
    var light = 0.0;
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            let at = (spot.pixel + vec2f(f32(x), f32(y))) / atlas;
            light += textureSampleCompareLevel(lamp_shadows, shadow_sampler, at, depth);
        }
    }
    return light / 9;
}

// The part of a lamp that arrives so far. It spreads as real light, and ends softly at its reach.
fn lamp_share(lamp: Lamp, distance: f32, nearest: f32) -> f32 {
    let part = saturate(distance / lamp.reach);
    let end = 1 - part * part * part * part;
    return end * end / max(distance * distance, nearest * nearest);
}

fn lamp_at(index: u32, place: vec3f, normal: vec3f) -> Ray {
    let lamp = lamps[index];
    let away = lamp.place - place;
    let distance = length(away);
    let share = lamp_share(lamp, distance, 0.1);
    let toward = away / max(distance, 0.0001);
    let facing = dot(normal, toward);
    if (facing <= 0 && !LIGHTS_BEHIND) || share <= 0 { return Ray(vec3f(0), toward); }
    return Ray(lamp.color.rgb * share * lit_share(facing, lamp_shadow(lamp, -away, normal)), toward);
}

// Takes the next lamp out of the ones of a tile, or says 128 when there are no more. Each part is
// named, because the compiler of Direct3D refuses a loop that writes to a part chosen by a number.
fn next_lamp(left: ptr<function, vec4u>) -> u32 {
    let bits = *left;
    if bits.x != 0 { (*left).x = bits.x & (bits.x - 1); return firstTrailingBit(bits.x); }
    if bits.y != 0 { (*left).y = bits.y & (bits.y - 1); return 32 + firstTrailingBit(bits.y); }
    if bits.z != 0 { (*left).z = bits.z & (bits.z - 1); return 64 + firstTrailingBit(bits.z); }
    if bits.w != 0 { (*left).w = bits.w & (bits.w - 1); return 96 + firstTrailingBit(bits.w); }
    return 128;
}

// Light of the lamps on something flat that looks at all of them. `normal` is its front.
fn even_lamps_on(pixel: vec4f, place: vec3f, normal: vec3f) -> vec3f {
    var left = lamps_near(pixel);
    var sum = vec3f(0);
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        let lamp = lamps[index];
        let away = place - lamp.place;
        let share = lamp_share(lamp, length(away), 0.1);
        if share <= 0 { continue; }
        sum += lamp.color.rgb * share * lamp_shadow(lamp, away, normal);
    }
    return sum;
}

// Furthest to one side that a light comes from for a drawing with volume, for each metre before it.
const MOST_ASIDE = 1.4;

// How much of a light arrives, next to what the flat front receives: 1 where `normal` looks to the
// front, more where it turns to the light, whatever the depth at which the light is.
fn facing_beside(normal: vec3f, front: vec3f, toward: vec3f) -> f32 {
    let before = dot(toward, front);
    let aside = toward - front * before;
    let far = length(aside);
    let side = aside / max(max(before, 0.0), far / MOST_ASIDE + 0.0001);
    return max(dot(normal, front) + dot(normal, side), 0.0);
}

// The same as `even_lamps_on`, on a drawing with volume whose relief is `normal`.
fn raised_lamps_on(pixel: vec4f, place: vec3f, normal: vec3f, front: vec3f) -> vec3f {
    var left = lamps_near(pixel);
    var sum = vec3f(0);
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        let lamp = lamps[index];
        let away = place - lamp.place;
        let share = lamp_share(lamp, length(away), 0.1);
        if share <= 0 { continue; }
        let facing = facing_beside(normal, front, -away);
        if facing <= 0 { continue; }
        sum += lamp.color.rgb * share * facing * lamp_shadow(lamp, away, front);
    }
    return sum;
}

fn lamps_near(pixel: vec4f) -> vec4u {
    if view.sky_top.w == 0 { return vec4u(0); }
    return textureLoad(lamp_tiles, vec2u(pixel.xy) / LAMP_TILE, 0);
}

// Light of the lamps on a surface without shine that looks at `normal`.
fn lamps_on(pixel: vec4f, place: vec3f, normal: vec3f) -> vec3f {
    if are_many() { return many_lamps_on(matt_side(normal), place); }
    return near_lamps_on(pixel, place, normal);
}

// The same with the nearest lamps alone, also when they are many: for the corners of particles,
// which cover each other many times.
fn near_lamps_on(pixel: vec4f, place: vec3f, normal: vec3f) -> vec3f {
    var left = lamps_near(pixel);
    var sum = vec3f(0);
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        sum += lamp_at(index, place, normal).light;
    }
    return sum;
}
