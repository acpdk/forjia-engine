// Puffs of fire, smoke, sparks or rain, which always look at the camera.

// The depth of the solid things.
@group(1) @binding(0) var depths: texture_depth_2d;
// The cells of the image of a puff, one in each layer.
@group(2) @binding(0) var images: texture_2d_array<f32>;
@group(2) @binding(1) var image_sampler: sampler;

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
    // Where its light comes from, across the puff; 0 when it shines by itself. In a flame, how many
    // times its height its air has climbed, and how many times higher than wide it is.
    @location(6) @interpolate(flat) toward: vec2f,
    // The two cells of its image that are mixed and how much of the second; -1 without image.
    @location(7) @interpolate(flat) cells: vec3f,
    // The colour of a flame where it is cold or of the fire of a blast, and what the puff is made of.
    @location(8) @interpolate(flat) other: vec4f,
}

// What a puff is made of, as `Matter` of the schema.
const FLAMES = 1.0;
const BLAST = 2.0;

// Noise that changes across a puff, and in all its life.
const FOLDS = 2.4;
const CHANGES = 2.5;
// Light goes through a puff and comes out of its other side.
const GOES_THROUGH = 0.25;
// How much the side of a curl that looks at the light differs from the other, and how far from each
// other they are looked at.
const CURLS = 2.2;
const CURL = 0.22;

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
    // How much of the light of the sun, of what is around and of the lamps reaches it.
    @location(6) reached: vec3f,
    // The cells of `Corner`, and how much it is turned.
    @location(7) cells: vec4f,
    @location(8) other: vec4f,
) -> Corner {
    let at = vec2f(f32(index >> 1), f32(index & 1)) * 2 - 1;
    // The first two rows of the matrix are the right and the top of the picture.
    let rows = transpose(view.view_projection);
    let right = normalize(rows[0].xyz);
    let top = normalize(rows[1].xyz);
    // Its way in the picture: what goes towards the camera is not seen longer.
    let going = vec2f(dot(stretch, right), dot(stretch, top));
    let longer = length(going);
    let along = select(vec2f(sin(cells.w), cos(cells.w)), going / max(longer, 0.0001), longer > 0.0001);
    let long = right * along.x + top * along.y;
    let wide = right * along.y - top * along.x;
    let world = centre + (wide * at.x + long * at.y * (1 + longer)) * size / 2;
    let aside = wide * at.x + long * at.y;
    let clip = view.view_projection * vec4f(world, 1);
    var light = vec3f(1);
    if look.w > 0 { light = light_on(centre, aside, size, reached); }
    // Without a sun, from above.
    let has_sun = max(view.sun_color.r, max(view.sun_color.g, view.sun_color.b)) > 0;
    let source = select(vec3f(0, 1, 0), view.sun.xyz, has_sun);
    var toward = vec2f(dot(source, wide), dot(source, long)) * look.w;
    if other.a == FLAMES { toward = reached.xy; }
    return Corner(clip, at, color * vec4f(light, 1), hides, world, look.xyz, size, toward, cells.xyz, other);
}

// Light on a corner of a puff, which is a ball: the picture joins those of the four.
fn light_on(centre: vec3f, aside: vec3f, size: f32, reached: vec3f) -> vec3f {
    let toward = normalize(select(view.eye.xyz, view.place.xyz - centre, view.eye.w > 0));
    let normal = normalize(aside + toward);
    let place = centre + normal * size / 4;
    // The lamps are those of the pixel of its middle.
    let middle = view.view_projection * vec4f(centre, 1);
    let tiles = vec2f(textureDimensions(lamp_tiles)) * f32(LAMP_TILE);
    let across = middle.xy / max(middle.w, 0.0001) * vec2f(0.5, -0.5) + 0.5;
    let pixel = vec4f(clamp(across * tiles, vec2f(0), tiles - 1), 0, 1);
    let front = sun_on(place, normal) * reached.x + near_lamps_on(pixel, place, normal) * reached.z;
    let back = sun_on(place, -normal) * reached.x + near_lamps_on(pixel, place, -normal) * reached.z;
    return light_around(place, normal) * reached.y + mix(front, back, GOES_THROUGH);
}

// The noise of a puff, from 0 to 1.
fn noise_at(in: Corner, at: vec2f) -> f32 {
    let place = vec3f(at * FOLDS + in.noise.x * vec2f(311, 173), in.noise.y * CHANGES + in.noise.x * 97);
    return smooth_chance(place) * 0.65 + smooth_chance(place * 2.3 + 19) * 0.35;
}

// Light on its curls: more where there is less smoke toward the light than here.
fn curls(in: Corner) -> f32 {
    if in.noise.z == 0 || dot(in.toward, in.toward) == 0 { return 1; }
    // The noise is what eats the smoke, so there is less of it where the noise is higher.
    let change = noise_at(in, in.at + in.toward * CURL) - noise_at(in, in.at - in.toward * CURL);
    return clamp(1 + change * CURLS * in.noise.z, 0.3, 1.8);
}

// How much of a puff there is, from 0 to 1, and how far from its ragged edge.
fn thickness(in: Corner, image: vec4f) -> vec2f {
    let has_image = in.cells.x >= 0;
    let inside = select(saturate(1 - dot(in.at, in.at)), image.a, has_image);
    if in.noise.z == 0 { return vec2f(select(inside * inside, inside, has_image), 1); }
    let noise = noise_at(in, in.at);
    // It eats more as the puff grows old.
    let eaten = in.noise.z * noise * mix(0.8, 1.6, in.noise.y);
    let deep = saturate(inside - eaten);
    let left = saturate(deep / (1 - 0.7 * in.noise.z));
    return vec2f(left * left * (3 - 2 * left), deep);
}

// The colour of its image here, or white. `step` is how much `at` changes in a pixel to the right and
// in one down.
fn image_at(in: Corner, step: vec4f) -> vec4f {
    // Half of them are seen from the other side, so that they do not look the same.
    let side = select(1.0, -1.0, in.noise.x < 0.5);
    let uv = vec2f(in.at.x * side, -in.at.y) / 2 + 0.5;
    if in.cells.x < 0 { return vec4f(1); }
    let across = step.xy * vec2f(side, -1) / 2;
    let down = step.zw * vec2f(side, -1) / 2;
    let first = textureSampleGrad(images, image_sampler, uv, i32(in.cells.x), across, down);
    let second = textureSampleGrad(images, image_sampler, uv, i32(in.cells.y), across, down);
    // By their opacity, so that what is hidden does not colour the rest.
    let a = vec4f(first.rgb * first.a, first.a);
    let b = vec4f(second.rgb * second.a, second.a);
    let mixed = mix(a, b, in.cells.z);
    return vec4f(mixed.rgb / max(mixed.a, 0.0001), mixed.a);
}

// Cells that the air of a flame goes from one picture to the next at most, as in `flames.rs`, and the
// cells of a picture.
const FASTEST = 12.0;
const AIR = vec2f(64, 128);
// Heat at which a flame starts to be seen, at which it hides what is behind, and at which it has the
// colour of its hottest places.
const SEEN = 0.05;
const SOLID = 0.36;
const HOTTEST = 0.95;
// How much of what is behind the coldest parts of a flame hide: not all, so that flames that
// cross each other join, but most, because red light over what is bright ends pink.
const THIN = 0.85;
// The small folds of a ragged flame, which its pictures are too small to have: how many across it and
// along as much of its height, how far they bend it, and how much heat they take from its edges and from
// the veins inside.
const FINE = vec2f(4.2, 1.5);
const BENDS = 0.22;
const EATEN = 0.75;
const VEINS = 0.7;

// The heat of a flame here, between the two pictures: each one is moved as its air goes, so that the
// flame climbs and does not melt from one into the other.
fn heat_of(in: Corner, step: vec4f, folds: vec3f) -> f32 {
    let side = select(1.0, -1.0, in.noise.x < 0.5);
    let high = in.at.y / 2 + 0.5;
    let bent = (folds.xy - 0.5) * BENDS * in.noise.z * smoothstep(0.0, 0.6, high);
    let uv = vec2f(in.at.x * side, in.at.y) / 2 + 0.5 + bent * vec2f(1, 1 / in.toward.y);
    let across = step.xy * vec2f(side, 1) / 2;
    let down = step.zw * vec2f(side, 1) / 2;
    let way = textureSampleGrad(images, image_sampler, uv, i32(in.cells.x), across, down).ba;
    let gone = (way * 2 - 1) * FASTEST / AIR;
    let part = in.cells.z;
    let first = textureSampleGrad(images, image_sampler, uv - gone * part, i32(in.cells.x), across, down).r;
    let second = textureSampleGrad(images, image_sampler, uv + gone * (1 - part), i32(in.cells.y), across, down).r;
    // It grows from nothing and goes out by getting colder, so that it ends as thin tongues. Its foot
    // is round, and nothing is cut at the sides or at the top.
    let life = in.noise.y;
    let young = saturate(1 - life / 0.22);
    let old = saturate((life - 0.6) / 0.4);
    let foot = saturate(1 - (in.at.y + 1 - in.at.x * in.at.x * 0.35) / 0.1);
    let edge = saturate((max(abs(in.at.x), in.at.y) - 0.8) / 0.2);
    let eaten = in.noise.z * EATEN * mix(0.25, 1.0, smoothstep(0.0, 0.7, high)) * (folds.z - 0.25);
    return mix(first, second, part) - eaten - young * young - old * 0.9 - foot * foot - edge;
}

// What a puff gives to the picture.
struct Shown {
    light: vec3f,
    // How much of it there is, and the share of that which hides what is behind.
    alpha: f32,
    hides: f32,
}

// The folds here, from 0 to 1, which climb with the air: how much they bend the flame to the right and
// up, and how much heat they take.
fn folds_of(in: Corner) -> vec3f {
    if in.noise.z == 0 { return vec3f(0.5, 0.5, 0); }
    let place = vec2f(in.at.x, (in.at.y - in.toward.x * 2) * in.toward.y);
    let at = vec3f(place * FINE, in.toward.x * 1.7 + in.noise.x * 97);
    let large = smooth_chance(at);
    let small = smooth_chance(at * vec3f(2.7, 2.2, 1.6) + 57);
    return vec3f(large, small, large * 0.45 + small * 0.55);
}

fn flame(in: Corner, step: vec4f) -> Shown {
    let folds = folds_of(in);
    let heat = heat_of(in, step, folds);
    let high = in.at.y / 2 + 0.5;
    // Veins that are colder, more of them the higher they are.
    let vein = in.noise.z * VEINS * folds.z * (0.5 + high);
    let share = smoothstep(SEEN, HOTTEST, heat - vein);
    // From one colour to the other as hot things do, whose light grows much faster than their heat.
    let color = in.other.rgb * pow(max(in.color.rgb, vec3f(0.0001)) / max(in.other.rgb, vec3f(0.0001)), vec3f(share));
    return Shown(color, smoothstep(SEEN, SOLID, heat), mix(THIN, 1.0, share));
}

// The light of the fire that is left inside a blast: it goes out from its edges and its folds.
fn fire_in(in: Corner, inside: f32) -> vec3f {
    let heat = saturate(1.25 - in.noise.y * 2.6 - noise_at(in, in.at) * 0.9 + inside * 0.35);
    let hottest = max(max(in.other.r, max(in.other.g, in.other.b)), 0.0001);
    let share = max(in.other.rgb / hottest, vec3f(0.0001));
    return in.other.rgb * heat * heat * pow(share, vec3f(1.3 * (1 - heat)));
}

fn puff(in: Corner, step: vec4f) -> Shown {
    let image = image_at(in, step);
    let thick = thickness(in, image);
    // The thin edge of a flame is colder: its colour goes on in the same way.
    let hottest = max(max(in.color.r, max(in.color.g, in.color.b)), 0.0001);
    // Direct3D gives no number for 0 raised to 0.
    let share = max(in.color.rgb / hottest, vec3f(0.0001));
    var color = in.color.rgb * pow(share, vec3f(1 - thick.y)) * curls(in) * image.rgb;
    if in.other.a == BLAST { color = in.color.rgb * curls(in) + fire_in(in, thick.y); }
    return Shown(color, thick.x, in.hides);
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let step = vec4f(dpdx(in.at), dpdy(in.at));
    var seen: Shown;
    if in.other.a == FLAMES { seen = flame(in, step); } else { seen = puff(in, step); }
    var alpha = in.color.a * seen.alpha;
    // It ends softly where it meets something solid.
    let behind = metres_away(textureLoad(depths, vec2i(in.clip.xy), 0));
    alpha *= saturate((behind - metres_away(in.clip.z)) / max(in.size * 0.25, 0.001));
    // When a fire burns in the middle of a room, all its reflections would be only flames.
    if view.sky_ground.w < 0 { alpha *= smoothstep(0.5, 1.5, distance(in.world, view.place.xyz)); }
    // Fog hides light, and only what hides something takes its colour.
    let fog = fog_before(in.world);
    let light = seen.light * fog.a + fog.rgb * seen.hides;
    return vec4f(light * alpha, alpha * seen.hides);
}
