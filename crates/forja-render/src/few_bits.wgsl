// Keeps light in 10 bits for each colour. Put before the shaders that write or read it.

// Light up to 60,000, with steps of about 1.5 % that are linear near black: less than one level of a screen.
const FINE = 64.0;
const WHOLE = 15.160;

fn to_few_bits(light: vec3f, chance: vec3f) -> vec3f {
    let part = log(1 + clamp(light, vec3f(0), vec3f(60000)) * FINE) / WHOLE;
    // Up or down by chance, more the nearer it is, so that the mean of many pictures is right. Always to the
    // nearest, a small change would never arrive: a sixteenth of it is less than half a step.
    return min(floor(part * 1023 + chance), vec3f(1023)) / 1023;
}

fn from_few_bits(bits: vec3f) -> vec3f {
    return (exp(bits * WHOLE) - 1) / FINE;
}
