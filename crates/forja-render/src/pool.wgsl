// The surface of what a pool has, as `pool_spots.wgsl` spread it.

struct Substance {
    color: vec4f,
    look: vec4f,
    friction: vec4f,
}
struct Pool {
    place: vec4f,
    size: vec4f,
    substances: array<Substance, 32>,
}
@group(1) @binding(0) var<uniform> pool: Pool;
@group(1) @binding(1) var colors: texture_2d<f32>;
@group(1) @binding(2) var extras: texture_2d<f32>;
@group(1) @binding(3) var nearest: texture_2d<f32>;
// For each cell the light that the substances give there, and how much comes from above.
@group(1) @binding(4) var inside: texture_2d<f32>;
// How many cells each corner of a cell is from the nearest wall.
@group(1) @binding(5) var walls: texture_2d<f32>;
@group(1) @binding(6) var behind: texture_2d<f32>;
@group(1) @binding(7) var smoothing: sampler;

// How thick matter is where its surface is seen. A drop alone is a quarter.
const SURFACE = 0.16;

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    // Cells from the lower left corner.
    @location(0) at: vec2f,
    @location(1) world: vec3f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1), f32(index >> 1));
    let at = corner * pool.size.xy;
    let world = pool.place.xyz + vec3f((at - pool.size.xy / 2) * pool.place.w, 0);
    return Corner(view.view_projection * vec4f(world, 1), at, world);
}

fn part_of(at: vec2f) -> vec2f {
    return vec2f(at.x, pool.size.y - at.y) / pool.size.xy;
}

fn far_from_wall(at: vec2f) -> f32 {
    // Its rows go up.
    return textureSampleLevel(walls, smoothing, (at + 1.5) / (pool.size.xy + 2), 0).r;
}

// How thick matter is, as if it went on inside of the walls.
fn thick_at(at: vec2f) -> f32 {
    let hidden = clamp(0.5 - far_from_wall(at) * 0.62, 0.0, 0.8);
    return textureSampleLevel(colors, smoothing, part_of(at), 0).a / (1 - hidden);
}

fn hash_of(at: vec2f, mark: f32) -> f32 {
    var bits = vec2u(vec2i(at) + 4096) * vec2u(1597334677u, 3812015801u) + u32(mark * 65535.0) * 2654435769u;
    let one = (bits.x ^ bits.y) * 1597334677u;
    return f32((one ^ (one >> 15u)) & 0xffffu) / 65535.0;
}

// Light of the lamps on something flat that looks at all of them. `normal` is its front.
fn even_lamps_on(pixel: vec4f, place: vec3f, normal: vec3f) -> vec3f {
    var left = lamps_near(pixel);
    var sum = vec3f(0);
    for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
        let lamp = lamps[index];
        let away = place - lamp.place;
        let share = lamp_share(lamp, length(away), 0.1);
        if share <= 0 { continue; }
        sum += lamp.color.rgb * share * lamp_shadow(lamp, away, normal);
    }
    return sum;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    let thick = thick_at(in.at);
    let blur = max(fwidth(thick), 0.0001);
    let is_hard = view.sun.w > 0;
    let covers = select(smoothstep(SURFACE - blur * 0.7, SURFACE + blur * 0.7, thick), step(SURFACE, thick), is_hard);
    if covers <= 0 { discard; }

    let uv = part_of(in.at);
    let color = textureSampleLevel(colors, smoothing, uv, 0);
    let extra = textureSampleLevel(extras, smoothing, uv, 0) / max(color.a, 0.0001);
    let near = textureLoad(nearest, vec2u(uv * vec2f(textureDimensions(nearest))), 0);
    let kind = pool.substances[u32(near.w)];
    var base = color.rgb / max(color.a, 0.0001);

    // The surface is round where it ends, and looks at the camera inside.
    let step = 0.35;
    let slope = vec2f(
        thick_at(in.at + vec2f(step, 0)) - thick_at(in.at - vec2f(step, 0)),
        thick_at(in.at + vec2f(0, step)) - thick_at(in.at - vec2f(0, step))) / (2 * step);
    let deep = saturate((thick - SURFACE) / (0.8 - SURFACE));
    let edge = 1 - deep;
    let tilt = -slope * edge * 1.6;
    let normal = normalize(vec3f(tilt, 1));

    // Each grain is a square that moves with its point.
    let grain = kind.look.x;
    let grains = floor(near.xy * 7 + near.z * 13);
    let fleck = hash_of(grains, near.z) - 0.5;
    base *= 1 + grain * (fleck * 0.75 + (near.z - 0.5) * 0.25 + (extra.w - 0.5) * 0.5);

    let lit = textureSampleLevel(inside, smoothing, (vec2f(in.at.x, pool.size.y - in.at.y) + 1) / (pool.size.xy + 2), 0);
    let front = vec3f(0, 0, 1);
    let around = light_around(in.world, front);
    let sun = view.sun_color.rgb * sun_at(in.world, front, true);
    let lamps = even_lamps_on(in.clip, in.world, front);
    // Light comes from above and from the sun: the side that looks there gets more.
    let toward = saturate(0.8 + dot(normal.xy, normalize(view.sun.xy + vec2f(0.0001, 0.6))) * 0.9);
    let light = (around + sun) * mix(0.25, 1.0, lit.a) * toward + lamps + lit.rgb * 0.8;

    // What is clear shows what is behind, bent by its surface and darker the deeper it is.
    let clear = saturate(extra.x);
    let metres = 0.3 * clear / max(1 - clear, 0.001);
    let under = (1 / max(lit.a, 0.02) - 1) * max(metres, 5 * pool.place.w);
    let wave = vec2f(sin(in.world.y * 9 + pool.size.z * 1.7), sin(in.world.x * 7 + pool.size.z * 1.3)) * 0.0016;
    let bent = in.clip.xy / vec2f(textureDimensions(behind)) + (-tilt * vec2f(1, -1) * 0.02 + wave) * clear * saturate(1 - edge * 0.2);
    let seen = textureSampleLevel(behind, smoothing, bent, 0).rgb;
    let hides = select(1.0, 1 - exp(-(under * 1.2 + 0.12) / max(metres, 0.001)), clear > 0.02);
    let tint = mix(vec3f(1), base / max(max(base.r, base.g), max(base.b, 0.001)), saturate(hides * 1.5));
    var result = mix(seen * tint, base * light, hides);

    // The line of the surface against the air reflects the sky.
    let shine = kind.look.y;
    let rim = pow(edge, 2.0) * saturate(0.35 + normal.y * 1.4);
    let above = around + sun * 0.5 + lamps;
    result += above * shine * rim * 0.4;
    let half_way = normalize(normalize(view.sun.xyz + vec3f(0, 0, 0.6)) + front);
    result += (sun + lamps) * shine * pow(saturate(dot(normal, half_way)), 60.0) * edge * 0.8;

    // Foam where it is fast and near the air.
    let foamy = saturate(extra.y * (0.2 + edge * 1.1) * (0.8 + (extra.w - 0.5) * 1.1 + fleck * 0.5));
    result = mix(result, vec3f(0.85, 0.9, 0.93) * (around + sun + lamps), foamy * 0.8);

    // What gives light has a darker crust, in patches that move with it.
    let hot = extra.z;
    if hot > 0 {
        var patches = 0.0;
        for (var index = 0; index < 8; index++) {
            let turn = f32(index) * 0.785398;
            let there = part_of(in.at + vec2f(cos(turn), sin(turn)) * (0.7 + 0.7 * f32(index & 1)));
            patches += textureSampleLevel(extras, smoothing, there, 0).a / max(textureSampleLevel(colors, smoothing, there, 0).a, 0.05);
        }
        let crust = smoothstep(0.50, 0.66, mix(patches / 8, extra.w, 0.2) + fleck * 0.03 + edge * 0.02);
        result = mix(result, vec3f(0.03) * light + base * 0.02, crust) + base * hot * mix(0.45 + 0.9 * (1 - crust) * (1 - patches / 8) , 0.07, crust);
    }
    return vec4f(through_fog(result, in.world), 1) * covers;
}
