// Letters on the things of the scene, or above them.

// Least width of the line around the letters.
const LEAST_PIXELS = 1.5;

@group(1) @binding(0) var letters: texture_2d_array<f32>;

struct Letter {
    // Upper left corner of its square, and its whole sides.
    @location(0) corner: vec3f,
    @location(1) across: vec3f,
    @location(2) down: vec3f,
    @location(3) color: vec3f,
    // Its place in the texture, the heights of a line in its side, how many of them it grows, and 1
    // when light falls on it.
    @location(4) place: vec4f,
    // How far it moves in the picture to start at a whole pixel, and 1 when none is half covered.
    @location(5) offset: vec3f,
}

struct Pixel {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) world: vec3f,
    @location(2) @interpolate(flat) normal: vec3f,
    @location(3) @interpolate(flat) color: vec3f,
    @location(4) @interpolate(flat) place: vec4f,
    @location(5) @interpolate(flat) is_hard: f32,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, letter: Letter) -> Pixel {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    var out: Pixel;
    out.world = letter.corner + letter.across * corner.x + letter.down * corner.y;
    out.clip = view.view_projection * vec4f(out.world, 1);
    out.clip += vec4f(letter.offset.xy * out.clip.w, 0, 0);
    // What looks at the camera is not seen from the middle of a room.
    if view.sky_ground.w < 0 && letter.place.w == 0 { out.clip = vec4f(0, 0, 2, 1); }
    out.at = corner * f32(SIDE - 1);
    out.normal = normalize(cross(letter.down, letter.across));
    out.color = letter.color;
    out.place = letter.place;
    out.is_hard = letter.offset.z;
    return out;
}

fn seen(in: Pixel) -> Seen {
    // Heights of a line in a pixel of the picture.
    let change = fwidth(in.at);
    let pixel = max((change.x + change.y) / 2 * in.place.y / f32(SIDE - 1), 0.000001);
    let read = distance_at(u32(in.place.x), in.at);
    // From far away a line around the letters stays wide enough to be seen.
    let grown = select(0.0, max(in.place.z, LEAST_PIXELS * pixel), in.place.z > 0);
    let inside = (read + min(grown, FURTHEST)) / pixel;
    let shown = select(saturate(inside + 0.5), step(0, inside), in.is_hard > 0);
    let covers = shown * step(-FURTHEST, read);
    let toward = select(view.eye.xyz, view.place.xyz - in.world, view.eye.w > 0);
    if covers <= 0 || (in.place.w > 0 && dot(in.normal, toward) <= 0) { discard; }
    var light = vec3f(1);
    if in.place.w > 0 {
        light = light_around(in.world, in.normal) * contact_at(in.clip)
            + sun_on(in.world, in.normal) + lamps_on(in.clip, in.world, in.normal);
    }
    let whole = seen_in_room(vec4f(through_fog(in.color * light, in.world), 1), in.color, in.world);
    return Seen(whole.light * covers, whole.share * covers);
}

@fragment
fn fragment(in: Pixel) -> @location(0) vec4f {
    return seen(in).light;
}

@fragment
fn fragment_in_room(in: Pixel) -> Seen {
    return seen(in);
}
