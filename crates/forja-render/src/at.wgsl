// What the material of a game reads. It goes after `surface.wgsl` and `shape.wgsl`, beside what
// `coats.rs` writes: `BENDS`, `REACH`, `moved_corner`, `COUNT`, `Numbers`, `numbers_of`, where `coats` is, and the file of the game.

// `coats.rs` writes it for each thing.
struct Coat {
    // How the thing is turned.
    turn: vec4f,
    // Its middle, and seconds since the game began.
    middle: vec4f,
    size: vec4f,
    // Squares along each side of a box that bends, and metres to the places that say where a bent
    // surface looks.
    cells: vec4f,
    // Where the corners are closest, from -1 to 1 along each side, and metres between those that are evenly
    // apart.
    near: vec4f,
    // How much faster they get apart along each side: 0 keeps them even.
    spread: vec4f,
    // The colour of the thing.
    color: vec4f,
    numbers: array<vec4f, COUNT>,
}
struct Coats {
    // The number of the first thing that is here.
    first: u32,
    // Seconds since the last picture.
    ago: f32,
    // The share of their way that corners go: less far away, and 0 where nobody would see it.
    bend: f32,
    // 0 where nobody would see that the surface looks another way once it bends.
    turns_normals: u32,
    // The wind of the scene, in metres per second, and seconds to add to those of each thing.
    wind: vec4f,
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
    // In `corner`, metres to the corners beside it: what is smaller cannot be seen in them. 0 in a model.
    apart: f32,
    // Where the `wind` of the scene goes, in metres per second, in the axes of `own`.
    wind: vec3f,
    // Only in models: where the pixel is in the model before its bones and shapes move it, in the metres of its file.
    rest: vec3f,
    // Only in models: the direction, in the scene and in the model at rest, along which the shapes of its face
    // press the surface most, and what share of its length it loses there.
    pressed_along: vec3f,
    pressed_at_rest: vec3f,
    pressed: f32,
    // The numbers of its material, with those of its entity.
    numbers: Numbers,
}

// `coat_model.wgsl` fills them for `at_of`.
var<private> model_rest: vec3f;
var<private> model_pressed_along: vec3f;
var<private> model_pressed_at_rest: vec3f;
var<private> model_pressed: f32;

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

// The light from all sides, without that of the sun and the lamps, on what looks at a direction.
fn light_from(at: At, toward: vec3f) -> vec3f {
    return light_around(at.world, toward);
}

// The place whose light is being added, for the function `light` of a material.
var<private> lit_place: At;

fn at_of(world: vec3f, normal: vec3f, uv: vec2f, index: u32) -> At {
    var at: At;
    at.world = world;
    let turned = coats.all[index].turn;
    at.own = turn(vec4f(-turned.xyz, turned.w), world - coats.all[index].middle.xyz);
    at.size = coats.all[index].size.xyz;
    at.normal = normal;
    at.uv = uv;
    at.to_eye = toward_eye(world);
    at.seconds = coats.all[index].middle.w + coats.wind.w;
    at.wind = turn(vec4f(-turned.xyz, turned.w), coats.wind.xyz);
    at.rest = model_rest;
    at.pressed_along = model_pressed_along;
    at.pressed_at_rest = model_pressed_at_rest;
    at.pressed = model_pressed;
    at.numbers = numbers_of(index);
    return at;
}

// What the game makes of a `plain` surface, at a place of the thing with that number.
fn coated(plain: Surface, world: vec3f, uv: vec2f, thing: u32) -> Surface {
    let at = at_of(world, plain.normal, uv, thing - coats.first);
    var found = surface(at, plain);
    found.normal = normalize(found.normal);
    if LIGHTS_BEHIND {
        lit_place = at;
        lit_place.normal = found.normal;
    }
    return found;
}

// A corner before and after it bends.
struct Bent {
    world: vec3f,
    normal: vec3f,
}

// Takes a corner to where the material of the game moves it, `ago` seconds before now. `across` and
// `down` are how `uv` changes in a metre along each axis of the thing, and `apart` how far the next corner is.
fn bend(rest: Bent, uv: vec2f, across: vec3f, down: vec3f, apart: f32, thing: u32, ago: f32) -> Bent {
    if !BENDS || coats.bend <= 0 { return rest; }
    let index = thing - coats.first;
    let turned = coats.all[index].turn;
    let step = coats.all[index].cells.w;
    var at = at_of(rest.world, normalize(rest.normal), uv, index);
    at.seconds -= ago;
    at.apart = apart;
    let normal = turn(vec4f(-turned.xyz, turned.w), at.normal);
    let right = normalize(cross(select(vec3f(1, 0, 0), vec3f(0, 1, 0), abs(normal.x) > 0.7), normal));
    let up = cross(normal, right);
    // Where the places beside it go says where the surface looks.
    let place = moved_to(at);
    if !SHOWS_NORMALS || coats.turns_normals == 0 { return Bent(coats.all[index].middle.xyz + turn(turned, place), rest.normal); }
    let beside = moved_to(at_beside(at, right * step, across, down, turned)) - place;
    let above = moved_to(at_beside(at, up * step, across, down, turned)) - place;
    let looks = cross(beside, above);
    let bent = select(normal, normalize(looks), dot(looks, looks) > 0);
    return Bent(coats.all[index].middle.xyz + turn(turned, place), turn(turned, bent));
}

fn at_beside(at: At, step: vec3f, across: vec3f, down: vec3f, turned: vec4f) -> At {
    var beside = at;
    beside.own += step;
    beside.world += turn(turned, step);
    beside.uv += vec2f(dot(across, step), dot(down, step));
    return beside;
}

// Not further than the material says, because nobody looks for the thing there.
fn moved_to(at: At) -> vec3f {
    let step = moved_corner(at) - at.own;
    let long = length(step);
    return at.own + step * (coats.bend * select(1.0, REACH / long, long > REACH));
}

// Leaves out the holes of the surface.
@fragment
fn shadow(in: Corner) {
    let found = surface_of(in, true);
    if found.opacity < found.cutoff { discard; }
}

// The same for each sample.
@fragment
fn first_depth(in: Corner) -> @builtin(sample_mask) u32 {
    var covered = 0u;
    if is_drawn() {
        let found = surface_of(in, true);
        covered = covered_by(found.opacity, found.cutoff);
    }
    return covered;
}

// For what has no holes.
@fragment
fn first_depth_whole() {}
