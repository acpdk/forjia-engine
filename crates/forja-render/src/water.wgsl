// Water with waves, what it reflects of the picture and what is seen through it.

// From the picture to the scene.
@group(1) @binding(0) var<uniform> to_scene: mat4x4f;
// The picture and its depth before this water.
@group(1) @binding(1) var depths: texture_depth_2d;
@group(1) @binding(2) var picture: texture_2d<f32>;
@group(1) @binding(3) var smoothing: sampler;

// `water.rs` writes it.
struct Water {
    // From its box, whose sides are at -1 and 1, to the scene.
    to_scene: mat4x4f,
    from_scene: mat4x4f,
    // Half of its size, and how much of the light is lost in a metre.
    half: vec4f,
    // Its colour where it is deep, and how much foam it has.
    color: vec4f,
    // Where the corners of its surface are closest to each other, in metres from its middle along x
    // and z; how far they reach; and the height of its waves.
    near: vec4f,
    // How far it has gone, along x and z, and seconds for the foam.
    gone: vec4f,
    // The lowest corner of the map of ripples along x and z, its side, and 1 when there are any.
    ripples: vec4f,
    // Turns of each wave along x and z in radians per metre, how high it is over the rest, and where
    // in its turn it is now.
    waves: array<vec4f, 32>,
}
@group(1) @binding(4) var<uniform> water: Water;
// For `stirred.wgsl`.
@group(1) @binding(5) var ripples: texture_2d<f32>;

const WAVES = 32;
// How many of them are the long ones.
const LONG = 6;
// How much the crests are sharper than the hollows, up to 1.
const SHARP = 0.75;
// Corners along each side of the surface, less 1, as in `water.rs`.
const CELLS = 128.0;
// How much slower light goes in water, and what it reflects seen from above.
const SLOWER = 1.33;
const REFLECTION = 0.02;
// The roughness of still water.
const STILL = 0.04;
// How much of what is lost along a way is lost on the way down, where light comes from all sides.
const DOWN = 0.7;
const FOAM = vec3f(0.85);
// What of the bend of a wave is left in the deep that is still seen.
const LEAST_SHARP = 0.04;
// The share of the light that the water reflects from which what the picture shows is looked for, and
// from which all of it counts: seen from above, the sky alone looks the same.
const LOOKS_FROM = vec2f(0.022, 0.035);
// What is left of the light of the ground to look for the lines of the sun on it.
const LEAST_LEFT = 0.02;

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    // Where it would be without waves.
    @location(1) rest: vec2f,
}

// What the waves do at a place.
struct Surface {
    // How much it is moved, up in the middle.
    moved: vec3f,
    slope: vec2f,
    // How close the water comes together: 1 at rest, and less where a crest is about to break.
    room: f32,
    // The slopes that are too small to be seen one by one, squared.
    lost: f32,
    // How the slope changes along x, along z, and along both.
    bend: vec3f,
    // How white what moves in it leaves it.
    white: f32,
}

// `across` and `down` are how far the next places looked at are: a wave shorter than that would be
// only noise. What is `deep` under it blurs the bend of the short ones.
fn waves_at(rest: vec2f, across: vec2f, down: vec2f, deep: f32) -> Surface {
    var sum = Surface(vec3f(0), vec2f(0), 1, 0, vec3f(0), 0);
    for (var index = 0; index < WAVES; index++) {
        let wave = water.waves[index];
        // Short waves bend and come in groups, or together they would draw a grid.
        let beside = vec2f(wave.x - wave.y, wave.x + wave.y) * 0.13;
        let grouped = select(0.0, 1.0, index >= LONG);
        let slow = dot(beside, rest) + f32(index);
        let turns = wave.xy + beside * 1.5 * cos(slow) * grouped;
        let step = abs(dot(turns, across)) + abs(dot(turns, down));
        let seen = 1 - smoothstep(0.4, 1.8, step);
        let steep = length(turns) * wave.z;
        sum.lost += (1 - seen * seen) * steep * steep / 2;
        let focus = deep * 0.25 * steep * length(turns);
        let sharp = 1 / (1 + 2 * focus * focus);
        // Most of the waves are too short for what is far or deep, and cost nothing there.
        if seen <= 0 || wave.z == 0 || sharp < LEAST_SHARP { continue; }
        let angle = dot(wave.xy, rest) + wave.w + 1.5 * sin(slow) * grouped;
        let group = mix(1.0, 0.85 + 0.75 * cos(slow * 1.7), grouped);
        let high = wave.z * group * cos(angle) * seen;
        let aside = wave.z * group * sin(angle) * seen;
        let way = turns / length(turns);
        sum.moved += vec3f(-way.x * aside * SHARP, high, -way.y * aside * SHARP);
        sum.slope -= turns * aside;
        sum.room -= SHARP * length(turns) * high;
        sum.bend -= vec3f(turns * turns, turns.x * turns.y) * high * sharp;
    }
    let stirred = stirred_at(water.ripples, rest, max(length(across), length(down)));
    sum.moved.y += stirred.height;
    sum.slope += stirred.slope;
    sum.bend += stirred.bend;
    sum.white = stirred.white;
    return sum;
}

// The corners are closer to each other near the camera.
fn spread(part: f32) -> f32 {
    return part * mix(0.02, 1.0, part * part);
}

@vertex
fn vertex(@location(0) corner: vec2f) -> Corner {
    let reach = water.near.z;
    let flat = clamp(
        water.near.xy + vec2f(spread(corner.x), spread(corner.y)) * reach, -water.half.xz, water.half.xz);
    // How far the next corners are.
    let gap = (0.02 + 2.94 * corner * corner) * reach * 2 / CELLS;
    let place = water.to_scene * vec4f(flat.x / water.half.x, 1, flat.y / water.half.z, 1);
    let rest = place.xyz;
    let moved = waves_at(rest.xz, vec2f(gap.x, 0) * 1.5, vec2f(0, gap.y) * 1.5, 0).moved;
    let world = rest + moved;
    return Corner(view.view_projection * vec4f(world, 1), world, rest.xz);
}

// How much of the light is lost in a metre: more of the colours that the water does not have.
fn lost_in_a_metre() -> vec3f {
    let most = max(water.color.r, max(water.color.g, max(water.color.b, 0.0001)));
    return water.half.w * (2 - water.color.rgb / most);
}

// The part of the light that is left after so many metres of water.
fn left_after(metres: f32) -> vec3f {
    return exp(-lost_in_a_metre() * metres);
}

// The share of the light on the water that it sends itself along a way of some metres that starts at
// a depth. Light from above is lost on its way down too, so there is less in the deep.
fn sent_by_water(depth: f32, way: vec3f, metres: f32) -> vec3f {
    let less = 1 - DOWN * way.y;
    let sent = (1 - left_after(metres * less)) / less;
    return water.color.rgb * left_after(depth * DOWN) * sent;
}

fn brightness(color: vec3f) -> f32 {
    return dot(color, vec3f(0.2126, 0.7152, 0.0722));
}

// How far a way that starts inside goes before it leaves the box.
fn way_out(start: vec3f, way: vec3f) -> f32 {
    let inner = (water.from_scene * vec4f(start, 1)).xyz;
    let goes = (water.from_scene * vec4f(way, 0)).xyz;
    let safe = select(goes, vec3f(0.000001), abs(goes) < vec3f(0.000001));
    let sides = (sign(safe) - clamp(inner, vec3f(-1), vec3f(1))) / safe;
    return max(min(sides.x, min(sides.y, sides.z)), 0);
}

fn top_at() -> f32 {
    return (water.to_scene * vec4f(0, 1, 0, 1)).y;
}

// The waves gather the light of the sun in lines on the ground: how much brighter it is there.
// `around` is the light that comes from every other side.
fn gathered(ground: vec3f, around: vec3f, pixel: f32) -> f32 {
    let deep = top_at() - ground.y;
    if deep <= 0 || view.sun.y <= 0.05 { return 1.0; }
    let falls = refract(-view.sun.xyz, vec3f(0, 1, 0), 1 / SLOWER);
    let above = ground.xz - falls.xz / -falls.y * deep;
    let bend = waves_at(above, vec2f(pixel, 0), vec2f(0, pixel), deep).bend * deep * 0.25;
    let area = abs((1 + bend.x) * (1 + bend.y) - bend.z * bend.z);
    let sun = brightness(sun_on(ground, vec3f(0, 1, 0)));
    let share = sun / max(sun + brightness(around), 0.0001);
    // It is lost little by little.
    let clear = exp(-deep * water.half.w * 0.5);
    return mix(1.0, clamp(1 / max(area, 0.05), 0.5, 3.5), share * clear);
}

fn foam_noise(at: vec2f) -> f32 {
    let moving = vec3f(at, water.gone.z * 0.35);
    let wide = smooth_chance(moving * vec3f(1.7, 1.7, 1));
    // Thin lines around the holes of the foam, of two sizes.
    let holes = 1 - abs(smooth_chance(moving * vec3f(4.3, 4.3, 1.5) + 31 + wide * 1.5) * 2 - 1);
    let small = 1 - abs(smooth_chance(moving * vec3f(13, 13, 3) + 57 + wide * 3) * 2 - 1);
    return wide * 0.3 + holes * holes * 0.4 + small * 0.3;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(depths));
    let across = dpdx(in.rest);
    let down = dpdy(in.rest);
    let waves = waves_at(in.rest, across, down, 0);
    let eye = normalize(view.eye.xyz - in.world * view.eye.w);
    var normal = normalize(vec3f(-waves.slope.x, waves.room, -waves.slope.y));
    let is_under = eye.y < 0;
    if is_under { normal = -normal; }
    // The far side of a small wave is not seen.
    let facing = dot(normal, eye);
    if facing < 0.02 { normal = normalize(normal + eye * (0.02 - facing)); }
    // Rounded, it may pass 1, and `pow` below gives no number for less than 0.
    let to_eye = clamp(dot(normal, eye), 0.02, 1);
    let roughness = max(STILL, pow(2 * waves.lost, 0.25));
    let away = metres_away(in.clip.z);

    var mirror = reflect(-eye, normal);
    mirror.y = select(max(mirror.y, 0.01), min(mirror.y, -0.01), is_under);
    let near = reflected(in.world, mirror, roughness);
    let far = sky_behind_fog(in.world, mirror, roughness);
    // A rough surface seen from its side shows many small ones that look more at the camera.
    let grazing = pow(1 - to_eye, 5 / (1 + 4 * roughness * roughness));
    let share = REFLECTION + (1 - REFLECTION) * grazing;
    let looks = select(smoothstep(LOOKS_FROM.x, LOOKS_FROM.y, share), 1.0, is_under);
    var found = vec4f(0);
    if looks > 0 {
        // Seen from its side, waves make reflections long but not wide.
        found = found_in_picture(in.clip, in.world, away, normal, mirror, roughness, to_eye);
        found.a *= looks;
    }
    let around = light_around(in.world, vec3f(0, 1, 0));
    let known = select(near.rgb + far * (1 - near.a), water.color.rgb * around, is_under);
    let mirrored = mix(known, found.rgb, found.a);

    let own = in.clip.xy / size;
    let bent = refract(-eye, normal, select(1 / SLOWER, SLOWER, is_under));
    if is_under {
        // Beyond some angle nothing gets out.
        let gets_out = dot(bent, bent) > 0;
        let outside = behind_at(clamp(picture_at(in.world + bent * 10), vec2f(0.001), vec2f(0.999)));
        return vec4f(mix(outside.color, mirrored, select(1.0, share, gets_out)), 1);
    }

    // What is under it, where the light that bends comes from.
    let straight = behind_at(own);
    let height = in.world.y - straight.place.y;
    let reach = min(select(height, water.half.y * 2, straight.is_sky) / max(-bent.y, 0.2), way_out(in.world, bent));
    let under = in.world + bent * max(reach, 0);
    // What is there may be hidden behind something, and then what is seen straight on is like it.
    var ground = Behind(straight.color, under, straight.is_sky);
    let uv = picture_at(under);
    if all(uv > vec2f(0)) && all(uv < vec2f(1)) {
        let other = behind_at(uv);
        // Not something in front of the water, such as a post.
        let nearer = dot(other.place - in.world, -eye) > 0 && other.place.y < in.world.y;
        if nearer || other.is_sky { ground = other; }
    }
    let through = min(distance(ground.place, in.world), way_out(in.world, normalize(ground.place - in.world)));
    let deep = min(max(in.world.y - ground.place.y, 0), water.half.y * 2);
    let left = left_after(through + deep * 0.5);
    let pixel = max(length(across), length(down));
    var lines = 1.0;
    if !ground.is_sky && max(left.r, max(left.g, left.b)) > LEAST_LEFT {
        lines = gathered(ground.place, around, pixel);
    }

    // Foam where it meets something and where waves break.
    let high = water.near.w;
    let to_ground = in.world - straight.place;
    // Close to a floor, or to a wall behind it.
    let shore = 1 - saturate(min(to_ground.y / (0.04 + high * 0.3), length(to_ground) / (0.15 + high * 0.6)));
    let is_shore = select(1.0, 0.0, straight.is_sky);
    let breaks = smoothstep(0.12, 0.5, 1 - waves.room) * smoothstep(0.2, 1.0, high);
    // Each wave that gets to a shore leaves a line of foam that goes on to it.
    let swell = max(high, 0.02) * 1.5;
    let rises = to_ground.y / swell;
    let line = fract(rises * 1.5 + water.gone.z / (1 + 2 * sqrt(high)) + in.rest.x * 0.02
        + smooth_chance(vec3f(in.rest * 0.8, 0)) * 0.35);
    let washes = pow(line, 4.0) * (1 - smoothstep(0.3, 1.0, rises)) * smoothstep(0.05, 0.3, high) * 0.8;
    let amount = 0.85 * max(water.color.w * max(max(shore, washes) * is_shore, breaks), waves.white * 0.75);
    var foam = 0.0;
    if amount > 0.02 {
        let noise = foam_noise(in.rest - water.gone.xy);
        foam = smoothstep(1 - amount, 1.35 - amount * 0.7, noise + 0.2) * saturate(amount * 4);
    }

    let clear = left * (1 - share) * (1 - foam);

    // What it sends of the light that falls on it. All of it is added in one place: written twice, the
    // shader is too long for the driver of Windows that draws without a graphics card.
    let inside = sent_by_water(0, normalize(ground.place - in.world), through);
    let matt = mix(inside * (1 - share), FOAM, foam);
    let dull = mix(roughness, 1.0, foam);
    var added = mirrored * share * (1 - foam) + matt * around;
    let of_sun = matt + highlight(normal, eye, view.sun.xyz, dull, vec3f(REFLECTION));
    let sun = view.sun_color.rgb * unshaded(sun_at(in.world, normal, 1));
    added += of_sun * sun * faced(max(dot(normal, view.sun.xyz), 0));
    // The sun goes through the top of a wave that is between it and the camera.
    let crest = saturate((in.world.y - top_at()) / max(high, 0.0001) + 0.15) * smoothstep(0.2, 1.5, high);
    let against = saturate(dot(normalize(-eye.xz), normalize(view.sun.xz + vec2f(0.0001, 0))));
    added += water.color.rgb * sun * (crest * against * against * to_eye * (1 - foam) * 0.6);
    if are_many() {
        let side = LitSide(normal, eye, matt, vec3f(0), vec3f(REFLECTION), dull);
        added += many_lamps_on(side, in.world, in.clip);
    } else {
        var lamps_left = lamps_near(in.clip);
        for (var index = next_lamp(&lamps_left); index < 128; index = next_lamp(&lamps_left)) {
            let ray = lamp_at(index, in.world, normal);
            added += (matt + highlight(normal, eye, ray.toward, dull, vec3f(REFLECTION))) * ray.light;
        }
    }
    // The fog before the ground is already in its light.
    let fog = fog_before(in.world);
    // Water ends softly where it is thin.
    let whole = ground.color * lines * clear + added * fog.a + fog.rgb * (1 - clear);
    let thin = saturate(distance(straight.place, in.world) / 0.02);
    return vec4f(mix(straight.color, whole, select(thin, 1.0, straight.is_sky)), 1);
}

// Where a camera starts to look through the water.
struct Start {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
}

// The whole picture, for a camera in the water.
@vertex
fn vertex_inside(@builtin(vertex_index) index: u32) -> Start {
    return Start(vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1), view.place.xyz);
}

// The four sides of the box, each with 6 corners, as if they were of glass.
@vertex
fn vertex_side(@builtin(vertex_index) index: u32) -> Start {
    let corner = index % 6;
    let along = select(-1.0, 1.0, corner == 1 || corner == 3 || corner == 4);
    let up = select(-1.0, 1.0, corner == 2 || corner == 4 || corner == 5);
    let turn = array(vec2f(1, 0), vec2f(0, 1), vec2f(-1, 0), vec2f(0, -1))[index / 6];
    let flat = turn + vec2f(-turn.y, turn.x) * -along;
    let world = (water.to_scene * vec4f(flat.x, up, flat.y, 1)).xyz;
    return Start(view.view_projection * vec4f(world, 1), world);
}

// Everything that is seen through the water, from inside or through a side.
@fragment
fn fragment_inside(in: Start) -> @location(0) vec4f {
    let seen = behind_at(in.clip.xy / vec2f(textureDimensions(depths)));
    let start = in.world;
    let way = normalize(seen.place - start);
    let out = way_out(start, way);
    let goes = distance(seen.place, start);
    let left = left_after(min(goes, out));
    let up = vec3f(0, 1, 0);
    let around = light_around(start, up);
    let is_in = goes < out - 0.05 && !seen.is_sky;
    let lines = select(1.0, gathered(seen.place, around, goes * 0.002), is_in);
    let sent = sent_by_water(top_at() - start.y, way, min(goes, out));
    return vec4f(seen.color * lines * left + sent * (around + sun_on(start, up)), 1);
}
