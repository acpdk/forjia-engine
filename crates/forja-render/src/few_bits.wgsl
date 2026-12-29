// Keeps light in 10 bits for each colour. Put before the shaders that write or read it.

// Light that is brighter counts as this one. It is white long before.
const BRIGHTEST = 1000.0;

// Red and green have one bit more, in the two that are left.
const STEPS = vec3f(2047, 2047, 1023);

fn to_few_bits(light: vec3f, chance: vec3f) -> vec4f {
    let color = clamp(light, vec3f(0), vec3f(BRIGHTEST));
    // Steps of less than half a level of a screen up to white, and wider beyond.
    let part = sqrt(color / (1 + color));
    // Up or down by chance, more the nearer it is, so that the mean of many pictures is right. Always to the
    // nearest, a small change would never arrive: a sixteenth of it is less than half a step.
    let code = vec3u(min(floor(part * STEPS + chance), STEPS));
    let high = vec3f(vec3u(code.rg >> vec2u(1), code.b)) / 1023;
    return vec4f(high, f32((code.r & 1) * 2 + (code.g & 1)) / 3);
}

fn from_few_bits(bits: vec4f) -> vec3f {
    // The last bits of red and green, without whole numbers, which are slower.
    let red = step(0.5, bits.a);
    let green = bits.a * 3 - red * 2;
    let part = (bits.rgb * vec3f(2046, 2046, 1023) + vec3f(red, green, 0)) / STEPS;
    let tamed = min(part * part, vec3f(BRIGHTEST / (1 + BRIGHTEST)));
    return tamed / (1 - tamed);
}
