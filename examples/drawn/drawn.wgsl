// A thing in a drawing: light falls on it in two steps, and shadows end in a line.

fn surface(at: At, plain: Surface) -> Surface {
    var out = plain;
    out.shine = plain.metallic * plain.shine;
    // A bright edge where it turns away from the camera, which tells a character from what is behind.
    let turned = 1 - saturate(dot(plain.normal, at.to_eye));
    let edge = smoothstep(0.55, 0.75, turned) * saturate(plain.normal.y * 0.5 + 0.5);
    out.glow += light_from(at, vec3f(0, 1, 0)) * edge * at.numbers.edge;
    return out;
}

fn light(at: At, facing: f32, clear: f32) -> vec3f {
    let steps = 0.35 * smoothstep(0.02, 0.08, facing) + 0.45 * smoothstep(0.45, 0.51, facing);
    return vec3f(steps * smoothstep(0.35, 0.65, clear));
}
