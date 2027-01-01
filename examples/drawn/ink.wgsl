// A film with a dark line around what is in front of something.

fn surface(at: At, plain: Surface) -> Surface {
    // Of a flat surface, however much it leans, 1 divided by how far it is changes the same in each pixel.
    // So there the middle of two neighbours is this one, and what is left is a jump to something behind.
    let step = pixel_size() * max(floor(1 / (540 * pixel_size().y)), 1);
    let here = away_at(at.uv);
    let across = 1 / away_at(at.uv - vec2f(step.x, 0)) + 1 / away_at(at.uv + vec2f(step.x, 0));
    let down = 1 / away_at(at.uv - vec2f(0, step.y)) + 1 / away_at(at.uv + vec2f(0, step.y));
    let behind = 1 / max(min(across, down) - 1 / here, 0.00001);
    let least = 0.05 + 0.01 * here;
    let line = smoothstep(least, 2 * least, behind - here);
    var out = plain;
    out.color = plain.color * (1 - line * at.numbers.dark);
    return out;
}
