struct Vertex {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) last: vec3f,
    // Metres along the cloth, to the right and down.
    @location(3) along: vec2f,
}

struct Cloth {
    // Its colour, and how much it shines.
    @location(4) color: vec4f,
    // How much light its short hairs take at the edges, and how much goes through it.
    @location(5) fuzz: vec2f,
}

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) along: vec2f,
    @location(3) color: vec4f,
    @location(4) fuzz: vec2f,
}

// Metres between two threads. They are thicker than real ones, to be seen from near.
const THREAD = 0.0014;
// How wide the edge of a velvet is that shines.
const FUZZ_WIDTH = 0.3;

@vertex
fn vertex(in: Vertex, cloth: Cloth) -> Corner {
    let clip = view.view_projection * vec4f(in.position, 1);
    return Corner(clip, in.position, in.normal, in.along, cloth.color, cloth.fuzz);
}

@vertex
fn vertex_moved(in: Vertex, cloth: Cloth) -> Moved {
    let clip = view.view_projection * vec4f(in.position, 1);
    return Moved(clip, clip, view.last * vec4f(in.last, 1));
}

// How dark the gaps between the threads are, from 0 to 1, with threads over and under each other.
// From far, where a pixel has several, it is the same everywhere.
fn weave(along: vec2f) -> f32 {
    let at = along / THREAD;
    let width = max(fwidth(at.x), fwidth(at.y));
    let is_over = (i32(floor(at.x)) + i32(floor(at.y))) % 2 == 0;
    let part = fract(at) * 2 - 1;
    let round = select(part.y, part.x, is_over);
    return mix(round * round, 1.0 / 3.0, smoothstep(0.25, 0.7, width));
}

// Light that the short hairs of a velvet send to the eye: the sheen of Estevez and Kulla, 2017.
fn sheen(normal: vec3f, eye: vec3f, light: vec3f) -> f32 {
    let to_half = saturate(dot(normal, normalize(eye + light)));
    let sharp = 1 / FUZZ_WIDTH;
    let spread = (2 + sharp) * pow(1 - to_half * to_half, sharp / 2) / (2 * 3.14159265);
    let to_light = saturate(dot(normal, light));
    let to_eye = saturate(dot(normal, eye));
    return spread / (4 * max(to_light + to_eye - to_light * to_eye, 0.05)) * 3.14159265;
}

fn seen(in: Corner, is_front: bool) -> Seen {
    let normal = normalize(in.normal) * select(-1.0, 1.0, is_front);
    let eye = normalize(view.eye.xyz - in.world * view.eye.w);
    let shine = in.color.w;
    let gaps = weave(in.along) * (1 - shine);
    let color = in.color.rgb * (1.12 - 0.36 * gaps);
    let roughness = mix(0.85, 0.32, shine);
    // Satin keeps its colour in what it reflects.
    let reflection = mix(vec3f(0.02), 0.04 + 0.35 * in.color.rgb, shine);
    let through = color * in.fuzz.y;
    let matt = color * (1 - in.fuzz.y * 0.5) * (1 - in.fuzz.x * 0.5);
    let velvet = in.fuzz.x * mix(vec3f(0.5), in.color.rgb, 0.7);
    // Rounded, it may pass 1, and `pow` below gives no number for less than 0.
    let toward_eye = clamp(dot(normal, eye), 0.0001, 1);
    let open = contact_at(in.clip);

    let sun = view.sun.xyz;
    let front = matt + highlight(normal, eye, sun, roughness, reflection)
        + velvet * sheen(normal, eye, sun);
    var lit = front * sun_on(in.world, normal);
    if in.fuzz.y > 0 { lit += through * sun_on(in.world, -normal); }
    let surface = LitSide(normal, eye, matt, through, reflection, roughness);
    if are_many() {
        lit += many_lamps_on(surface, in.world, in.clip);
    } else {
        var left = lamps_near(in.clip);
        for (var index = next_lamp(&left); index < 128; index = next_lamp(&left)) {
            let ray = lamp_at(index, in.world, normal);
            lit += ray.light * (matt + highlight(normal, eye, ray.toward, roughness, reflection)
                + velvet * sheen(normal, eye, ray.toward));
            if in.fuzz.y > 0 { lit += through * lamp_at(index, in.world, -normal).light; }
        }
    }
    let edge = pow(1 - toward_eye, 4);
    let around = light_around(in.world, normal);
    var share = matt + velvet * edge;
    var ambient = around * share + light_around(in.world, -normal) * through * 0.5;
    if shine > 0 {
        let mirror = reflect(-eye, normal);
        let near = reflected(in.world, mirror, roughness);
        let far = mirrored_sky(in.world, mirror, roughness);
        let bright = (reflection + (1 - reflection) * edge * 0.3) * shine;
        ambient += (near.rgb + far * (1 - near.a)) * bright;
        share += bright;
    }
    lit += ambient * open;
    return seen_in_room(vec4f(through_fog(lit, in.world), 1), share * open, in.world);
}

@fragment
fn fragment(in: Corner, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
    return seen(in, is_front).light;
}

@fragment
fn fragment_in_room(in: Corner, @builtin(front_facing) is_front: bool) -> Seen {
    return seen(in, is_front);
}
