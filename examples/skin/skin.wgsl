// Skin that is alive. Light goes some millimetres into it, red the farthest; oil shines over its pores; fine
// hairs catch the light at its edge; where a gesture of a face presses it, it folds; and `blood` brings colour to it.

const WIDE_FOLD = 0.0085;
const FINE_FOLD = 0.0022;

fn chances(cell: vec3i) -> vec3f {
    return vec3f(chance(cell), chance(cell + vec3i(71, 13, 5)), chance(cell + vec3i(7, 91, 37)));
}

// Folds across a direction: how deep a place is in one, from 0 to 1, and how that changes along the direction.
// Waves in random places, each along its own direction, are joined by their phase (phasor noise, Tricard and
// others, 2019), so that folds go on and split as real ones do and need no image.
fn folds(place: vec3f, along: vec3f, size: f32) -> vec2f {
    let side = 2.4 * size;
    let at = place / side;
    let first = vec3i(floor(at)) - 1;
    var sum = vec2f(0);
    for (var index = 0; index < 27; index++) {
        let cell = first + vec3i(index % 3, index / 3 % 3, index / 9);
        let away = at - vec3f(cell) - chances(cell);
        // Longer across the folds, so that they go on.
        let across = dot(away, along);
        let near = exp(-1.6 * dot(away, away) - 2.5 * across * across);
        let phase = 6.2831853 * dot(away, along) * side / size + 6.2831853 * chance(cell + vec3i(0, 0, 211));
        sum += near * vec2f(cos(phase), sin(phase));
    }
    // Where waves disagree there is no fold, instead of a broken one.
    let agree = smoothstep(0.1, 0.6, length(sum));
    let wave = sum / max(length(sum), 0.000001);
    let high = 0.5 + 0.5 * wave.x;
    return vec2f(high * high * high, 1.5 * high * high * wave.y * 6.2831853) * agree;
}

fn surface(at: At, plain: Surface) -> Surface {
    var out = plain;
    out.softness = vec3f(1.7, 0.55, 0.3) * at.numbers.depth;
    out.shine = 0.028;
    out.oil = at.numbers.oil;
    // Fine hairs.
    out.sheen = plain.color * at.numbers.fuzz;

    let pressed = at.pressed * at.numbers.folds;
    if pressed > 0.02 {
        let much = smoothstep(0.05, 0.5, pressed);
        let wide = folds(at.rest, at.pressed_at_rest, WIDE_FOLD);
        let fine = folds(at.rest, at.pressed_at_rest, FINE_FOLD);
        let slope = wide.y * 0.1 * much + fine.y * 0.018 * much;
        out.normal = normalize(plain.normal - at.pressed_along * slope);
        out.open *= 1 - 0.4 * much * wide.x;
        out.color *= 1 - vec3f(0.06, 0.18, 0.18) * much * wide.x;
    }
    // Blood is where the skin is already redder, and leaves it where it is pressed.
    let red = saturate((plain.color.r / max(plain.color.g, 0.01) - 1.35) * 1.4);
    let blood = at.numbers.blood * (0.2 + red) - at.pressed * 0.12 * at.numbers.folds;
    out.color *= exp(-vec3f(0.12, 0.75, 0.62) * blood);
    return out;
}
