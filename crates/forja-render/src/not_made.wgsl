// Goes after `model.wgsl` when textures say how the surface looks.
const IS_MADE = false;

fn surface_made(in: Corner) -> Surface {
    return Surface(vec4f(0), vec3f(0), 1, vec3f(0), vec3f(0), 1);
}
