// Keeps light in 10 bits for each colour. Put before the shaders that write or read it.

// Light that is brighter counts as this one. It is white long before.
const BRIGHTEST = 1000.0;

fn to_few_bits(light: vec3f, chance: vec3f) -> vec3f {
    let color = clamp(light, vec3f(0), vec3f(BRIGHTEST));
    // Steps of about half a level of a screen up to white, and wider beyond.
    let part = sqrt(color / (1 + color));
    // Up or down by chance, more the nearer it is, so that the mean of many pictures is right. Always to the
    // nearest, a small change would never arrive: a sixteenth of it is less than half a step.
    return min(floor(part * 1023 + chance), vec3f(1023)) / 1023;
}

fn from_few_bits(bits: vec3f) -> vec3f {
    let part = min(bits * bits, vec3f(BRIGHTEST / (1 + BRIGHTEST)));
    return part / (1 - part);
}
