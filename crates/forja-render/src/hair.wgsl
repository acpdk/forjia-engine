struct Hair {
    // The colour of the roots, and how many metres wide each hair is.
    color: vec3f,
    width: f32,
    // That of the ends, and how many metres long they are.
    tip: vec3f,
    length: f32,
    // Metres from the middle of a curl to its side, and turns of a whole hair.
    curls: f32,
    turns: f32,
    // Pieces of each hair, and points of each lock.
    pieces: f32,
    row: f32,
}
@group(1) @binding(0) var<uniform> hair: Hair;
// The points of the locks from the root to the end, lock by lock, and then the middle of the ball
// where they grow and its three radii.
@group(1) @binding(1) var<storage, read> points: array<vec4f>;
// The same in the last picture.
@group(1) @binding(2) var<storage, read> last_points: array<vec4f>;

struct Root {
    @builtin(vertex_index) corner: u32,
    // Where the ball looks there, and a number from 0 to 1 that only this hair has.
    @location(0) toward: vec4f,
    // The locks that it follows, and how much.
    @location(1) weights: vec3f,
    @location(2) locks: vec4u,
}

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) tangent: vec3f,
    // Away from the ball.
    @location(2) out: vec3f,
    // The part of the hair, from the root to the end; its number; and that of its lock.
    @location(3) part: vec3f,
}

// How near the hairs of a lock are at its end, as a share of how near they grow.
const JOINED = 0.55;
// The hairs are not all as long.
const SHORTER = 0.3;
// Metres that a hair is away from its lock, here and there.
const LOOSE = 0.004;
// Shares of the light that a metre of hair lets through.
const THICK = 70.0;

fn point_of(is_last: bool, index: u32) -> vec3f {
    if is_last { return last_points[index].xyz; }
    return points[index].xyz;
}

// The place of a lock at a part of its length: a curve through its points.
fn along_lock(is_last: bool, lock: u32, part: f32) -> vec3f {
    let row = u32(hair.row);
    let at = saturate(part) * f32(row - 1);
    let index = min(u32(at), row - 2);
    let way = at - f32(index);
    let start = lock * row;
    let from_point = point_of(is_last, start + index);
    let to_point = point_of(is_last, start + index + 1);
    var before = from_point * 2 - to_point;
    if index > 0 { before = point_of(is_last, start + index - 1); }
    var after = to_point * 2 - from_point;
    if index + 2 < row { after = point_of(is_last, start + index + 2); }
    let one = (to_point - before) / 2;
    let two = (after - from_point) / 2;
    let bend = 2 * (from_point - to_point) + one + two;
    let lean = 3 * (to_point - from_point) - 2 * one - two;
    return ((bend * way + lean) * way + one) * way + from_point;
}

struct Ball {
    middle: vec3f,
    radii: mat3x3f,
}

fn ball_of(is_last: bool) -> Ball {
    let first = arrayLength(&points) - 4;
    return Ball(point_of(is_last, first), mat3x3f(
        point_of(is_last, first + 1),
        point_of(is_last, first + 2),
        point_of(is_last, first + 3)));
}

// Where a hair is at a part of its length.
fn hair_at(is_last: bool, root: Root, whole: f32) -> vec3f {
    let chance = root.toward.w;
    let part = whole * (1 - SHORTER * chance * chance);
    let ball = ball_of(is_last);
    let grows = ball.middle + ball.radii * root.toward.xyz;
    // Towards the end it follows one lock more than the others.
    var weights = pow(root.weights, vec3f(1 + 1.5 * part));
    weights /= weights.x + weights.y + weights.z;
    // Curls stay together.
    let joined = select(JOINED, JOINED * 0.6, hair.curls > 0);
    var place = vec3f(0);
    for (var index = 0u; index < 3; index++) {
        let lock = root.locks[index];
        let aside = grows - point_of(is_last, lock * u32(hair.row));
        place += (along_lock(is_last, lock, part) + aside * mix(1, joined, part)) * weights[index];
    }
    let out = normalize(ball.radii * root.toward.xyz);
    let across = normalize(cross(out, ball.radii[1] + ball.radii[2] * 0.01 + ball.radii[0] * 0.03));
    let turn = 6.2831853;
    // The hairs of a lock curl together, more or less.
    let start = f32(root.locks.x) * 0.38 + (chance - 0.5) * 0.2;
    let angle = turn * (hair.turns * part + start);
    let wave = turn * (part * hair.length * 7 + chance * 13);
    let loose = LOOSE * smoothstep(0, 0.4, part) * min(hair.length * 5, 1);
    let grown = hair.curls * smoothstep(0, 0.25, part);
    place += (out * sin(angle) + across * cos(angle)) * grown
        + (out * sin(wave) + across * sin(wave * 0.7 + chance * 40)) * loose;
    // Not under the ball: its radii look along axes with a right angle between them.
    let away = place - ball.middle;
    let seen = away * ball.radii / vec3f(
        dot(ball.radii[0], ball.radii[0]),
        dot(ball.radii[1], ball.radii[1]),
        dot(ball.radii[2], ball.radii[2]));
    let reach = length(seen);
    if reach < 1.01 { place = ball.middle + away * 1.01 / max(reach, 0.001); }
    return place;
}

fn corner_of(root: Root) -> Corner {
    let whole = f32(root.corner / 2) / hair.pieces;
    let step = 0.25 / hair.pieces;
    let place = hair_at(false, root, whole);
    let ahead = hair_at(false, root, whole + step);
    let behind = hair_at(false, root, whole - step);
    let tangent = normalize(ahead - behind);
    var clip = view.view_projection * vec4f(place, 1);
    // To the side of where it goes in the picture.
    let going = view.view_projection * vec4f(tangent, 0);
    let rows = transpose(view.view_projection);
    let metre = vec2f(length(rows[0].xyz), length(rows[1].xyz));
    let way = (going.xy * clip.w - clip.xy * going.w) / metre;
    let aside = vec2f(-way.y, way.x) / max(length(way), 0.000001);
    let width = hair.width * mix(1, 0.3, smoothstep(0.5, 1.0, whole));
    clip += vec4f(aside * metre * width * (f32(root.corner % 2) - 0.5), 0, 0);
    let away = normalize(place - ball_of(false).middle);
    return Corner(clip, place, tangent, away, vec3f(whole, root.toward.w, fract(f32(root.locks.x) * 0.618)));
}

@vertex
fn vertex(root: Root) -> Corner {
    return corner_of(root);
}

@vertex
fn vertex_moved(root: Root) -> Moved {
    let corner = corner_of(root);
    let last = hair_at(true, root, corner.part.x);
    return Moved(
        corner.clip, view.view_projection * vec4f(corner.world, 1), view.last * vec4f(last, 1));
}

// How much of the sun goes through the hair, and whatever else there is, before a place: less the
// farther it is from the first thing that the sun finds, as in the subsurface shadows of Barré-Brisebois.
fn sun_through(place: vec3f) -> f32 {
    for (var index = 0u; index < u32(view.sun_color.w); index++) {
        let matrix = view.shadow_maps[index];
        let seen = (matrix * vec4f(place, 1)).xyz;
        if any(abs(seen.xy) > vec2f(1 - 2 * SHADOW_MARGIN / SHADOW_SIDE)) { continue; }
        let corner = vec2f(f32(index % 2), f32(index / 2));
        let at = (vec2f(seen.x, -seen.y) * 0.5 + 0.5 + corner) * SHADOW_SIDE - 0.5;
        let deep = length(transpose(matrix)[2].xyz);
        let part = fract(at);
        var light = 0.0;
        for (var pixel = 0; pixel < 4; pixel++) {
            let beside = vec2i(pixel & 1, pixel >> 1);
            let depth = textureLoad(shadows, vec2i(floor(at)) + beside, 0);
            let share = mix(1 - part, part, vec2f(beside));
            let before = max((seen.z - depth) / deep - view.shadow_pixels[index], 0);
            light += exp(-THICK * before) * share.x * share.y;
        }
        return light;
    }
    return 1.0;
}

fn bell(width: f32, away: f32) -> f32 {
    return exp(-0.5 * away * away / (width * width)) / (sqrt(6.2831853) * width);
}

fn mirrored(facing: f32) -> f32 {
    return 0.0465 + (1 - 0.0465) * pow(1 - facing, 5);
}

// Light that a hair sends to the eye, from Marschner and others, 2003, with the shorter formulas of
// Karis, 2016: what its surface reflects, what goes through it, what enters and comes back, and
// what goes from one hair to another. `open` is how much arrives there.
fn sent(color: vec3f, tangent: vec3f, eye: vec3f, light: vec3f, out: vec3f, open: f32) -> vec3f {
    let climb_light = clamp(dot(tangent, light), -1, 1);
    let climb_eye = clamp(dot(tangent, eye), -1, 1);
    let cos_half = cos(0.5 * abs(asin(climb_eye) - asin(climb_light)));
    let flat_light = light - climb_light * tangent;
    let flat_eye = eye - climb_eye * tangent;
    let around = dot(flat_light, flat_eye)
        / sqrt(dot(flat_light, flat_light) * dot(flat_eye, flat_eye) + 0.0001);
    let half_around = sqrt(saturate(0.5 + 0.5 * around));
    let climb = climb_light + climb_eye;
    let facing = dot(eye, light);
    let rough = 0.3;
    let lean = 0.035;
    // The surface, whose scales lean towards the root.
    let turned = 2 * sin(-lean) * (cos(lean) * half_around * sqrt(max(1 - climb_eye * climb_eye, 0))
        + sin(-lean) * climb_eye);
    var sum = vec3f(bell(rough * rough * 1.414 * max(half_around, 0.1), climb - turned)
        * 0.5 * half_around * mirrored(sqrt(saturate(0.5 + 0.5 * facing))));
    // Through it.
    let bend = 1 / (1.19 / cos_half + 0.36 * cos_half);
    let aside = half_around * (1 + bend * (0.6 - 0.8 * around));
    let enters = 1 - mirrored(cos_half * sqrt(saturate(1 - aside * aside)));
    let thick = 0.5 * sqrt(max(1 - aside * aside * bend * bend, 0)) / cos_half;
    sum += bell(rough * rough / 2, climb - lean) * enters * enters * pow(color, vec3f(thick))
        * exp(-3.65 * around - 3.98) * open;
    // Inside it and back.
    let inner = mirrored(cos_half * 0.5);
    sum += bell(rough * rough * 2, climb - 4 * lean) * (1 - inner) * (1 - inner) * inner
        * pow(color, vec3f(0.8 / cos_half)) * exp(17 * around - 16.78) * 2;
    // From one to another, as the light on something round and soft.
    let side = normalize(eye - tangent * climb_eye + out * 0.6);
    let soft = saturate((dot(side, light) + 0.6) / 2.56);
    sum += pow(color, vec3f(0.85)) * soft / 3.14159265;
    return sum * 3.14159265;
}

fn seen(in: Corner) -> Seen {
    let tangent = normalize(in.tangent);
    let out = normalize(in.out);
    let eye = normalize(view.eye.xyz - in.world * view.eye.w);
    let whole = in.part.x;
    let chance = in.part.y;
    let color = max(mix(hair.color, hair.tip, smoothstep(0.15, 1.0, whole)), vec3f(0.002))
        * mix(0.7, 1.3, fract(chance * 7.3)) * mix(0.75, 1.2, in.part.z);
    // The roots are under the rest.
    let depth = mix(0.35, 1.0, smoothstep(0.0, 0.45, whole)) * mix(0.75, 1.0, chance);

    let through = sun_through(in.world);
    var lit = view.sun_color.rgb * through * depth
        * sent(color, tangent, eye, view.sun.xyz, out, through);
    // Its side towards the camera, for what needs one.
    let side = normalize(eye - tangent * dot(eye, tangent) + out);
    if are_many() {
        lit += depth * many_lamps_on(
            LitSide(side, eye, color * 0.7, color * 0.2, vec3f(0.04), 0.5), in.world);
    } else {
        var left = lamps_near(in.clip);
        for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
            let toward = normalize(lamps[index].place - in.world);
            // It would shade itself whole.
            let ray = lamp_at(index, in.world + toward * 0.015, toward);
            lit += ray.light * depth * sent(color, tangent, eye, toward, out, 1.0);
        }
    }
    let share = color * depth;
    lit += light_around(in.world, normalize(out + side * 0.5)) * share;
    return seen_in_room(vec4f(through_fog(lit, in.world), 1), share, in.world);
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    var light = vec4f(0);
    if is_drawn() { light = seen(in).light; }
    return light;
}

@fragment
fn fragment_in_room(in: Corner) -> Seen {
    return seen(in);
}
