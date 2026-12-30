// A large surface with a small image that is not seen to repeat: each corner of a net of triangles has a
// piece of the image, moved and turned by chance, and each pixel mixes those of its triangle. It is the
// hex-tiling of Morten Mikkelsen, https://jcgt.org/published/0011/03/05/.

// A piece that weighs less is not read, so most pixels read one or two.
const LEAST_WEIGHT = 0.1;
// More than the smaller copies that any image has: the last one is the mean of the image.
const LAST_LEVEL = 20.0;

struct Piece {
    cell: vec2i,
    weight: f32,
}

fn turned(place: vec2f, angle: f32) -> vec2f {
    return vec2f(cos(angle) * place.x - sin(angle) * place.y, sin(angle) * place.x + cos(angle) * place.y);
}

// The corners of the triangle where a place is, and how near each one is.
fn pieces_at(place: vec2f) -> array<Piece, 3> {
    let skewed = vec2f(place.x - place.y / sqrt(3.0), place.y * 2 / sqrt(3.0));
    let low = vec2i(floor(skewed));
    let part = fract(skewed);
    let is_upper = part.x + part.y > 1;
    let corner = select(low, low + 1, is_upper);
    let near = select(vec3f(1 - part.x - part.y, part), vec3f(part.x + part.y - 1, 1 - part.yx), is_upper);
    return array(Piece(corner, near.x), Piece(low + vec2i(1, 0), near.y), Piece(low + vec2i(0, 1), near.z));
}

fn surface(at: At, plain: Surface) -> Surface {
    let uv = at.uv * at.numbers.repeats;
    let across = dpdx(uv);
    let down = dpdy(uv);
    var pieces = pieces_at(uv * at.numbers.pieces);
    var total = 0.0;
    for (var i = 0; i < 3; i++) {
        pieces[i].weight = pow(pieces[i].weight, at.numbers.edge);
        total += pieces[i].weight;
    }
    var kept = 0.0;
    for (var i = 0; i < 3; i++) {
        pieces[i].weight = max(pieces[i].weight / total - LEAST_WEIGHT, 0);
        kept += pieces[i].weight;
    }

    let mean = image_at_level(color, soft, vec2f(0), LAST_LEVEL).rgb;
    // Without how the whole image leans, or each turned piece would shine to another side.
    let lean = numbers_at_level(relief, soft, vec2f(0), LAST_LEVEL).xy;
    let is_free = all(at.numbers.steps == vec2f(0));
    var mixed = vec3f(0);
    var bump = vec3f(0);
    var squares = 0.0;
    for (var i = 0; i < 3; i++) {
        let weight = pieces[i].weight / kept;
        if weight <= 0 { continue; }
        let cell = pieces[i].cell;
        let angle = (chance(vec3i(cell, 0)) - 0.5) * 2 * radians(at.numbers.turn);
        var moved = vec2f(chance(vec3i(cell, 1)), chance(vec3i(cell, 2)));
        // Whole steps, so that the joints of tiles or bricks stay in line.
        if !is_free { moved = floor(moved * at.numbers.steps) / at.numbers.steps; }
        let place = turned(uv, angle) + moved;
        let right = turned(across, angle);
        let below = turned(down, angle);
        mixed += weight * (image_at_gradient(color, soft, place, right, below).rgb - mean);
        let found = numbers_at_gradient(relief, soft, place, right, below).xyz;
        // The relief turns back with its piece. Its green looks up, and V goes down.
        let slope = turned(vec2f(1, -1) * (found.xy - lean), -angle);
        bump += weight * vec3f(slope.x, -slope.y, found.z - 0.5);
        squares += weight * weight;
    }
    // To mix things that have nothing to do with each other takes contrast away. Tiles in line are alike.
    let contrast = select(1.0, inverseSqrt(squares), is_free);
    var out = plain;
    out.color = max(mean + mixed * contrast, vec3f(0));
    out.normal = relief_at(at, vec4f(bump * vec3f(contrast, contrast, 1) + 0.5, 1));
    return out;
}
