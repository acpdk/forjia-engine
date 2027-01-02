// How wide the edge of a velvet is that shines.
const FUZZ_WIDTH = 0.3;

// Light that the short hairs of a velvet send to the eye: the sheen of Estevez and Kulla, 2017.
fn sheen(normal: vec3f, eye: vec3f, light: vec3f) -> f32 {
    let to_half = saturate(dot(normal, normalize(eye + light)));
    let sharp = 1 / FUZZ_WIDTH;
    let spread = (2 + sharp) * pow(1 - to_half * to_half, sharp / 2) / (2 * 3.14159265);
    let to_light = saturate(dot(normal, light));
    let to_eye = saturate(dot(normal, eye));
    return spread / (4 * max(to_light + to_eye - to_light * to_eye, 0.05)) * 3.14159265;
}
