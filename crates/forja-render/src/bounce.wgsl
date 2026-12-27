// The light that the things of a room send to each place in it. What the middle of the room sees is
// cut in patches, and each one lights every place as its size, distance and slope say.
@group(0) @binding(0) var sides: texture_2d_array<f32>;
@group(0) @binding(1) var depths: texture_depth_2d_array;
@group(0) @binding(2) var patch_light: texture_2d<f32>;
@group(0) @binding(3) var patch_places: texture_2d<f32>;
@group(0) @binding(4) var patch_normals: texture_2d<f32>;
struct Box {
    // From the box, whose sides are at -1 and 1, to metres from its middle.
    axes: array<vec4f, 3>,
}
@group(0) @binding(5) var<uniform> box: Box;

// Patches along a side of what is seen to each direction, and pixels of each, as in `reflections.rs`.
const PATCHES = 16;
const PIXELS = 16;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32(index & 1), f32(index >> 1)) * 4 - 1, 0, 1);
}

// Where a pixel of a side looks at, one metre in front, as in `reflections.rs`.
fn look(face: i32, pixel: vec2f) -> vec3f {
    let at = pixel / f32(PATCHES * PIXELS) * 2 - 1;
    switch face {
        case 0: { return vec3f(-1, -at.y, -at.x); }
        case 1: { return vec3f(1, -at.y, at.x); }
        case 2: { return vec3f(-at.x, 1, at.y); }
        case 3: { return vec3f(-at.x, -1, -at.y); }
        case 4: { return vec3f(-at.x, -at.y, 1); }
        default: { return vec3f(at.x, -at.y, -1); }
    }
}

fn place_of(face: i32, pixel: vec2i) -> vec3f {
    let inside = clamp(pixel, vec2i(0), vec2i(PATCHES * PIXELS - 1));
    let away = NEAR * FAR / (FAR - textureLoad(depths, inside, face, 0) * (FAR - NEAR));
    return look(face, vec2f(inside) + 0.5) * away;
}

struct Patch {
    // And the solid angle that it takes.
    @location(0) light: vec4f,
    // From the middle, and 1 for the sky.
    @location(1) place: vec4f,
    @location(2) normal: vec4f,
}

@fragment
fn patches(@builtin(position) position: vec4f) -> Patch {
    let at = vec2i(position.xy);
    let face = at.x / PATCHES;
    let corner = vec2i(at.x % PATCHES, at.y) * PIXELS;
    var sum = vec3f(0);
    for (var y = 1; y < PIXELS; y += 2) {
        for (var x = 1; x < PIXELS; x += 2) {
            sum += min(textureLoad(sides, corner + vec2i(x, y), face, 0).rgb, vec3f(100));
        }
    }
    let middle = corner + PIXELS / 2;
    let place = place_of(face, middle);
    // The neighbours that are nearer in depth, so that an edge does not tilt it.
    let left = place - place_of(face, middle - vec2i(1, 0));
    let right = place_of(face, middle + vec2i(1, 0)) - place;
    let above = place - place_of(face, middle - vec2i(0, 1));
    let below = place_of(face, middle + vec2i(0, 1)) - place;
    let across = select(right, left, dot(left, left) < dot(right, right));
    let down = select(below, above, dot(above, above) < dot(below, below));
    var normal = normalize(cross(across, down));
    if dot(normal, place) > 0 { normal = -normal; }
    let toward = look(face, vec2f(middle));
    let away = dot(toward, toward);
    let angle = 4 / (f32(PATCHES * PATCHES) * away * sqrt(away));
    let is_sky = textureLoad(depths, middle, face, 0) >= 1;
    return Patch(
        vec4f(sum / f32(PIXELS * PIXELS / 4), angle),
        vec4f(place, select(0.0, 1.0, is_sky)),
        vec4f(normal, 0),
    );
}

@fragment
fn gather(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let side = i32(BOUNCES);
    let pixel = vec2i(position.xy);
    let cell = vec3f(vec3i(pixel.x % side, pixel.y % side, pixel.x / side));
    let at = (cell + 0.5) / BOUNCES * 2 - 1;
    let origin = box.axes[0].xyz * at.x + box.axes[1].xyz * at.y + box.axes[2].xyz * at.z;
    let axis = pixel.y / side;
    let sign = select(-1.0, 1.0, axis % 2 == 0);
    let normal = select(vec3f(0), vec3f(sign), vec3i(0, 1, 2) == vec3i(axis / 2));
    var sum = vec4f(0);
    for (var y = 0; y < PATCHES; y++) {
        for (var x = 0; x < PATCHES * 6; x++) {
            let light = textureLoad(patch_light, vec2i(x, y), 0);
            let place = textureLoad(patch_places, vec2i(x, y), 0);
            var toward = normalize(place.xyz);
            var angle = light.a;
            if place.w == 0 {
                let away = dot(place.xyz, place.xyz);
                let slope = textureLoad(patch_normals, vec2i(x, y), 0).xyz;
                let area = light.a * away / max(-dot(toward, slope), 0.1);
                let ray = place.xyz - origin;
                let far = dot(ray, ray);
                toward = ray / sqrt(max(far, 0.0001));
                // Not nearer than its own size.
                angle = area * max(-dot(toward, slope), 0) / (far + area);
            }
            sum += vec4f(light.rgb, 1) * (max(dot(toward, normal), 0) * angle);
        }
    }
    return vec4f(sum.rgb / max(sum.a, 0.0001), 1);
}
