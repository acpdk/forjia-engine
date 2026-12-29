// A shape with a material of the game. It goes after `shape.wgsl` and `surface.wgsl`, and before
// what `coats.rs` writes: `Numbers`, `COUNT`, `numbers_of` and the file of the game.

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec3f,
    @location(4) @interpolate(flat) thing: u32,
}

// `coats.rs` writes it for each thing.
struct Coat {
    // How the thing is turned.
    turn: vec4f,
    // Its middle, and seconds since the game began.
    middle: vec4f,
    size: vec4f,
    numbers: array<vec4f, COUNT>,
}
@group(1) @binding(0) var<storage, read> coats: array<Coat>;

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

fn corner_of(index: u32, instance: u32, item: Item) -> Corner {
    let placed = place_corner(index, item);
    let clip = view.view_projection * vec4f(placed.world, 1);
    return Corner(clip, placed.world, placed.normal, placed.uv, item.color, instance);
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32, item: Item,
) -> Corner {
    return corner_of(index, instance, item);
}

@vertex
fn vertex_moved(
    @builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32, item: Item, step: Step,
) -> Moved {
    let corner = corner_of(index, instance, item);
    return moved_from(corner.clip, corner.world, step);
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    var plain: Surface;
    plain.color = in.color;
    plain.opacity = 1;
    plain.cutoff = 0.5;
    plain.normal = normalize(in.normal);
    plain.roughness = 1;
    plain.open = 1;
    var at: At;
    at.world = in.world;
    let turned = coats[in.thing].turn;
    at.own = turn(vec4f(-turned.xyz, turned.w), in.world - coats[in.thing].middle.xyz);
    at.size = coats[in.thing].size.xyz;
    at.normal = plain.normal;
    at.uv = in.uv;
    at.to_eye = toward_eye(in.world);
    at.seconds = coats[in.thing].middle.w;
    at.numbers = numbers_of(in.thing);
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
