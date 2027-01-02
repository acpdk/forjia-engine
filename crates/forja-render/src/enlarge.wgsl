// Enlarges a finished picture up to twice its size without blurring its edges, as FSR 1 of AMD: each
// new pixel mixes the 12 nearest ones, more along the edge that goes through them than across it.
// Then it sharpens the result, as much as each place allows.
// Both steps work with the root of the light, which is close to how the eye sees it.

// Whether `sharpen` reads light, and not its root.
override IS_LIGHT: bool = false;
@group(0) @binding(0) var picture: texture_2d<f32>;

// How strongly the result is sharpened, from 0 to 1.
const SHARPNESS = 0.87;
// Most that each of the four neighbours takes away from a pixel.
const MOST_TAKEN = 0.1875;

// Colours closer than this look the same: one step of a screen.
const PLAIN = 1.0 / 255;

struct Corner {
    @builtin(position) clip: vec4f,
    // Where it is in `picture`, in its pixels.
    @location(0) at: vec2f,
}

// One triangle that covers the whole target.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    let at = corner * vec2f(textureDimensions(picture));
    return Corner(vec4f(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1), at);
}

fn read(at: vec2i) -> vec3f {
    let last = vec2i(textureDimensions(picture)) - 1;
    return saturate(textureLoad(picture, clamp(at, vec2i(0), last), 0).rgb);
}

// The 12 places around the four nearest pixels, which are 3, 4, 7 and 8:
//      0  1
//   2  3  4  5
//   6  7  8  9
//     10 11
const PLACES = array<vec2i, 12>(
    vec2i(0, -1), vec2i(1, -1),
    vec2i(-1, 0), vec2i(0, 0), vec2i(1, 0), vec2i(2, 0),
    vec2i(-1, 1), vec2i(0, 1), vec2i(1, 1), vec2i(2, 1),
    vec2i(0, 2), vec2i(1, 2),
);

// How the brightness changes in one direction from `before` to `after`, and how sure it is that
// this is one edge, and not a line or a detail.
fn change(before: f32, center: f32, after: f32) -> vec2f {
    let whole = after - before;
    let largest = max(abs(after - center), abs(center - before));
    if largest <= 0 { return vec2f(0); }
    let sure = saturate(abs(whole) / largest);
    return vec2f(whole, sure * sure);
}

// The direction in which the brightness changes around a pixel, and how sure both parts are.
fn edge_at(up: f32, left: f32, center: f32, right: f32, down: f32) -> vec3f {
    let across = change(left, center, right);
    let along = change(up, center, down);
    return vec3f(across.x, along.x, across.y + along.y);
}

@fragment
fn enlarge(in: Corner) -> @location(0) vec4f {
    let at = in.at - 0.5;
    let start = vec2i(floor(at));
    let inside = fract(at);
    // Between four pixels that are nearly the same there is no edge to look for.
    let first = sqrt(read(start));
    let second = sqrt(read(start + vec2i(1, 0)));
    let third = sqrt(read(start + vec2i(0, 1)));
    let fourth = sqrt(read(start + vec2i(1, 1)));
    let low = min(min(first, second), min(third, fourth));
    let high = max(max(first, second), max(third, fourth));
    if all(high - low < vec3f(PLAIN)) {
        return vec4f(mix(mix(first, second, inside.x), mix(third, fourth, inside.x), inside.y), 1);
    }
    var colors: array<vec3f, 12>;
    var bright: array<f32, 12>;
    for (var index = 0; index < 12; index++) {
        let color = sqrt(read(start + PLACES[index]));
        colors[index] = color;
        bright[index] = dot(color, vec3f(0.25, 0.5, 0.25));
    }

    // The edge around each of the four nearest pixels, more of the nearest.
    let far = 1 - inside;
    let edge = edge_at(bright[0], bright[2], bright[3], bright[4], bright[7]) * far.x * far.y
        + edge_at(bright[1], bright[3], bright[4], bright[5], bright[8]) * inside.x * far.y
        + edge_at(bright[3], bright[6], bright[7], bright[8], bright[10]) * far.x * inside.y
        + edge_at(bright[4], bright[7], bright[8], bright[9], bright[11]) * inside.x * inside.y;
    let steep = dot(edge.xy, edge.xy);
    var across = vec2f(1, 0);
    if steep >= 1.0 / 32768 { across = edge.xy / sqrt(steep); }
    let sure = edge.z * edge.z / 4;

    // The surer the edge, the narrower the pixels are mixed across it and the longer along it. A
    // leaning one is as long as a pixel is wide in its direction.
    let lean = 1 / max(abs(across.x), abs(across.y));
    let stretch = vec2f(1 + (lean - 1) * sure, 1 - 0.5 * sure);
    // A window of Lanczos without sines: with more edge, its negative part is smaller.
    let window = mix(0.5, 0.21, sure);
    var sum = vec4f(0);
    for (var index = 0; index < 12; index++) {
        let away = vec2f(PLACES[index]) - inside;
        let turned = vec2f(dot(away, across), dot(away, vec2f(-across.y, across.x))) * stretch;
        let distance = min(dot(turned, turned), 1 / window);
        let wave = 0.4 * distance - 1;
        let fade = window * distance - 1;
        let share = (1.5625 * wave * wave - 0.5625) * fade * fade;
        sum += vec4f(colors[index], 1) * share;
    }
    // Never brighter or darker than the four nearest, which would be a ring.
    return vec4f(clamp(sum.rgb / sum.a, low, high), 1);
}

fn root_at(at: vec2i) -> vec3f {
    let color = read(at);
    return select(color, sqrt(color), IS_LIGHT);
}

@fragment
fn sharpen(in: Corner) -> @location(0) vec4f {
    let pixel = vec2i(in.clip.xy);
    let center = root_at(pixel);
    let up = root_at(pixel + vec2i(0, -1));
    let left = root_at(pixel + vec2i(-1, 0));
    let right = root_at(pixel + vec2i(1, 0));
    let down = root_at(pixel + vec2i(0, 1));
    let low = min(min(up, down), min(left, right));
    let high = max(max(up, down), max(left, right));
    if all(max(high, center) - min(low, center) < vec3f(PLAIN)) {
        return vec4f(without_bands(center * center, in.clip.xy), 1);
    }
    // How much may be taken from each colour before it goes under 0 or over 1.
    let to_black = min(low, center) / max(4 * high, vec3f(0.0001));
    let to_white = (1 - max(high, center)) / max(4 - 4 * low, vec3f(0.0001));
    let room = min(to_black, to_white);
    let taken = min(min(room.r, min(room.g, room.b)), MOST_TAKEN) * SHARPNESS;
    let sharp = (center - (up + left + right + down) * taken) / (1 - 4 * taken);
    // Steeper edges, but no rings around them.
    let color = clamp(sharp, min(low, center), max(high, center));
    return vec4f(without_bands(color * color, in.clip.xy), 1);
}
