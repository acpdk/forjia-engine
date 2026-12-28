// Water with waves, what it reflects of the picture and what is seen through it.

// From the picture to the scene.
@group(1) @binding(0) var<uniform> to_scene: mat4x4f;
// The picture and its depth before this water.
@group(1) @binding(1) var depths: texture_depth_2d;
@group(1) @binding(2) var light: texture_2d<f32>;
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
    // Turns of each wave along x and z in radians per metre, how high it is over the rest, and where
    // in its turn it is now.
    waves: array<vec4f, 32>,
}
@group(1) @binding(4) var<uniform> water: Water;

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
}

// `across` and `down` are how far the next places looked at are: a wave shorter than that would be
// only noise. What is `deep` under it blurs the bend of the short ones.
fn waves_at(rest: vec2f, across: vec2f, down: vec2f, deep: f32) -> Surface {
    var sum = Surface(vec3f(0), vec2f(0), 1, 0, vec3f(0));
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
        if seen <= 0 || wave.z == 0 { continue; }
        let angle = dot(wave.xy, rest) + wave.w + 1.5 * sin(slow) * grouped;
        let group = mix(1.0, 0.85 + 0.75 * cos(slow * 1.7), grouped);
        let high = wave.z * group * cos(angle) * seen;
        let aside = wave.z * group * sin(angle) * seen;
        let way = turns / length(turns);
        sum.moved += vec3f(-way.x * aside * SHARP, high, -way.y * aside * SHARP);
        sum.slope -= turns * aside;
        sum.room -= SHARP * length(turns) * high;
        let focus = deep * 0.25 * steep * length(turns);
        sum.bend -= vec3f(turns * turns, turns.x * turns.y) * high / (1 + 2 * focus * focus);
    }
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

// The light that the water itself sends along a way of some metres that starts at a depth. Light
// from above is lost on its way down too, so there is less in the deep.
fn light_of_water(white: vec3f, depth: f32, way: vec3f, metres: f32) -> vec3f {
    let less = 1 - DOWN * way.y;
    let sent = (1 - left_after(metres * less)) / less;
    return water.color.rgb * white * left_after(depth * DOWN) * sent;
}

// What the light around and the lamps leave on something matt and white.
fn light_on_white(clip: vec4f, place: vec3f, normal: vec3f) -> vec3f {
    return light_around(place, normal) + sun_on(place, normal) + lamps_on(clip, place, normal);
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
fn gathered(ground: vec3f, pixel: f32) -> f32 {
    let deep = top_at() - ground.y;
    if deep <= 0 || view.sun.y <= 0.05 { return 1.0; }
    let falls = refract(-view.sun.xyz, vec3f(0, 1, 0), 1 / SLOWER);
    let above = ground.xz - falls.xz / -falls.y * deep;
    let bend = waves_at(above, vec2f(pixel, 0), vec2f(0, pixel), deep).bend * deep * 0.25;
    let area = abs((1 + bend.x) * (1 + bend.y) - bend.z * bend.z);
    let sun = brightness(sun_on(ground, vec3f(0, 1, 0)));
    let share = sun / max(sun + brightness(light_around(ground, vec3f(0, 1, 0))), 0.0001);
    // It is lost little by little.
    let clear = exp(-deep * water.half.w * 0.5);
    return mix(1.0, clamp(1 / max(area, 0.05), 0.5, 3.5), share * clear);
}

// The light of the picture at a place of the scene behind the surface, and that place.
struct Behind {
    color: vec3f,
    place: vec3f,
    is_sky: bool,
}

fn behind_at(uv: vec2f) -> Behind {
    let seen = vec2f(uv.x, 1 - uv.y) * 2 - 1;
    let depth = depth_at(seen);
    let color = textureSampleLevel(light, smoothing, uv, 0).rgb;
    return Behind(color, scene_at(vec3f(seen, depth)), depth >= 1);
}

fn picture_at(place: vec3f) -> vec2f {
    let clip = view.view_projection * vec4f(place, 1);
    return uv_of(clip.xy / max(clip.w, 0.0001));
}

fn foam_noise(at: vec2f) -> f32 {
    let moving = vec3f(at, water.gone.z * 0.35);
    let wide = smooth_chance(moving * vec3f(1.7, 1.7, 1));
    return wide * 0.4 + smooth_chance(moving * vec3f(6.1, 6.1, 2) + 31) * 0.35
        + smooth_chance(moving * vec3f(19, 19, 3) + 57) * 0.25;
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
    let to_eye = max(dot(normal, eye), 0.02);
    let roughness = max(STILL, pow(2 * waves.lost, 0.25));
    let away = metres_away(in.clip.z);

    var mirror = reflect(-eye, normal);
    mirror.y = select(max(mirror.y, 0.01), min(mirror.y, -0.01), is_under);
    let near = reflected(in.world, mirror, roughness);
    let far = select(view.ambient.rgb, sky_from(mirror, roughness), view.ambient.w > 0);
    // Seen from its side, waves make reflections long but not wide.
    let found = found_in_picture(in.clip, in.world, away, normal, mirror, roughness, to_eye);
    let deep_color = water.color.rgb * light_around(in.world, vec3f(0, 1, 0));
    let known = select(near.rgb + far * (1 - near.a), deep_color, is_under);
    let mirrored = mix(known, found.rgb, found.a);
    // A rough surface seen from its side shows many small ones that look more at the camera.
    let grazing = pow(1 - to_eye, 5 / (1 + 4 * roughness * roughness));

    let own = in.clip.xy / size;
    let bent = refract(-eye, normal, select(1 / SLOWER, SLOWER, is_under));
    if is_under {
        // Beyond some angle nothing gets out.
        let gets_out = dot(bent, bent) > 0;
        let outside = behind_at(clamp(picture_at(in.world + bent * 10), vec2f(0.001), vec2f(0.999)));
        let share = select(1.0, REFLECTION + (1 - REFLECTION) * grazing, gets_out);
        return vec4f(mix(outside.color, mirrored, share), 1);
    }

    // What is under it, where the light that bends comes from.
    let straight = behind_at(own);
    var ground = straight;
    let height = in.world.y - straight.place.y;
    let reach = min(select(height, water.half.y * 2, straight.is_sky) / max(-bent.y, 0.2), way_out(in.world, bent));
    let uv = picture_at(in.world + bent * max(reach, 0));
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
    let lines = select(gathered(ground.place, pixel), 1.0, ground.is_sky);
    let white = light_on_white(in.clip, in.world, vec3f(0, 1, 0));
    let inside = light_of_water(white, 0, normalize(ground.place - in.world), through);

    // The sun and the lamps on it.
    var shine = highlight(normal, eye, view.sun.xyz, roughness, vec3f(REFLECTION)) * sun_on(in.world, normal);
    var lamps_left = vec4u(0);
    if are_many() {
        let side = LitSide(normal, eye, vec3f(0), vec3f(0), vec3f(REFLECTION), roughness);
        shine += many_lamps_on(side, in.world, in.clip);
    } else {
        lamps_left = lamps_near(in.clip);
    }
    for (var index = next_lamp(&lamps_left); index < 128; index = next_lamp(&lamps_left)) {
        let ray = lamp_at(index, in.world, normal);
        shine += highlight(normal, eye, ray.toward, roughness, vec3f(REFLECTION)) * ray.light;
    }

    // Foam where it meets something and where waves break.
    let high = water.near.w;
    let to_ground = in.world - straight.place;
    // Close to a floor, or to a wall behind it.
    let shore = 1 - saturate(min(to_ground.y / (0.04 + high * 0.3), length(to_ground) / (0.15 + high * 0.6)));
    let is_shore = select(1.0, 0.0, straight.is_sky);
    let breaks = smoothstep(0.18, 0.5, 1 - waves.room) * smoothstep(0.2, 1.0, high);
    let amount = 0.85 * water.color.w * max(shore * is_shore, breaks);
    let noise = foam_noise(in.rest - water.gone.xy);
    let foam = smoothstep(1 - amount, 1.25 - amount * 0.6, noise + 0.12) * saturate(amount * 4);

    let share = REFLECTION + (1 - REFLECTION) * grazing;
    let clear = left * (1 - share) * (1 - foam);
    let added = mix(inside * (1 - share) + mirrored * share + shine, FOAM * white, foam);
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
    let white = light_around(start, up) + sun_on(start, up);
    let is_in = goes < out - 0.05 && !seen.is_sky;
    let lines = select(1.0, gathered(seen.place, goes * 0.002), is_in);
    return vec4f(seen.color * lines * left + light_of_water(white, top_at() - start.y, way, min(goes, out)), 1);
}
