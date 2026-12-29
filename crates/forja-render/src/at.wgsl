// What the material of a game reads. It goes after `surface.wgsl` and `shape.wgsl`, beside what
// `coats.rs` writes: `COUNT`, `Numbers`, `numbers_of`, where `coats` is, and the file of the game.

// `coats.rs` writes it for each thing.
struct Coat {
    // How the thing is turned.
    turn: vec4f,
    // Its middle, and seconds since the game began.
    middle: vec4f,
    size: vec4f,
    numbers: array<vec4f, COUNT>,
}
struct Coats {
    // The number of the first thing that is here.
    first: u32,
    all: array<Coat>,
}

// Where on a thing a pixel is. The materials of a game read it.
struct At {
    // In the scene, in metres.
    world: vec3f,
    // From the middle of the thing, in metres, before it turns: it goes with the thing.
    own: vec3f,
    // Of the whole thing, before it turns.
    size: vec3f,
    // Where the surface looks in the scene.
    normal: vec3f,
    // From 0 to 1, from the top left corner of an image.
    uv: vec2f,
    // The direction to the camera.
    to_eye: vec3f,
    // Since the game began, without the time in menus.
    seconds: f32,
    // The numbers of its material, with those of its entity.
    numbers: Numbers,
}

// What the name of an image is: its place among those that hold the same.
struct ImageOfColors {
    layer: i32,
}
struct ImageOfNumbers {
    layer: i32,
}

// The pixel of an image of colours, as sharp as the picture needs. `how` is `soft` or `pixelated`.
fn image_at(image: ImageOfColors, how: sampler, uv: vec2f) -> vec4f {
    return textureSampleBias(images_of_colors, how, uv, image.layer, sharpness());
}

// The same from the copy that is 2 to the `level` times smaller, also inside an `if`.
fn image_at_level(image: ImageOfColors, how: sampler, uv: vec2f, level: f32) -> vec4f {
    return textureSampleLevel(images_of_colors, how, uv, image.layer, level);
}

// Both for an image that `holds` numbers.
fn numbers_at(image: ImageOfNumbers, how: sampler, uv: vec2f) -> vec4f {
    return textureSampleBias(images_of_numbers, how, uv, image.layer, sharpness());
}
fn numbers_at_level(image: ImageOfNumbers, how: sampler, uv: vec2f, level: f32) -> vec4f {
    return textureSampleLevel(images_of_numbers, how, uv, image.layer, level);
}

// Where the surface looks with the `relief` that an image has there.
fn relief_at(at: At, relief: vec4f) -> vec3f {
    return add_relief(at.normal, relief.xyz * 2 - 1, at.world, at.uv);
}

// What the game makes of a `plain` surface, at a place of the thing with that number.
fn coated(plain: Surface, world: vec3f, uv: vec2f, thing: u32) -> Surface {
    let index = thing - coats.first;
    var at: At;
    at.world = world;
    let turned = coats.all[index].turn;
    at.own = turn(vec4f(-turned.xyz, turned.w), world - coats.all[index].middle.xyz);
    at.size = coats.all[index].size.xyz;
    at.normal = plain.normal;
    at.uv = uv;
    at.to_eye = toward_eye(world);
    at.seconds = coats.all[index].middle.w;
    at.numbers = numbers_of(index);
    var found = surface(at, plain);
    found.normal = normalize(found.normal);
    return found;
}

// Leaves out the holes of the surface.
@fragment
fn shadow(in: Corner) {
    let found = surface_of(in, true);
    if found.opacity < found.cutoff { discard; }
}
