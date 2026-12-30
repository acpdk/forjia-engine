// Water in a box: waves that move its top, what is seen through it, lines of light on the ground and foam. It
// `sees_behind`, and has `corners`. The light, the shadows and what it reflects are those of any surface.

const WAVES = 32;
// How many of them are the long ones, and the shortest one, in metres.
const LONG = 6;
const SHORTEST = 0.05;
// How many times longer than high the largest waves are.
const STRETCH = 22.0;
const TURN = 6.2831853;
// How much the crests are sharper than the hollows, up to 1.
const SHARP = 0.75;
// How much slower light goes in water, and what it reflects seen from above.
const SLOWER = 1.33;
const REFLECTION = 0.02;
// The roughness of still water.
const STILL = 0.04;
// How much of what is lost along a way is lost on the way down, where light comes from all sides.
const DOWN = 0.7;
const FOAM = vec3f(0.85);
// How each wave goes, ahead and aside, and where in its turn it starts: chances spread evenly that never repeat.
const WAYS = array(
    vec3f(0.9900, 0.1412, 4.7430), vec3f(0.9461, -0.3240, 3.2029), vec3f(0.8959, 0.4442, 1.6627), vec3f(0.9993, -0.0376, 0.1226),
    vec3f(0.8399, -0.5428, 4.8656), vec3f(0.9548, 0.2973, 3.3255), vec3f(0.9662, -0.2577, 1.7853), vec3f(0.7721, 0.6355, 0.2452),
    vec3f(0.9950, 0.0995, 4.9882), vec3f(0.8641, -0.5033, 3.4481), vec3f(0.8741, 0.4858, 1.9079), vec3f(0.9893, -0.1458, 0.3678),
    vec3f(0.6689, -0.7433, 5.1108), vec3f(0.9605, 0.2784, 3.5707), vec3f(0.9064, -0.4223, 2.0305), vec3f(0.7264, 0.6872, 0.4904),
    vec3f(0.9999, 0.0132, 5.2334), vec3f(0.7182, -0.6958, 3.6932), vec3f(0.8730, 0.4878, 2.1531), vec3f(0.9555, -0.2951, 0.6129),
    vec3f(0.4948, 0.8690, 5.3560), vec3f(0.9764, 0.2160, 3.8158), vec3f(0.7924, -0.6100, 2.2757), vec3f(0.7094, 0.7048, 0.7355),
    vec3f(0.9931, -0.1177, 5.4786), vec3f(0.4922, -0.8705, 3.9384), vec3f(0.8928, 0.4505, 2.3983), vec3f(0.8788, -0.4771, 0.8581),
    vec3f(0.4538, 0.8911, 5.6012), vec3f(0.9941, 0.1085, 4.0610), vec3f(0.6054, -0.7959, 2.5209), vec3f(0.7235, 0.6904, 0.9807),
);

// What the waves do at a place.
struct Waves {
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

// `across` and `down` are how far the next places looked at are: a wave shorter than that would be only noise.
// What is `deep` under it blurs the bend of the short ones, and those shorter than `least` are left out.
fn waves_at(at: At, rest: vec2f, across: vec2f, down: vec2f, deep: f32, least: f32) -> Waves {
    let longest = max(at.numbers.waves * STRETCH, 0.6);
    let ratio = pow(SHORTEST / longest, 1 / f32(WAVES - 1));
    let ahead = normalize(at.numbers.direction);
    // The height of the large waves is four times how much the water moves from its middle.
    let squares = longest * longest / 2 * (1 - pow(ratio, 2 * f32(WAVES))) / (1 - ratio * ratio);
    let share = at.numbers.waves / (4 * sqrt(squares));
    var sum = Waves(vec3f(0), vec2f(0), 1, 0, vec3f(0));
    // In the shader itself, or each wave would copy all of them.
    var ways = WAYS;
    var length_ = longest;
    for (var index = 0; index < WAVES; index++) {
        if length_ < least { break; }
        let turning = TURN / length_;
        let height = length_ * share;
        length_ *= ratio;
        let goes = ways[index];
        let way = (ahead * goes.x + vec2f(-ahead.y, ahead.x) * goes.y) * turning;
        // Short waves bend and come in groups, or together they would draw a grid.
        let grouped = select(0.0, 1.0, index >= LONG);
        let beside = vec2f(way.x - way.y, way.x + way.y) * 0.13;
        let slow = dot(beside, rest) + f32(index);
        let turns = way + beside * 1.5 * cos(slow) * grouped;
        let seen = 1 - smoothstep(0.4, 1.8, abs(dot(turns, across)) + abs(dot(turns, down)));
        let much = length(turns);
        let steep = much * height;
        sum.lost += (1 - seen * seen) * steep * steep / 2;
        let focus = deep * 0.25 * steep * much;
        let sharp = 1 / (1 + 2 * focus * focus);
        // Most of the waves are too short for what is far or deep, and cost nothing there.
        if seen <= 0 || sharp < 0.04 { continue; }
        // Long waves are faster.
        let turned = goes.z - (sqrt(9.81 * turning) + dot(at.numbers.flow, way)) * at.seconds;
        let angle = dot(way, rest) + turned + 1.5 * sin(slow) * grouped;
        let group = mix(1.0, 0.85 + 0.75 * cos(slow * 1.7), grouped) * height * seen;
        let high = group * cos(angle);
        let aside = group * sin(angle);
        let along = turns / much;
        sum.moved += vec3f(-along.x * aside * SHARP, high, -along.y * aside * SHARP);
        sum.slope -= turns * aside;
        sum.room -= SHARP * much * high;
        sum.bend -= vec3f(turns * turns, turns.x * turns.y) * high * sharp;
    }
    return sum;
}

fn corner(at: At) -> vec3f {
    if at.own.y < at.size.y * 0.499 { return at.own; }
    // A little more than what the corners can show.
    let step = at.apart * 1.3;
    return at.own + waves_at(at, at.world.xz, vec2f(step, 0), vec2f(0, step), 0, step * 3.5).moved;
}

// How much of the light is lost in a metre: more of the colours that the water does not have.
fn left_after(at: At, color: vec3f, metres: f32) -> vec3f {
    let most = max(color.r, max(color.g, max(color.b, 0.0001)));
    return exp(-2 / at.numbers.clarity * (2 - color / most) * metres);
}

// The waves gather the light of the sun in lines on the ground: how much brighter it is there.
fn gathered(at: At, ground: vec3f, pixel: f32) -> f32 {
    let deep = at.world.y - ground.y;
    if deep <= 0 { return 1.0; }
    let bend = waves_at(at, ground.xz, vec2f(pixel, 0), vec2f(0, pixel), deep, 0).bend * deep * 0.25;
    let area = abs((1 + bend.x) * (1 + bend.y) - bend.z * bend.z);
    // It is lost little by little.
    return mix(1.0, clamp(1 / max(area, 0.05), 0.5, 3.5), 0.75 * exp(-deep / at.numbers.clarity));
}

fn foam_noise(at: vec2f, seconds: f32) -> f32 {
    let moving = vec3f(at, seconds * 0.35);
    let wide = smooth_chance(moving * vec3f(1.7, 1.7, 1));
    // Thin lines around the holes of the foam, of two sizes.
    let holes = 1 - abs(smooth_chance(moving * vec3f(4.3, 4.3, 1.5) + 31 + wide * 1.5) * 2 - 1);
    let small = 1 - abs(smooth_chance(moving * vec3f(13, 13, 3) + 57 + wide * 3) * 2 - 1);
    return wide * 0.3 + holes * holes * 0.4 + small * 0.3;
}

fn surface(at: At, plain: Surface) -> Surface {
    var out = plain;
    let rest = at.world.xz;
    let across = dpdx(rest);
    let down = dpdy(rest);
    let is_top = plain.normal.y > 0.3;
    var waves = Waves(vec3f(0), vec2f(0), 1, 0, vec3f(0));
    if is_top {
        waves = waves_at(at, rest, across, down, 0, 0);
        out.normal = normalize(vec3f(-waves.slope.x, waves.room, -waves.slope.y));
    }
    // The far side of a small wave is not seen.
    let facing = dot(out.normal, at.to_eye);
    if facing < 0.02 { out.normal = normalize(out.normal + at.to_eye * (0.02 - facing)); }
    // A wave hides what another one would reflect from below.
    var mirror = reflect(-at.to_eye, out.normal);
    if mirror.y < 0.01 && is_top { out.normal = normalize(normalize(vec3f(mirror.x, 0.01, mirror.z)) + at.to_eye); }
    out.roughness = max(STILL, pow(2 * waves.lost, 0.25));
    out.shine = REFLECTION;
    let rough = out.roughness * out.roughness;
    let share = REFLECTION + (1 - REFLECTION) * pow(1 - clamp(dot(out.normal, at.to_eye), 0.02, 1), 5 / (1 + 4 * rough));

    // Seen from its side, a rough surface shows many small ones that look more at the camera.
    out.reflectivity = share;

    // What is under it, where the light that bends comes from.
    let straight = behind_at(picture_at(at.world));
    let bent = refract(-at.to_eye, out.normal, 1 / SLOWER);
    let height = select(at.world.y - straight.place.y, at.size.y, straight.is_sky);
    let under = at.world + bent * clamp(height / max(-bent.y, 0.2), 0.0, length(at.size));
    var ground = straight;
    let uv = picture_at(under);
    if all(uv > vec2f(0)) && all(uv < vec2f(1)) {
        let other = behind_at(uv);
        // Not something in front of the water, such as a post.
        let nearer = dot(other.place - at.world, -at.to_eye) > 0 && other.place.y < at.world.y;
        if nearer || other.is_sky { ground = other; }
    }
    let through = min(distance(ground.place, at.world), length(at.size));
    let deep = clamp(at.world.y - ground.place.y, 0.0, at.size.y);
    let left = left_after(at, plain.color, through + deep * 0.5);

    // Foam where it meets something and where waves break.
    let high = at.numbers.waves;
    let to_ground = at.world - straight.place;
    let shore = 1 - saturate(min(to_ground.y / (0.04 + high * 0.3), length(to_ground) / (0.15 + high * 0.6)));
    let breaks = smoothstep(0.12, 0.5, 1 - waves.room) * smoothstep(0.2, 1.0, high);
    let amount = 0.85 * at.numbers.foam * max(select(shore, 0.0, straight.is_sky), breaks);
    var foam = 0.0;
    if amount > 0.02 && is_top {
        let noise = foam_noise(rest - at.numbers.flow * at.seconds, at.seconds);
        foam = smoothstep(1 - amount, 1.35 - amount * 0.7, noise + 0.2) * saturate(amount * 4);
    }

    // What it sends of the light that falls on it, and what comes through it.
    let less = 1 - DOWN * normalize(ground.place - at.world).y;
    let sent = plain.color * (1 - left_after(at, plain.color, through * less)) / less;
    out.color = mix(sent * (1 - share), FOAM, foam);
    var lines = 1.0;
    // Not where hardly any light of the ground is left.
    if !ground.is_sky && max(left.r, max(left.g, left.b)) > 0.02 { lines = gathered(at, ground.place, max(length(across), length(down))); }
    // Water ends softly where it is thin.
    let thin = select(saturate(length(to_ground) / 0.02), 1.0, straight.is_sky);
    out.glow = ground.color * mix(vec3f(1), lines * left * (1 - share) * (1 - foam), thin);
    out.color *= thin;
    return out;
}
