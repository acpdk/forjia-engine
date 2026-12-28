// Puffs of fire, smoke, sparks or rain, which always look at the camera.

// The depth of the solid things.
@group(1) @binding(0) var depths: texture_depth_2d;

struct Corner {
    @builtin(position) clip: vec4f,
    // From -1 to 1 to each side.
    @location(0) at: vec2f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) hides: f32,
    @location(3) world: vec3f,
    // Where its noise is, the part of its life that has passed and how ragged it is.
    @location(4) @interpolate(flat) noise: vec3f,
    @location(5) @interpolate(flat) size: f32,
}

// Noise that changes across a puff, and in all its life.
const FOLDS = 2.4;
const CHANGES = 2.5;
// Light goes through a puff and comes out of its other side.
const GOES_THROUGH = 0.25;

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) centre: vec3f,
    @location(1) size: f32,
    @location(2) color: vec4f,
    // 0 when it adds its light to what is behind.
    @location(3) hides: f32,
    // The noise of `Corner`, and 1 when light falls on it.
    @location(4) look: vec4f,
    // Its way, as long as the times that it is longer than wide, less 1.
    @location(5) stretch: vec3f,
) -> Corner {
    let at = vec2f(f32(index >> 1), f32(index & 1)) * 2 - 1;
    // The first two rows of the matrix are the right and the top of the picture.
    let rows = transpose(view.view_projection);
    let right = normalize(rows[0].xyz);
    let top = normalize(rows[1].xyz);
    // Its way in the picture: what goes towards the camera is not seen longer.
    let going = vec2f(dot(stretch, right), dot(stretch, top));
    let longer = length(going);
    let along = select(vec2f(0, 1), going / max(longer, 0.0001), longer > 0.0001);
    let long = right * along.x + top * along.y;
    let wide = right * along.y - top * along.x;
    let world = centre + (wide * at.x + long * at.y * (1 + longer)) * size / 2;
    let aside = wide * at.x + long * at.y;
    let clip = view.view_projection * vec4f(world, 1);
    var light = vec3f(1);
    if look.w > 0 { light = light_on(centre, aside, size); }
    return Corner(clip, at, color * vec4f(light, 1), hides, world, look.xyz, size);
}

// Light on a corner of a puff, which is a ball: the picture joins those of the four.
fn light_on(centre: vec3f, aside: vec3f, size: f32) -> vec3f {
    let toward = normalize(select(view.eye.xyz, view.place.xyz - centre, view.eye.w > 0));
    let normal = normalize(aside + toward);
    let place = centre + normal * size / 4;
    // The lamps are those of the pixel of its middle.
    let middle = view.view_projection * vec4f(centre, 1);
    let tiles = vec2f(textureDimensions(lamp_tiles)) * f32(LAMP_TILE);
    let across = middle.xy / max(middle.w, 0.0001) * vec2f(0.5, -0.5) + 0.5;
    let pixel = vec4f(clamp(across * tiles, vec2f(0), tiles - 1), 0, 1);
    let front = sun_on(place, normal) + near_lamps_on(pixel, place, normal);
    let back = sun_on(place, -normal) + near_lamps_on(pixel, place, -normal);
    return light_around(place, normal) + mix(front, back, GOES_THROUGH);
}

// A number from 0 to 1 for each whole place.
fn chance(place: vec3i) -> f32 {
    let bits = vec3u(place) * vec3u(1597334673, 3812015801, 2798796415);
    let mixed = (bits.x ^ bits.y ^ bits.z) * 1597334673;
    return f32((mixed ^ (mixed >> 15)) >> 8) / 16777216;
}

// The same with smooth changes between them.
fn smooth_chance(place: vec3f) -> f32 {
    let low = vec3i(floor(place));
    let part = fract(place);
    let s = part * part * (3 - 2 * part);
    let a = mix(chance(low), chance(low + vec3i(1, 0, 0)), s.x);
    let b = mix(chance(low + vec3i(0, 1, 0)), chance(low + vec3i(1, 1, 0)), s.x);
    let c = mix(chance(low + vec3i(0, 0, 1)), chance(low + vec3i(1, 0, 1)), s.x);
    let d = mix(chance(low + vec3i(0, 1, 1)), chance(low + vec3i(1, 1, 1)), s.x);
    return mix(mix(a, b, s.y), mix(c, d, s.y), s.z);
}

// How much of a puff there is, from 0 to 1, and how far from its ragged edge.
fn thickness(in: Corner) -> vec2f {
    let inside = saturate(1 - dot(in.at, in.at));
    if in.noise.z == 0 { return vec2f(inside * inside, 1); }
    let place = vec3f(in.at * FOLDS + in.noise.x * vec2f(311, 173), in.noise.y * CHANGES + in.noise.x * 97);
    let noise = smooth_chance(place) * 0.65 + smooth_chance(place * 2.3 + 19) * 0.35;
    // It eats more as the puff grows old.
    let eaten = in.noise.z * noise * mix(0.8, 1.6, in.noise.y);
    let deep = saturate(inside - eaten);
    let left = saturate(deep / (1 - 0.7 * in.noise.z));
    return vec2f(left * left * (3 - 2 * left), deep);
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let thick = thickness(in);
    var alpha = in.color.a * thick.x;
    // The thin edge of a flame is colder: its colour goes on in the same way.
    let hottest = max(max(in.color.r, max(in.color.g, in.color.b)), 0.0001);
    // Direct3D gives no number for 0 raised to 0.
    let share = max(in.color.rgb / hottest, vec3f(0.0001));
    let color = in.color.rgb * pow(share, vec3f(1 - thick.y));
    // It ends softly where it meets something solid.
    let behind = metres_away(textureLoad(depths, vec2i(in.clip.xy), 0));
    alpha *= saturate((behind - metres_away(in.clip.z)) / max(in.size * 0.25, 0.001));
    // When a fire burns in the middle of a room, all its reflections would be only flames.
    if view.sky_ground.w < 0 { alpha *= smoothstep(0.5, 1.5, distance(in.world, view.place.xyz)); }
    // Fog hides light, and only what hides something takes its colour.
    let fog = fog_before(in.world);
    let light = color * fog.a + fog.rgb * in.hides;
    return vec4f(light * alpha, alpha * in.hides);
}
