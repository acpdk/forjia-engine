// What a cloth is made of, from silk to velvet, for an entity with `cloth`. Seen from near it has threads.

// Metres between two threads. They are thicker than real ones, to be seen from near.
const THREAD = 0.0014;

// How dark the gaps between the threads are, from 0 to 1, with threads over and under each other. From far,
// where a pixel has several, it is the same everywhere.
fn weave(along: vec2f) -> f32 {
    let at = along / THREAD;
    let width = max(fwidth(at.x), fwidth(at.y));
    let is_over = (i32(floor(at.x)) + i32(floor(at.y))) % 2 == 0;
    let part = fract(at) * 2 - 1;
    let round = select(part.y, part.x, is_over);
    return mix(round * round, 1.0 / 3.0, smoothstep(0.25, 0.7, width));
}

fn surface(at: At, plain: Surface) -> Surface {
    // 0 is wool and 1 satin; 1 is velvet; and 0 is leather and 0.6 a thin curtain.
    let satin = at.numbers.satin;
    let velvet = at.numbers.velvet;
    let thin = at.numbers.thin;

    var out = plain;
    let color = plain.color * (1.12 - 0.36 * weave(at.uv * at.size.xy) * (1 - satin));
    out.roughness = mix(0.85, 0.32, satin);
    // Satin keeps its colour in what it reflects, as metals do.
    out.shine = mix(0.02, 0.04, satin);
    out.metallic = 0.35 * satin;
    // What the hairs of the velvet take and what comes through does not come back.
    let back = (1 - thin * 0.5) * (1 - velvet * 0.5) / (1 - out.metallic);
    out.color = color * back;
    out.transmission = thin / back;
    out.sheen = velvet * mix(vec3f(0.5), plain.color, 0.7);
    return out;
}
