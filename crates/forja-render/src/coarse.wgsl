// Large soft things drawn with a quarter of the pixels, and put on the picture.

// The depth of the solid things, with every pixel.
@group(1) @binding(0) var depths: texture_depth_2d;
// The same with a quarter of them, and what was drawn there.
@group(1) @binding(1) var coarse_depths: texture_depth_2d;
@group(1) @binding(2) var coarse: texture_2d<f32>;

// How different two distances are, as a share of them, for one to count half as much for the other.
const APART = 0.02;

struct Corner {
    @builtin(position) clip: vec4f,
}

// One triangle that covers the whole target.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1), f32(index >> 1)) * 2;
    return Corner(vec4f(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1));
}

// The nearest and the farthest of four pixels take turns, so that both sides of an edge are known.
@fragment
fn shrink(in: Corner) -> @builtin(frag_depth) f32 {
    let pixel = vec2i(in.clip.xy);
    let last = vec2i(textureDimensions(depths)) - 1;
    var low = 1.0;
    var high = 0.0;
    for (var index = 0; index < 4; index++) {
        let depth = textureLoad(depths, min(pixel * 2 + vec2i(index & 1, index >> 1), last), 0);
        low = min(low, depth);
        high = max(high, depth);
    }
    return select(low, high, ((pixel.x + pixel.y) & 1) == 0);
}

// Joins the four around, more those that are as far as this pixel.
@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let last = vec2i(textureDimensions(coarse)) - 1;
    let away = metres_away(textureLoad(depths, vec2i(in.clip.xy), 0));
    let at = in.clip.xy / 2 - 0.5;
    let part = fract(at);
    var sum = vec4f(0);
    var shares = 0.0;
    for (var index = 0; index < 4; index++) {
        let corner = vec2i(index & 1, index >> 1);
        let place = clamp(vec2i(floor(at)) + corner, vec2i(0), last);
        let beside = mix(1 - part, part, vec2f(corner));
        let there = metres_away(textureLoad(coarse_depths, place, 0));
        let share = (beside.x * beside.y + 0.001) / (1 + abs(there - away) / (away * APART));
        sum += textureLoad(coarse, place, 0) * share;
        shares += share;
    }
    return sum / shares;
}
