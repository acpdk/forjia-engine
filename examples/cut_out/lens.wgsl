// A film with the blur of a lens: what is `sharp` metres away is sharp, and the rest blurs with its distance.
// `open` is how fast, `room` how much of it is not seen yet, and `most` the largest blur. The last two are
// shares of the height of the picture.

const TAPS: i32 = 16;

// The radius of the blur, as a share of the height of the picture. Negative in front of what is sharp.
fn blur_of(away: f32, numbers: Numbers) -> f32 {
    let far = numbers.open * (1 - numbers.sharp / away);
    // Around what is sharp there is some room where all is.
    return clamp(sign(far) * max(abs(far) - numbers.room, 0), -numbers.most, numbers.most);
}

fn surface(at: At, plain: Surface) -> Surface {
    let pixel = pixel_size();
    let wide = vec2f(pixel.x / pixel.y, 1);
    let here = away_at(at.uv);
    let own = abs(blur_of(here, at.numbers));
    var sum = plain.color;
    var weights = 1.0;
    for (var tap = 1; tap < TAPS; tap++) {
        let far = sqrt(f32(tap) / f32(TAPS)) * at.numbers.most;
        let turn = f32(tap) * 2.39996;
        let uv = at.uv + vec2f(cos(turn), sin(turn)) * wide * far;
        let away = away_at(uv);
        var reach = abs(blur_of(away, at.numbers));
        // What is behind does not spread over what is in front of it.
        if away > here { reach = min(reach, own); }
        let weight = smoothstep(far - 1.5 * pixel.y, far + 1.5 * pixel.y, reach);
        sum += behind_at(uv).color * weight;
        weights += weight;
    }
    var out = plain;
    out.color = sum / weights;
    return out;
}
